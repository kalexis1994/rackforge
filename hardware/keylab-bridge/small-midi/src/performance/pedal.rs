//! Local sustain preview. Never guess polarity or send MIDI to other clients.
use anyhow::{Result, bail, ensure};
use std::{
    fs,
    io::ErrorKind,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Profile {
    #[default]
    Raw,
    Continuous {
        released: u16,
        pressed: u16,
    },
    Switch {
        released: u16,
        pressed: u16,
    },
}

impl Profile {
    fn parse(text: &str) -> Result<Self> {
        let mut rows = text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(|line| line.split('#').next().unwrap_or("").trim())
            .filter(|line| !line.is_empty());
        let row = rows.next().unwrap_or("");
        ensure!(rows.next().is_none(), "Expected one pedal setting");
        if row == "raw" {
            return Ok(Self::Raw);
        }
        let words: Vec<_> = row.split_whitespace().collect();
        let [mode, first, last] = words.as_slice() else {
            bail!("Expected mode, released and pressed values")
        };
        let released = first.parse::<u16>()?;
        let pressed = last.parse::<u16>()?;
        ensure!(
            released <= 4095 && pressed <= 4095 && released != pressed,
            "Expected two distinct 12-bit endpoints"
        );
        Ok(match *mode {
            "continuous" => Self::Continuous { released, pressed },
            "switch" => Self::Switch { released, pressed },
            _ => bail!("Unknown pedal mode"),
        })
    }

    fn value(self, raw: u16, previous: Option<u8>) -> Option<u8> {
        let (released, pressed) = match self {
            Self::Raw => return None,
            Self::Continuous { released, pressed } | Self::Switch { released, pressed } => {
                (released, pressed)
            }
        };
        let span = u32::from(released.abs_diff(pressed));
        let travel = u32::from(
            raw.clamp(released.min(pressed), released.max(pressed))
                .abs_diff(released),
        );
        let position = ((travel * 127 + span / 2) / span) as u8;
        if matches!(self, Self::Continuous { .. }) {
            return Some(position);
        }
        // Hysteresis around the midpoint avoids chatter on a switch transition.
        Some(match position {
            0..=55 => 0,
            72.. => 127,
            _ => previous.unwrap_or(0),
        })
    }
}

#[derive(Default)]
pub(super) struct Pedal {
    profile: Profile,
    previous: Option<u8>,
    last_check: Option<Instant>,
    last_error: Option<String>,
}

impl Pedal {
    pub(super) fn refresh(&mut self) -> Result<()> {
        if self
            .last_check
            .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return Ok(());
        }
        self.last_check = Some(Instant::now());
        let path = crate::profile_path("pedal.txt");
        let result = match fs::read_to_string(path) {
            Ok(text) => Profile::parse(&text),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Profile::parse(include_str!("../../pedal.txt"))
            }
            Err(error) => Err(error.into()),
        };
        match result {
            Ok(profile) => {
                self.last_error = None;
                if profile != self.profile {
                    self.profile = profile;
                    self.previous = None;
                }
            }
            Err(error) => {
                let message = error.to_string();
                if self.last_error.as_ref() != Some(&message) {
                    eprintln!("Ignoring pedal.txt: {message}");
                    self.last_error = Some(message);
                }
            }
        }
        Ok(())
    }

    /// Snapshot the current position on link or profile changes.
    pub(super) fn changed_value(&mut self, raw: u16) -> Option<u8> {
        let value = self.profile.value(raw, self.previous)?;
        let before = self.previous.replace(value)?;
        (before != value).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibrated_gradual_pedal_clamps_both_polarities() {
        for profile in ["continuous 100 3900", "continuous 3900 100"] {
            let calibration = Profile::parse(profile).unwrap();
            let mut values =
                [0, 100, 2000, 3900, 4095].map(|v| calibration.value(v, None).unwrap());
            if values[0] == 127 {
                values.reverse()
            }
            assert_eq!(values, [0, 0, 64, 127, 127]);
        }
    }

    #[test]
    fn switch_holds_its_state_near_the_midpoint() {
        let pedal = Profile::parse("switch 4095 0").unwrap();
        let mut last = None;
        for (raw, expected) in [(4095, 0), (2100, 0), (0, 127), (2100, 127), (4095, 0)] {
            last = pedal.value(raw, last);
            assert_eq!(last, Some(expected));
        }
    }

    #[test]
    fn default_preserves_raw_measurements() {
        assert_eq!(
            Profile::parse(include_str!("../../pedal.txt")).unwrap(),
            Profile::Raw
        );
        for bad in [
            "",
            "switch 0 0",
            "continuous 4096 0",
            "switch 0",
            "raw\nraw",
            "auto 0 1",
        ] {
            assert!(Profile::parse(bad).is_err());
        }
    }
}
