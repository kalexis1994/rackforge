//! Volatile assignments. Actions are restricted to the existing SMALL vocabulary.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
enum Light {
    Solid(Color),
    Pressed(Color, Color),
    Blink(Color, u32),
    Pulse(Color, u32),
    Fade(Color, Color, u32),
}
impl Light {
    fn parse(tokens: &[&str]) -> Result<Self> {
        let color = |text: &str| mapping::rgb(text)?.context("Expected RRGGBB");
        let period = |text: &str| -> Result<u32> {
            let ms = text.parse()?;
            ensure!(
                (300..=60000).contains(&ms),
                "Expected a period of 300..60000 ms"
            );
            Ok(ms)
        };
        Ok(match tokens {
            ["steady", c] => Self::Solid(color(c)?),
            ["pressed", a, b] => Self::Pressed(color(a)?, color(b)?),
            ["blink", c, ms] => Self::Blink(color(c)?, period(ms)?),
            ["pulse", c, ms] => Self::Pulse(color(c)?, period(ms)?),
            ["fade", a, b, ms] => Self::Fade(color(a)?, color(b)?, period(ms)?),
            _ => bail!("Unknown light pattern"),
        })
    }

    fn at(self, now: u32, down: bool) -> Color {
        let blend = |a: Color, b: Color, period: u32| {
            let factor = period - (2 * (now % period)).abs_diff(period);
            std::array::from_fn(|i| {
                ((a[i] as u32 * (period - factor) + b[i] as u32 * factor + period / 2) / period)
                    as u8
            })
        };
        match self {
            Self::Solid(color) => color,
            Self::Pressed(a, b) => {
                if down {
                    b
                } else {
                    a
                }
            }
            Self::Blink(color, ms) => {
                if now % ms < ms / 2 {
                    color
                } else {
                    [0; 3]
                }
            }
            Self::Pulse(color, ms) => blend([0; 3], color, ms),
            Self::Fade(a, b, ms) => blend(a, b, ms),
        }
    }
}

#[derive(Default, Debug)]
pub struct Profile {
    lights: BTreeMap<usize, Light>,
    bindings: BTreeMap<(bool, usize, u32), u8>,
}
impl Profile {
    pub fn parse(text: &str) -> Result<Self> {
        let mut profile = Self::default();
        for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            profile
                .add(line)
                .with_context(|| format!("surface.txt line {}", n + 1))?;
        }
        Ok(profile)
    }

    fn add(&mut self, line: &str) -> Result<()> {
        let (key, definition) = line.split_once('=').context("Expected =")?;
        let tokens: Vec<_> = definition.split_whitespace().collect();
        match key.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["light", name] => {
                let index = LAMPS
                    .iter()
                    .position(|lamp| lamp == name)
                    .context("Unknown light")?;
                let light = Light::parse(&tokens)?;
                ensure!(
                    index < 28 || !matches!(light, Light::Pressed(..)),
                    "Pads have no switch input"
                );
                ensure!(
                    self.lights.insert(index, light).is_none(),
                    "Duplicate light"
                );
            }
            [gesture @ ("tap" | "hold"), name] => {
                let mut keys = name.split('+').rev();
                let lookup = |s: &str| {
                    LAMPS[..24]
                        .iter()
                        .position(|&key| s == key)
                        .context("Expected a non-SMALL button")
                };
                let trigger = lookup(keys.next().unwrap())?;
                let mut modifiers = 0;
                for key in keys {
                    let index = lookup(key)?;
                    ensure!(
                        index != trigger && modifiers & (1 << index) == 0,
                        "Repeated button"
                    );
                    modifiers |= 1 << index;
                }
                let action = ACTIONS
                    .iter()
                    .position(|&label| definition.trim() == label)
                    .context("Unknown SMALL action")? as u8
                    + 1;
                ensure!(
                    self.bindings
                        .insert((*gesture == "hold", trigger, modifiers), action)
                        .is_none(),
                    "Duplicate binding"
                );
            }
            _ => bail!("Expected light, tap or hold"),
        }
        Ok(())
    }

    pub fn colors(&self, tick: u32, down: u32) -> Colors {
        let mut colors = [INHERIT; LAMP_COUNT];
        for (&i, light) in &self.lights {
            colors[i] = light.at(tick, i < 28 && down & (1u32 << i) != 0);
        }
        colors
    }

    pub fn reserved(&self, index: usize) -> bool {
        self.bindings
            .keys()
            .any(|&(_, trigger, mask)| trigger == index || mask & (1 << index) != 0)
    }

    pub fn action(&self, hold: bool, index: usize, modifiers: u32) -> Option<u8> {
        self.bindings.get(&(hold, index, modifiers)).copied()
    }
}
