use super::{Canvas, PatternFrame, Role, STEP, Timeline};

impl Canvas {
    pub(super) fn step_pads(&mut self, grid: Timeline, frame: &PatternFrame) {
        let area = grid.area;
        let mut pitches = frame
            .notes
            .iter()
            .filter(|n| n.tick >= grid.start)
            .map(|n| n.key)
            .collect::<Vec<_>>();
        pitches.push(frame.pitch);
        pitches.sort_unstable_by(|a, b| b.cmp(a));
        pitches.dedup();
        let rows = (area.height / 6).clamp(1, 8).min(pitches.len());
        let selected = pitches
            .iter()
            .position(|&key| key == frame.pitch)
            .unwrap_or(0);
        let first = selected.saturating_sub(rows / 2).min(pitches.len() - rows);
        for (row, &pitch) in pitches[first..first + rows].iter().enumerate() {
            let y = area.y + row * area.height / rows;
            let bottom = area.y + (row + 1) * area.height / rows;
            if area.x > 0 {
                self.ink = if pitch == frame.pitch {
                    Role::Value
                } else {
                    Role::Secondary
                };
                let label = crate::midi_note_name(pitch);
                if area.height / rows >= 8 && label.len() <= 3 {
                    self.text(0, y + (bottom - y - 7) / 2, &label, 3, 1);
                } else {
                    let top = y + (bottom - y - 5) / 2;
                    for (i, c) in label.bytes().enumerate() {
                        for (row, bits) in super::super::footer::condensed(c).iter().enumerate() {
                            for column in 0..3 {
                                if bits & (4 >> column) != 0 {
                                    self.fill(1 + 4 * i + column, top + row, 1, 1);
                                }
                            }
                        }
                    }
                }
                if pitch == frame.pitch {
                    self.fill(area.x - 2, y, 1, bottom - y - 1);
                }
            }
            let mut occupied = [false; 32];
            for note in frame
                .notes
                .iter()
                .filter(|n| n.tick >= grid.start && n.key == pitch)
            {
                occupied[((note.tick - grid.start) / STEP) as usize] = true;
            }
            for (offset, &on) in occupied[..frame.count].iter().enumerate() {
                let (x, end) = grid.column(offset);
                let step = frame.first + offset;
                let cursor = step == frame.step && pitch == frame.pitch;
                let w = end - x - 1;
                let h = bottom - y - 1;
                self.ink = if cursor {
                    Role::Value
                } else if on {
                    if row % 2 == 0 {
                        Role::Brand
                    } else {
                        Role::Edit
                    }
                } else {
                    Role::Track
                };
                self.fill(x, y, w, h);
                if cursor {
                    self.ink = Role::OnFocus;
                    if on {
                        self.fill(x + w / 2 - 1, y + h / 2 - 1, 2, 2);
                    } else {
                        self.fill(x + 1, y + 1, w - 2, h - 2);
                    }
                } else if !on {
                    self.ink = Role::Tick;
                    self.fill(x + w / 2, y + h / 2, 1, 1);
                }
            }
        }
    }

    pub(super) fn piano_roll(&mut self, grid: Timeline, frame: &PatternFrame) {
        let area = grid.area;
        let rows = (area.height / 2).clamp(5, 25);
        let highest = frame
            .notes
            .iter()
            .map(|n| n.key as usize)
            .max()
            .unwrap_or(0);
        let lowest = frame
            .notes
            .iter()
            .map(|n| n.key as usize)
            .min()
            .unwrap_or(127);
        let middle = if highest >= lowest && highest - lowest < rows {
            ((highest + lowest) / 2).clamp(
                (frame.pitch as usize).saturating_sub((rows - 1) / 2),
                frame.pitch as usize + rows / 2,
            )
        } else {
            frame.pitch as usize
        };
        let low = middle.saturating_sub(rows / 2).min(128 - rows);
        let top = |key: usize| area.y + (low + rows - 1 - key) * area.height / rows;
        let bottom = |key: usize| area.y + (low + rows - key) * area.height / rows;
        for key in low..low + rows {
            let y = top(key);
            let h = bottom(key) - y;
            let black = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
            let selected = key == usize::from(frame.pitch);
            self.ink = if selected {
                Role::Value
            } else if black {
                Role::Track
            } else {
                Role::Secondary
            };
            self.fill(0, y, area.x - 2, h);
            if black {
                self.ink = Role::Background;
                self.fill(0, y, (area.x - 2) * 2 / 3, h);
            }
            if key % 12 == 0 || selected {
                self.ink = if selected { Role::Rule } else { Role::Tick };
                for x in (area.x..area.x + area.width).step_by(4) {
                    self.fill(x, y + h / 2, 1, 1);
                }
            }
        }
        // Draw labels last so adjacent keys cannot overpaint their glyphs.
        for key in low..low + rows {
            let y = top(key);
            let h = bottom(key) - y;
            if key % 12 == 0
                && area.x >= 24
                && h >= 3
                && y >= area.y + 2
                && y + 6 <= area.y + area.height
            {
                self.ink = Role::OnFocus;
                self.fill(0, y - 2, 19, 8);
                self.ink = Role::Label;
                self.text(0, y - 2, &crate::midi_note_name(key as u8), 3, 1);
            }
        }
        let (left, right) = grid.column(frame.step - frame.first);
        self.ink = Role::Focus;
        for y in (area.y..area.y + area.height).step_by(3) {
            self.fill(left, y, 1, 1);
        }
        for note in frame
            .notes
            .iter()
            .filter(|note| !note.selected)
            .chain(frame.notes.iter().filter(|note| note.selected))
        {
            let pitch = note.key as usize;
            if !(low..low + rows).contains(&pitch) {
                continue;
            }
            let x = grid.x(note.tick).min(area.x + area.width - 1);
            let w = grid.x(note.end).saturating_sub(x + 1).max(1);
            let h = bottom(pitch) - top(pitch);
            self.ink = if note.selected {
                Role::Value
            } else if note.velocity > 100 {
                Role::Active
            } else {
                Role::Brand
            };
            self.fill(x, top(pitch), w, h - usize::from(h > 3));
            if note.selected && w >= 4 {
                self.ink = Role::OnFocus;
                self.fill(x + 1, top(pitch), 1, h - 1);
            }
        }
        if !frame.notes.iter().any(|note| note.selected) {
            self.ink = Role::Value;
            self.fill(left, top(frame.pitch as usize), right - left - 1, 1);
        }
    }
}
