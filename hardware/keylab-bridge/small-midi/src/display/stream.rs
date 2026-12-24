//! Keep one owner of the USB request/reply channel while the host renders frames.
use crate::{emulator::Emulator, session::Session};
use anyhow::{Context, Result};
use rackforge_controller_api::small::{ActionLights, FrameHeader, PerformanceBatch};
use std::{
    io::{Read, Write},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::Duration,
};

pub(super) trait DisplayEndpoint {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>>;
    fn actions(&mut self) -> Option<&mut crate::surface::actions::Actions> {
        None
    }
    fn positions(&self) -> Vec<u8> {
        Vec::new()
    }
    fn physical(&self) -> bool {
        false
    }
    fn notes(&mut self) -> Result<PerformanceBatch> {
        Ok(PerformanceBatch::default())
    }
}

impl DisplayEndpoint for Session {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>> {
        Session::exchange(self, request)
    }
    fn actions(&mut self) -> Option<&mut crate::surface::actions::Actions> {
        Some(&mut self.surface.actions)
    }
    fn positions(&self) -> Vec<u8> {
        self.fader_positions()
    }
    fn physical(&self) -> bool {
        true
    }
    fn notes(&mut self) -> Result<PerformanceBatch> {
        Session::notes(self)
    }
}

impl DisplayEndpoint for Emulator {
    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>> {
        Emulator::exchange(self, request)
    }
}

type Frame = (FrameHeader, ActionLights, [u8; 1024]);

pub(super) struct FrameReader(Receiver<Result<Frame>>);

impl FrameReader {
    pub fn spawn(action_count: usize) -> Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("small-frame-input".into())
            .spawn(move || {
                let mut input = std::io::stdin().lock();
                for sequence in 1..=u32::MAX {
                    let mut raw = [0; FrameHeader::SIZE];
                    if matches!(input.read(&mut raw[..1]), Ok(0) | Err(_)) {
                        break;
                    }
                    let frame = (|| {
                        input.read_exact(&mut raw[1..])?;
                        let header = FrameHeader::decode(raw, sequence)
                            .context("Unexpected frame header")?;
                        let mut lights = ActionLights::default();
                        if action_count != 0 {
                            let mut masks = [0; ActionLights::SIZE];
                            input.read_exact(&mut masks)?;
                            lights = ActionLights::decode(masks, action_count)
                                .context("Invalid action masks")?;
                        }
                        let mut pixels = [0; 1024];
                        input.read_exact(&mut pixels)?;
                        Ok((header, lights, pixels))
                    })();
                    let failed = frame.is_err();
                    if sender.send(frame).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self(receiver))
    }

    pub fn next(&self, live: bool, mut scan: impl FnMut() -> Result<()>) -> Result<Option<Frame>> {
        if !live {
            return self.0.recv().ok().transpose();
        }
        loop {
            match self.0.recv_timeout(Duration::from_millis(3)) {
                Ok(frame) => return frame.map(Some),
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) => scan()?,
            }
        }
    }
}

/// Send pitch, modulation and sustain to the musical path exactly once.
/// The audio engine applies parameter links there as for ordinary MIDI.
pub fn separate_expression(controls: &mut Vec<[u8; 3]>, batch: &mut PerformanceBatch) {
    controls.retain(|message| {
        if matches!(message, [0xe0, _, _] | [0xb0, 1 | 64, _]) {
            batch.performance.push(*message);
            false
        } else {
            true
        }
    })
}

pub fn send_performance(output: &mut impl Write, mut batch: PerformanceBatch) -> Result<()> {
    if batch.performance.is_empty() && !batch.discontinuity {
        return Ok(());
    }
    let overflow = if batch.performance.len() > 128 {
        batch.performance.split_off(128)
    } else {
        Vec::new()
    };
    batch.validate().map_err(anyhow::Error::msg)?;
    writeln!(output, "{}", serde_json::to_string(&batch)?)?;
    if !overflow.is_empty() {
        let tail = PerformanceBatch {
            performance: overflow,
            discontinuity: false,
        };
        tail.validate().map_err(anyhow::Error::msg)?;
        writeln!(output, "{}", serde_json::to_string(&tail)?)?;
    }
    output.flush()?;
    Ok(())
}

#[test]
fn expression_and_panel_controls_are_disjoint() {
    let mut controls = vec![
        [0xb0, 105, 40],
        [0xb0, 1, 67],
        [0xe0, 0, 64],
        [0xb0, 64, 127],
        [0xb0, 96, 1],
    ];
    let mut batch = PerformanceBatch::default();
    separate_expression(&mut controls, &mut batch);
    assert_eq!(controls, [[0xb0, 105, 40], [0xb0, 96, 1]]);
    assert_eq!(
        batch.performance,
        [[0xb0, 1, 67], [0xe0, 0, 64], [0xb0, 64, 127]]
    );
}
