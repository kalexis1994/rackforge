//! The pipe reader keeps playing while the UI prepares the next frame.
mod held;
use super::{WebState, package::read_reply};
use crate::{
    desktop_audio::{MidiPacket, performance_counter},
    small_controls::SurfaceProfile,
    web::{DesktopControlCall, try_injected_midi},
};
use anyhow::{Context, Result};
use held::HeldPerformance;
use rackforge_controller_api::small::{DriverMessage, FrameReply, PerformanceBatch};
use std::sync::Arc;
use tokio::{io::AsyncBufRead, sync::mpsc, task::JoinHandle};

pub(super) struct PerformanceReader {
    frames: mpsc::Receiver<Result<FrameReply>>,
    task: JoinHandle<()>,
}

impl PerformanceReader {
    pub fn start(
        mut output: impl AsyncBufRead + Unpin + Send + 'static,
        state: WebState,
        profile: Arc<SurfaceProfile>,
    ) -> Self {
        let (sender, frames) = mpsc::channel(1);
        let task = tokio::spawn(async move {
            let mut player = Player {
                state,
                profile,
                held: Default::default(),
            };
            loop {
                let result = match read_reply::<DriverMessage>(&mut output).await {
                    Ok(DriverMessage::Frame(frame)) => Ok(frame),
                    Ok(DriverMessage::Performance(batch)) => match player.play(batch) {
                        Ok(()) => continue,
                        Err(error) => Err(error),
                    },
                    Err(error) => Err(error),
                };
                let failed = result.is_err();
                if sender.try_send(result).is_err() || failed {
                    break;
                }
            }
        });
        Self { frames, task }
    }

    pub async fn next_frame(&mut self) -> Result<FrameReply> {
        self.frames
            .recv()
            .await
            .context("Performance driver stopped")?
    }
}

impl Drop for PerformanceReader {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Player {
    state: WebState,
    profile: Arc<SurfaceProfile>,
    held: HeldPerformance,
}

impl Player {
    fn packet(&self, data: [u8; 3]) -> MidiPacket {
        let now = performance_counter();
        MidiPacket {
            link_only: false,
            source: self.profile.key,
            length: 3,
            data,
            wide: None,
            timestamp: Some(now),
            received_at: now,
        }
    }

    fn play(&mut self, batch: PerformanceBatch) -> Result<()> {
        batch.validate().map_err(anyhow::Error::msg)?;
        if batch.discontinuity {
            self.release()?;
        }
        let learning = self
            .state
            .forwarded_midi
            .read()
            .is_ok_and(|route| route.learning);
        for message in batch.performance {
            if learning {
                let _ = self.state.control.send(DesktopControlCall::SmallMidiLearn(
                    self.profile.source.clone(),
                    message,
                ));
            }
            if try_injected_midi(&self.state, self.packet(message)).map_err(anyhow::Error::msg)? {
                self.held.observe(message);
            }
        }
        Ok(())
    }

    fn release(&mut self) -> Result<()> {
        for message in self.held.releases() {
            try_injected_midi(&self.state, self.packet(message)).map_err(anyhow::Error::msg)?;
            self.held.observe(message);
        }
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if self.release().is_ok() {
            return;
        }
        // Back pressure must not silently lose the final note-off. Retry against
        // this engine only, without blocking the UI or the async worker.
        let Some(sender) = self
            .state
            .injected_midi
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
        else {
            return;
        };
        let pending: Vec<_> = self
            .held
            .releases()
            .into_iter()
            .map(|message| self.packet(message))
            .collect();
        let _ = std::thread::Builder::new()
            .name("controller-release".into())
            .spawn(move || {
                let limit = std::time::Instant::now() + std::time::Duration::from_millis(500);
                for packet in pending {
                    loop {
                        match sender.try_send(packet) {
                            Ok(()) => break,
                            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return,
                            Err(_) if std::time::Instant::now() < limit => {
                                std::thread::sleep(std::time::Duration::from_millis(1))
                            }
                            Err(_) => {
                                eprintln!("Controller release queue remained full");
                                return;
                            }
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests;
