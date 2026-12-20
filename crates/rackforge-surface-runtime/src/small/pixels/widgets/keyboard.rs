use super::{Area, Canvas, Role};

/// Index of the white key at or immediately below the given MIDI note.
pub(in crate::small::pixels) fn natural(note: u8) -> usize {
    let semitone = usize::from(note.min(127));
    semitone / 12 * 7 + [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][semitone % 12]
}

pub(in crate::small::pixels) fn midi_note(index: usize) -> u8 {
    (index / 7 * 12 + [0, 2, 4, 5, 7, 9, 11][index % 7]) as u8
}

impl Canvas {
    /// The piano follows the selected note. The lower strip always spans
    /// MIDI 0..127, keeping both bounds visible as the keyboard scrolls.
    pub(super) fn keyboard(&mut self, area: Area, low: u8, high: u8, cursor: u8, split: bool) {
        let white_keys = (area.width / 6).clamp(4, 75);
        let first = natural(cursor)
            .saturating_sub(white_keys / 2)
            .min(75 - white_keys);
        let edge = |i: usize| area.x + i * area.width / white_keys;
        let show_bounds = area.height >= 42 && area.width >= 120;
        let height = area.height - if show_bounds { 17 } else { 6 };
        let black_height = height * 3 / 5;
        for i in 0..white_keys {
            let note = midi_note(first + i);
            self.ink = if note == cursor {
                Role::Value
            } else if (low..=high).contains(&note) {
                Role::Label
            } else if split {
                Role::Edit
            } else {
                Role::Rule
            };
            self.fill(edge(i), area.y, edge(i + 1) - edge(i) - 1, height);
        }
        let mut marker = area.x;
        for i in 0..white_keys {
            let note = midi_note(first + i);
            if note == cursor {
                marker = (edge(i) + edge(i + 1) - 1) / 2;
            }
            if i + 1 == white_keys || midi_note(first + i + 1) == note + 1 {
                continue;
            }
            let center = edge(i + 1) - 1;
            let half = (edge(i + 1) - edge(i)) / 4;
            self.ink = Role::Background;
            self.fill(center - half, area.y, 2 * half + 1, black_height);
            if cursor == note + 1 {
                marker = center;
                self.ink = Role::Value;
                self.fill(
                    center - half + 1,
                    area.y + 1,
                    2 * half - 1,
                    black_height - 2,
                );
            }
        }
        // An inverted notch marks either key type without relying on hue.
        let baseline = area.y + height;
        self.ink = Role::OnFocus;
        self.fill(marker - 1, baseline - 3, 3, 3);
        self.ink = Role::Value;
        self.fill(marker, baseline - 2, 1, 3);

        let position =
            |note: u8| area.x + (usize::from(note.min(127)) * (area.width - 1) + 63) / 127;
        let start = position(low.min(high));
        let end = position(high.max(low));
        self.ink = Role::Track;
        self.fill(area.x, baseline + 3, area.width, 2);
        if split {
            self.ink = Role::Edit;
            self.fill(area.x, baseline + 3, start - area.x, 1);
        }
        self.ink = Role::Brand;
        self.fill(start, baseline + 3, end - start + 1, 2);
        self.ink = Role::Value;
        self.fill(position(cursor), baseline + 2, 1, 4);
        if show_bounds {
            let bounds = format!(
                "{} .. {}",
                crate::midi_note_name(low),
                crate::midi_note_name(high)
            );
            let y = baseline + 8;
            self.ink = Role::Secondary;
            self.text(area.x, y, "C-1", 3, 1);
            self.text(area.x + area.width - 12, y, "G9", 2, 1);
            self.ink = Role::Brand;
            self.text(
                area.x + (area.width - bounds.len() * 6) / 2,
                y,
                &bounds,
                bounds.len(),
                1,
            );
        }
    }
}
