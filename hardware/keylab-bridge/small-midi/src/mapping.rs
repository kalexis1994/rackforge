//! Live PC profile. A physical key follows the light of its logical assignment.
use super::*;
use std::{path::PathBuf, time::Instant};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub settings: PanelSettings,
    keys: [u8; 4],
    colors: [Option<[u8; 3]>; 4],
}
impl Default for Mapping {
    fn default() -> Self {
        Self {
            settings: PanelSettings::default(),
            keys: [1, 2, 3, 4],
            colors: [None; 4],
        }
    }
}

pub(super) fn rgb(token: &str) -> Result<Option<[u8; 3]>> {
    if token == "auto" {
        return Ok(None);
    }
    ensure!(
        token.len() == 6 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected auto or six hex digits"
    );
    let bytes = u32::from_str_radix(token, 16)?.to_be_bytes();
    Ok(Some([bytes[1] >> 2, bytes[2] >> 2, bytes[3] >> 2]))
}

impl Mapping {
    pub(crate) fn parse(source: &str) -> Result<Self> {
        let mut values = std::collections::BTreeMap::new();
        for line in source
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            let (key, value) = line.split_once('=').context("Expected key=value")?;
            ensure!(
                values.insert(key.trim(), value.trim()).is_none(),
                "Duplicate field"
            );
        }
        let take = |key: &str| {
            values
                .get(key)
                .copied()
                .with_context(|| format!("Missing {key}"))
        };
        ensure!(values.len() == 6, "Expected six fields");
        let settings = PanelSettings {
            hold_ms: take("hold_ms")?.parse()?,
            transitions: take("transitions")?.parse()?,
            reverse: take("reverse")?.parse()?,
            brightness: take("brightness")?.parse()?,
        };
        ensure!(
            PanelSettings::parse(&settings.packet()) == Some(settings),
            "Invalid hold, transitions or brightness"
        );
        let digits: [u8; 4] = take("keys")?.as_bytes().try_into()?;
        let mut sorted = digits;
        sorted.sort_unstable();
        ensure!(sorted == *b"1234", "Keys must be a permutation of 1234");
        let colors = take("colors")?
            .split_whitespace()
            .map(rgb)
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            settings,
            keys: digits.map(|b| b - b'0'),
            colors: colors.try_into().ok().context("Expected four colors")?,
        })
    }
    pub fn lights(&self, logical: &[u8; 12]) -> [u8; 12] {
        let mut output = [0; 12];
        for (i, key) in self.keys.iter().enumerate() {
            let j = (*key as usize - 1) * 3;
            // A palette can recolor an enabled action, never relight a disabled one.
            if logical[j..j + 3] == [0; 3] {
                continue;
            }
            let color = self.colors[i]
                .as_ref()
                .map(|v| v.as_slice())
                .unwrap_or(&logical[j..j + 3]);
            output[i * 3..i * 3 + 3].copy_from_slice(color);
        }
        output
    }
    pub fn event(&self, code: u8) -> u8 {
        match code {
            1..=4 => self.keys[(code - 1) as usize],
            5..=8 => 4 + self.keys[(code - 5) as usize],
            _ => code,
        }
    }
}

pub struct Profile {
    pub active: Mapping,
    path: PathBuf,
    checked: Option<Instant>,
    previous: String,
}
impl Profile {
    pub fn new() -> Result<Self> {
        Ok(Self {
            active: Mapping::default(),
            path: crate::profile_path("panel.txt"),
            checked: None,
            previous: String::new(),
        })
    }
    pub fn reload(&mut self, device: &mut Device) -> Result<()> {
        if self
            .checked
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
        {
            return Ok(());
        }
        self.checked = Some(Instant::now());
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                include_str!("../panel.txt").to_owned()
            }
            Err(error) => return Err(error.into()),
        };
        if text == self.previous {
            return Ok(());
        }
        self.previous = text;
        let next = match Mapping::parse(self.previous.trim_start_matches('\u{feff}')) {
            Ok(profile) => profile,
            Err(e) => {
                eprintln!("Ignoring panel.txt: {e}");
                return Ok(());
            }
        };
        if next.settings != self.active.settings {
            device.request(&next.settings.packet())?;
        }
        self.active = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PROFILE: &str = include_str!("../panel.txt");
    #[test]
    fn live_mapping_preserves_encoder_and_moves_the_matching_lights() -> Result<()> {
        let m = Mapping::parse(
            &PROFILE
                .replace("1234", "2413")
                .replace("colors=auto", "colors=FF8000"),
        )?;
        assert_eq!(
            [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map(|c| m.event(c)),
            [2, 4, 1, 3, 6, 8, 5, 7, 9, 10, 11]
        );
        assert_eq!(
            m.lights(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
            [63, 32, 0, 10, 11, 12, 1, 2, 3, 7, 8, 9]
        );
        assert_eq!(m.lights(&[0; 12]), [0; 12]);
        Ok(())
    }
    #[test]
    fn incomplete_and_invalid_profiles_are_rejected() {
        for (old, new) in [
            ("1234", "1224"),
            ("650", "149"),
            ("650", "2001"),
            ("45", "64"),
            ("transitions=2", "transitions=3"),
            ("auto", "xyz"),
            ("reverse=false", ""),
        ] {
            assert!(Mapping::parse(&PROFILE.replace(old, new)).is_err());
        }
    }
}
