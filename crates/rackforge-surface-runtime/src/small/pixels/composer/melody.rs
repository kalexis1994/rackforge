use super::super::widgets::keyboard::{midi_note, natural};
use super::{Area, Canvas, Hit, Role};

impl Canvas {
    pub(super) fn chord_keys(&mut self, area: Area, keys: &[Hit]) {
        let lowest = keys.first().and_then(|n| n.key()).unwrap_or(0);
        let highest = keys.last().and_then(|n| n.key()).unwrap_or(lowest);
        let span = natural(highest) - natural(lowest) + 2;
        let count = (area.width / 9).clamp(span.max(9), 21);
        let first = natural(lowest)
            .saturating_sub((count - span) / 2)
            .min(75 - count);
        let edge = |i: usize| area.x + i * area.width / count;
        let hit = |key: u8| keys.iter().find(|n| n.key() == Some(key)).copied();
        let height = area.height;
        let black_height = height * 3 / 5;
        for i in 0..count {
            let key = midi_note(first + i);
            let x = edge(i);
            let width = edge(i + 1) - x - 1;
            self.ink = Role::Label;
            self.fill(x, area.y, width, height);
            if let Some(note) = hit(key) {
                self.ink = if key == lowest {
                    Role::Value
                } else {
                    Role::Brand
                };
                self.fill(x, area.y, width, height);
                self.ink = Role::OnFocus;
                let size = (width / 2).clamp(2, 6).min(height / 3);
                let left = x + (width - size) / 2;
                let y = area.y + height - size - 1;
                self.fill(left, y, size, size);
                if matches!(note, Hit::Occupied(_)) && size >= 3 {
                    self.ink = Role::Cancel;
                    self.fill(left + 1, y + 1, size - 2, size - 2);
                }
            }
        }
        for i in 0..count - 1 {
            let key = midi_note(first + i) + 1;
            if midi_note(first + i + 1) == key {
                continue;
            }
            let center = edge(i + 1) - 1;
            let half = ((edge(i + 1) - edge(i)) / 4).max(1);
            self.ink = Role::Background;
            self.fill(center - half, area.y, half * 2 + 1, black_height);
            if let Some(note) = hit(key) {
                self.ink = if matches!(note, Hit::Occupied(_)) {
                    Role::Cancel
                } else if key == lowest {
                    Role::Value
                } else {
                    Role::Edit
                };
                self.fill(
                    center - half + 1,
                    area.y + 1,
                    half * 2 - 1,
                    black_height - 2,
                );
            }
        }
    }

    pub(super) fn arpeggio(&mut self, area: Area, hits: &[Hit], gate: u8) {
        let low = hits.iter().filter_map(|n| n.key()).min().unwrap_or(0);
        let high = hits.iter().filter_map(|n| n.key()).max().unwrap_or(low);
        let count = hits.len();
        let step = |i: usize| area.x + i * area.width / count;
        let lines = area.height >= 24;
        let plot_height = area.height - if lines { 5 } else { 0 };
        let mut previous = None;
        let mut blocks = Vec::with_capacity(count);
        for (i, &hit) in hits.iter().enumerate() {
            let left = step(i);
            let width = step(i + 1) - left;
            let center = left + width / 2;
            let pitch = hit.key().unwrap_or(low);
            let row = area.y
                + 2
                + if high == low {
                    (plot_height - 5) / 2
                } else {
                    usize::from(high - pitch) * (plot_height - 5) / usize::from(high - low)
                };
            if lines {
                self.ink = Role::Track;
                self.fill(left, area.y + area.height - 3, width - 1, 3);
                self.ink = if i % 4 == 0 { Role::Value } else { Role::Brand };
                self.fill(
                    left,
                    area.y + area.height - 3,
                    ((width - 1) * usize::from(gate) / 100).max(1),
                    2,
                );
            }
            if let Some(last) = previous {
                self.ink = Role::Rule;
                self.trace(last, (center, row), true, false);
            }
            previous = Some((center, row));
            blocks.push((hit, width, center, pitch, row));
        }
        for (hit, width, center, pitch, row) in blocks {
            let occupied = matches!(hit, Hit::Occupied(_));
            self.ink = if occupied {
                Role::Cancel
            } else if pitch == high {
                Role::Value
            } else if pitch == low {
                Role::Brand
            } else {
                Role::Edit
            };
            let length = (width * usize::from(gate) / 100).clamp(1, width.max(2) - 1);
            let height = if area.height >= 44 {
                5
            } else if area.height >= 18 {
                3
            } else {
                2
            };
            self.fill(center - length / 2, row - height / 2, length, height);
            if occupied && length >= 3 {
                self.ink = Role::Background;
                self.fill(center - length / 2 + 1, row, length - 2, 1);
            }
        }
    }
}
