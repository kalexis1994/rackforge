//! Changes since the previous Desktop poll. A new link always starts silent.
use super::{Device, EVENTS, NoteBatch, Result, Thresholds, arm, controls, pedal::Pedal};
use crate::control_protocol::{ANALOG, ROTARY};

const ADC_DEADBAND: u16 = 24;
const TRANSITIONS_PER_STEP: i32 = 4;

#[derive(Default)]
pub(crate) struct LiveControls {
    armed: bool,
    reported_loss: u16,
    analog: Option<[u16; 12]>,
    counters: Option<[i16; 9]>,
    remainder: [i32; 9],
    pedal: Pedal,
}

impl LiveControls {
    /// The same deadband and endpoint calibration as ordinary fader messages.
    /// Capturing a silent connection must not emit any control changes.
    pub(crate) fn fader_positions(&self) -> Vec<u8> {
        self.analog.map_or_else(Vec::new, |raw| {
            raw[..9]
                .iter()
                .enumerate()
                .map(|(i, &v)| normalized(i, v) as u8)
                .collect()
        })
    }

    pub(crate) fn armed(&self) -> bool {
        self.armed
    }

    pub(crate) fn poll(&mut self, device: &mut Device) -> Result<Vec<u8>> {
        if !self.armed {
            let fault = arm(
                device,
                Thresholds {
                    attack: 160,
                    release: 64,
                },
            )?;
            anyhow::ensure!(fault == 0, "Control ADC fault {fault}");
            // Only the older 0.0.14 bridge needs the shorter settling time.
            if !device.refresh && !super::timing::set_delay(device, 3)? {
                eprintln!("SMALL scan adjustment pending. Release all keys.");
            }
            self.armed = true;
        }
        self.pedal.refresh()?;
        let analog = controls::analog_sample(&device.exchange_raw(ANALOG)?)?;
        let rotary = controls::rotary_sample(&device.exchange_raw(ROTARY)?)?;
        let mut packet = b"RF\x01\x41\0\0".to_vec();
        if let Some((_, raw)) = analog {
            self.positions(raw, &mut packet);
        }
        if let Some(sample) = rotary {
            self.turns(sample.counters, &mut packet);
        }
        packet[4] = (packet.len() - 6) as u8;
        Ok(packet)
    }

    pub(crate) fn notes(
        &mut self,
        device: &mut Device,
    ) -> Result<rackforge_controller_api::small::PerformanceBatch> {
        let mut result = rackforge_controller_api::small::PerformanceBatch::default();
        // Each reply has at most four edges. Continue immediately through chords.
        for _ in 0..32 {
            let batch = NoteBatch::decode(&device.exchange_raw(EVENTS)?)?;
            if self.reported_loss != batch.lost {
                eprintln!(
                    "Scanner gap at {} ms. Cumulative loss {}",
                    batch.tick, batch.lost
                );
                self.reported_loss = batch.lost;
                result.discontinuity = true;
                result.performance.clear();
            }
            let full = batch.messages.len() == 4;
            result.performance.extend(batch.messages);
            if !full {
                break;
            }
        }
        Ok(result)
    }

    fn positions(&mut self, raw: [u16; 12], packet: &mut Vec<u8>) {
        let last = self.analog.get_or_insert(raw);
        for (index, &sample) in raw[..11].iter().enumerate() {
            let position = normalized(index, sample);
            let previous = normalized(index, last[index]);
            let endpoint = position == 0 || position == if index == 9 { 16383 } else { 127 };
            let centered = index == 9 && position == 8192;
            if position != previous
                && (sample.abs_diff(last[index]) >= ADC_DEADBAND || endpoint || centered)
            {
                change(packet, index, position);
                last[index] = sample;
            }
        }
        if let Some(value) = self.pedal.changed_value(raw[11]) {
            change(packet, 11, value.into());
        }
    }

    fn turns(&mut self, current: [i16; 9], packet: &mut Vec<u8>) {
        let Some(previous) = self.counters.replace(current) else {
            return;
        };
        for (index, remainder) in self.remainder.iter_mut().enumerate() {
            // Preserve the counter direction for relative CCs. Partial turns
            // cancel across polls, including when the signed counter wraps.
            *remainder += i32::from(current[index].wrapping_sub(previous[index]));
            let steps = (*remainder / TRANSITIONS_PER_STEP).clamp(-63, 63);
            *remainder %= TRANSITIONS_PER_STEP;
            if steps != 0 {
                change(packet, 12 + index, (steps & 127) as u16);
            }
        }
    }
}

fn change(packet: &mut Vec<u8>, index: usize, value: u16) {
    packet.push(index as u8);
    packet.extend(value.to_le_bytes());
}

fn normalized(index: usize, raw: u16) -> u16 {
    // The spring rest and both wheel spans are from the 0.0.14 trial.
    match index {
        9 if raw < 1940 => scale(raw, 947, 1940, 8192),
        9 if raw > 1988 => 8192 + scale(raw, 1988, 3059, 8191),
        9 => 8192,
        10 => scale(raw, 989, 3051, 127),
        _ => scale(raw, 0, 4095, 127),
    }
}

fn scale(raw: u16, low: u16, high: u16, maximum: u16) -> u16 {
    let span = u32::from(high - low);
    let travel = u32::from(raw.clamp(low, high) - low);
    ((travel * u32::from(maximum) + span / 2) / span) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_includes_untouched_faders_without_replaying_them_as_motion() {
        let mut controls = LiveControls::default();
        assert!(controls.fader_positions().is_empty());
        let mut packet = Vec::new();
        let mut raw = [0; 12];
        raw[1] = 2048;
        raw[8] = 4095;
        controls.positions(raw, &mut packet);
        assert!(packet.is_empty());
        assert_eq!(controls.fader_positions(), [0, 64, 0, 0, 0, 0, 0, 0, 127]);
        raw[0] = 4095;
        controls.positions(raw, &mut packet);
        assert_eq!(controls.fader_positions()[0], 127);
        assert_eq!(packet.len(), 3);
    }

    #[test]
    fn faders_ignore_initial_positions_noise_and_unconfigured_pedal() {
        let mut controls = LiveControls::default();
        let mut packet = Vec::new();
        let mut raw = [2047; 12];
        controls.positions(raw, &mut packet);
        raw[0] += 8;
        raw[11] = 4095;
        controls.positions(raw, &mut packet);
        assert!(packet.is_empty());
        raw[0] = 4091;
        raw[8] = 2;
        controls.positions(raw, &mut packet);
        controls.positions(raw, &mut packet);
        assert_eq!(packet, [0, 127, 0, 8, 0, 0]);
    }

    #[test]
    fn pitch_returns_to_exact_center_and_wheels_clamp() {
        assert_eq!(
            [0, 1962, 1967, 4095].map(|raw| normalized(9, raw)),
            [0, 8192, 8192, 16383]
        );
        assert_eq!([989, 3051].map(|raw| normalized(10, raw)), [0, 127]);
    }

    #[test]
    fn all_nine_knobs_increase_clockwise_and_decrease_counterclockwise() {
        let mut controls = LiveControls::default();
        let mut packet = Vec::new();
        controls.turns([50; 9], &mut packet);
        controls.turns([53; 9], &mut packet);
        assert!(packet.is_empty());

        for (counter, relative_cc) in [(54, 1), (50, 127), (42, 126), (50, 2)] {
            controls.turns([counter; 9], &mut packet);
            let expected: Vec<_> = (96..=104).map(|cc| [0xb0, cc, relative_cc]).collect();
            assert_eq!(crate::decode_changes(&packet).unwrap(), expected);
            packet.clear();
        }
    }

    #[test]
    fn knob_noise_cancels_and_signed_counters_wrap() {
        let mut controls = LiveControls::default();
        let mut packet = Vec::new();
        let mut counters = [i16::MAX; 9];
        controls.turns(counters, &mut packet);
        for _ in 0..115 {
            counters[4] -= 1;
            controls.turns(counters, &mut packet);
            counters[4] += 1;
            controls.turns(counters, &mut packet);
        }
        assert!(packet.is_empty());
        counters[0] = i16::MIN + 3;
        counters[8] -= 8;
        controls.turns(counters, &mut packet);
        assert_eq!(packet, [12, 1, 0, 20, 126, 0]);
    }
}
