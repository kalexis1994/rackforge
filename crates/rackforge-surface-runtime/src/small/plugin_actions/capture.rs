//! Reading a physical bank is explicit. Opening the guide, making a connection
//! or recalling a program never writes the sampled positions into the plugin.
use super::{ActionGuide, ParameterKind};

pub(super) struct Stop {
    index: u32,
    minimum: i64,
    steps: u64,
    step: i64,
}

impl Stop {
    pub(super) fn new(index: u32, kind: &ParameterKind) -> Option<Self> {
        let ParameterKind::Integer {
            minimum,
            maximum,
            step,
            ..
        } = *kind
        else {
            return None;
        };
        let span = maximum.checked_sub(minimum)?;
        if step <= 0 || span <= 0 || span % step != 0 {
            return None;
        }
        Some(Self {
            index,
            minimum,
            steps: (span / step) as u64,
            step,
        })
    }

    fn value(&self, position: u8) -> f64 {
        let offset = (u128::from(position) * u128::from(self.steps) + 63) / 127;
        (self.minimum + offset as i64 * self.step) as f64
    }
}

impl ActionGuide {
    /// Suppress unavailable captures but always allow returning to a preset.
    pub fn with_positions(mut self, count: usize) -> Option<Self> {
        self.entries
            .retain(|item| item.capture.is_empty() || item.capture.len() == count);
        (!self.entries.is_empty()).then_some(self)
    }

    /// The selector is applied first, then the entire bank in the same audio block.
    pub fn capture(&self, slot: u8, positions: &[u8]) -> Option<Vec<(u32, f64)>> {
        let item = self.entries.iter().find(|item| item.slot == slot)?;
        if item.capture.is_empty()
            || positions.len() != item.capture.len()
            || positions.iter().any(|&v| v > 127)
        {
            return None;
        }
        let command = (item.edit.index, item.edit.value);
        Some(
            std::iter::once(command)
                .chain(
                    item.capture
                        .iter()
                        .zip(positions)
                        .map(|(stop, &value)| (stop.index, stop.value(value))),
                )
                .collect(),
        )
    }
}

#[test]
fn physical_endpoints_and_every_drawbar_detent_round_to_the_same_grid() {
    let stop = Stop {
        index: 2,
        minimum: 0,
        steps: 8,
        step: 1,
    };
    assert_eq!(
        [0, 16, 32, 48, 64, 79, 95, 111, 127].map(|v| stop.value(v)),
        [0., 1., 2., 3., 4., 5., 6., 7., 8.]
    );
    assert_eq!(stop.value(7), 0.);
    assert_eq!(stop.value(8), 1.);
}
