use super::{Area, Canvas, Role};
use crate::small::{Envelope, Position, Stage};

/// Compress long durations while keeping a visible sustain plateau. This
/// schematic expresses the four controls, not a sampled audio signal.
fn stage_widths(envelope: Envelope, width: usize) -> [usize; 4] {
    let weight = |ms: Option<u32>| ms.map_or(12.0, |time| f64::from(time).sqrt());
    let weights = [
        weight(envelope.attack_ms),
        weight(envelope.decay_ms),
        weight(envelope.release_ms),
    ];
    let sum = weights.iter().sum::<f64>().max(1.0);
    let minimum = width / 12;
    let available = width - width / 4 - minimum * 3;
    let [attack, decay, release] = weights.map(|w| minimum + (available as f64 * w / sum) as usize);
    [attack, decay, width - attack - decay - release, release]
}

impl Canvas {
    pub(super) fn envelope(&mut self, area: Area, env: Envelope) {
        self.plot_grid(area);
        let left = area.x + 3;
        let top = area.y + 3;
        let height = area.height - 7;
        let bottom = top + height;
        let [attack, decay, hold, _] = stage_widths(env, area.width - 7);
        let sustain = bottom
            - env
                .sustain
                .unwrap_or(Position::from_fraction(0.5))
                .at(height);
        let points = [
            (left, bottom),
            (left + attack, top),
            (left + attack + decay, sustain),
            (left + attack + decay + hold, sustain),
            (area.x + area.width - 4, bottom),
        ];
        let unknown = [
            env.attack_ms.is_none(),
            env.decay_ms.is_none() || env.sustain.is_none(),
            env.sustain.is_none(),
            env.release_ms.is_none() || env.sustain.is_none(),
        ];
        for (i, edge) in points.windows(2).enumerate() {
            if unknown[i] {
                continue;
            }
            let [(x, y), (end, next)] = [edge[0], edge[1]];
            self.ink = if i == env.focus as usize {
                Role::Track
            } else {
                Role::Strip
            };
            for col in x..end {
                let row = (y * (end - col) + next * (col - x)) / (end - x);
                self.fill(col, row, 1, bottom - row + 1);
            }
            if i < 3 {
                self.ink = Role::Tick;
                for row in (next + 3..bottom).step_by(3) {
                    self.fill(end, row, 1, 1);
                }
            }
        }
        for (i, edge) in points.windows(2).enumerate() {
            let focused = i == env.focus as usize;
            self.ink = if focused {
                Role::Value
            } else if unknown[i] {
                Role::Secondary
            } else {
                Role::Brand
            };
            self.trace(edge[0], edge[1], unknown[i], focused);
        }
        let (x, y) = match env.focus {
            Stage::Attack => points[1],
            Stage::Decay => points[2],
            Stage::Sustain => (points[2].0 + hold / 2, sustain),
            Stage::Release => points[4],
        };
        self.ink = Role::Value;
        self.fill(x - 2, y - 2, 5, 5);
        self.ink = Role::OnFocus;
        self.fill(x - 1, y - 1, 3, 3);
    }
}
