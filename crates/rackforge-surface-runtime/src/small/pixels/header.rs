use super::{Canvas, Role};
use crate::small::{ControlFeedback, Section};

impl Section {
    /// Seven-pixel pictograms retain their silhouettes on a one-bit display.
    fn identity(self) -> (&'static str, [u8; 7]) {
        match self {
            Self::Home => ("", [16, 20, 84, 85, 85, 85, 85]),
            Self::Live => ("LIVE", [8, 28, 42, 8, 8, 20, 34]),
            Self::Play => ("PLAY", [64, 112, 124, 127, 124, 112, 64]),
            Self::Effects => ("FX", [8, 16, 62, 28, 8, 16, 32]),
            Self::Plugin => ("PLUGIN", [20, 20, 127, 65, 62, 8, 8]),
            Self::ProgramBrowser | Self::Program => ("PROGRAM", [31, 17, 17, 17, 113, 115, 3]),
            Self::Midi => ("MIDI", [62, 65, 73, 85, 99, 65, 54]),
            Self::Audio => ("AUDIO", [0, 20, 21, 85, 84, 20, 0]),
            Self::Settings => ("SETTINGS", [0, 127, 32, 127, 4, 127, 16]),
            Self::Wifi => ("WI-FI", [62, 65, 28, 34, 8, 0, 8]),
            Self::Gallery => ("", [119, 85, 119, 0, 119, 85, 119]),
        }
    }
}

impl Canvas {
    pub(super) fn header(&mut self, title: &str, counter: &str) {
        if self.context_width < self.grid.width || self.viewport.spacious() {
            self.section_context(title, counter);
            return;
        }
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 8) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        let (parent, icon) = self.section.identity();
        let mut left = 2;
        let label_width = 6 * title.chars().count();
        let badge = if counter.is_empty() {
            0
        } else {
            7 + 6 * counter.len()
        };
        let room = width.saturating_sub(badge + 4);
        let icon_would_clip = label_width <= room + 1 && label_width + 12 > room + 1;
        if width >= 92 && !icon_would_clip {
            self.ink = Role::Brand;
            for (row, bits) in icon.into_iter().enumerate() {
                for col in 0..7 {
                    if bits & (64 >> col) != 0 {
                        self.fill(left + col, y + row, 1, 1);
                    }
                }
            }
            left += 12;
        }
        let mut right = width - 2;
        if !counter.is_empty() && right - left >= 6 * (counter.len() + 4) + 3 {
            let badge_width = counter.len() * 6 + 3;
            right -= badge_width;
            self.ink = if counter == "EDIT" {
                Role::Edit
            } else {
                Role::Brand
            };
            if height >= 11 {
                self.fill(right, y - 1, badge_width, 9);
                self.ink = Role::OnFocus;
            }
            self.text(right + 2, y, counter, counter.len(), 1);
            right -= 4;
        }
        if !parent.is_empty()
            && !parent.eq_ignore_ascii_case(title)
            && right - left >= (parent.len() + 3 + title.chars().count()) * 6
        {
            self.ink = Role::Secondary;
            self.text(left, y, parent, parent.len(), 1);
            left += 6 * parent.len() + 5;
            self.ink = Role::Brand;
            self.glyph(left, y, b'>', 1);
            left += 11;
        }
        self.ink = Role::Label;
        self.text(left, y, title, (right - left + 1) / 6, 1);
        self.ink = Role::Rule;
        self.fill(0, height - 1, width, 1);
    }

    pub(super) fn control_header(&mut self, feedback: &ControlFeedback) {
        let width = self.context_width;
        if self.viewport.spacious() {
            let mut name = feedback
                .name
                .strip_prefix("MASTER ")
                .unwrap_or(&feedback.name)
                .to_owned();
            if feedback.fn_layer {
                name.insert_str(0, "FN ");
            }
            let mut value = feedback.value.clone();
            if let Some((_, goal)) = &feedback.pickup {
                let pair = format!("{value} > {goal}");
                let size = (self.grid.top - 7) * self.grid.scale;
                if super::typography::Face::Label.width(&pair, size) <= width * self.grid.scale / 2
                {
                    value = pair;
                }
            }
            self.context_line(&name, &value, 4);
            self.travel_bar(feedback, width - 2, false);
            return;
        }
        if width < 64 {
            let name = feedback
                .name
                .strip_prefix("MASTER ")
                .unwrap_or(&feedback.name);
            let has_bar = self.grid.top >= 13;
            self.context_line(name, &feedback.value, if has_bar { 3 } else { 0 });
            if has_bar {
                self.travel_bar(feedback, width - 2, false);
            }
            return;
        }
        let height = self.grid.top;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        let compact = height < 13;
        let y = if compact { (height - 7) / 2 } else { 1 };
        let left = if feedback.fn_layer && width >= 96 {
            self.ink = Role::Edit;
            self.text(1, y, "FN", 2, 1);
            16
        } else {
            2
        };
        let right = if compact {
            width - (width / 3).clamp(24, 80)
        } else {
            width - 2
        };
        let columns = (right - left) / 6;
        let mut value = feedback.value.as_str();
        let mut goal_label = None;
        if let Some((target, goal)) = &feedback.pickup {
            let number = value
                .strip_suffix('%')
                .or_else(|| {
                    let (number, unit) = value.rsplit_once(' ')?;
                    goal.ends_with(&format!(" {unit}")).then_some(number)
                })
                .unwrap_or(value);
            let length = goal.chars().count();
            if number.chars().count() + length + 7 <= columns {
                value = number;
                goal_label = Some((target.at(1000) > feedback.position.at(1000), goal, length));
            }
        }
        let mut value_end = right;
        if let Some((up, goal, length)) = goal_label {
            let goal_start = right - length * 6;
            self.ink = Role::Value;
            self.text(goal_start, y, goal, length, 1);
            let x = goal_start - 9;
            self.ink = Role::Label;
            self.fill(x + 2, y, 1, 7);
            for inset in 1..=2 {
                self.fill(
                    x + 2 - inset,
                    if up { y + inset } else { y + 6 - inset },
                    1,
                    1,
                );
                self.fill(
                    x + 2 + inset,
                    if up { y + inset } else { y + 6 - inset },
                    1,
                    1,
                );
            }
            value_end = goal_start - 12;
        }
        let available = (value_end - left) / 6;
        let count = value
            .chars()
            .count()
            .min(available.saturating_sub(3).max(1));
        self.ink = Role::Label;
        let name_columns = (value_end - left - count * 6 - 2) / 6;
        let name = if width < self.grid.width && feedback.name.chars().count() > name_columns {
            feedback
                .name
                .strip_prefix("MASTER ")
                .unwrap_or(&feedback.name)
        } else {
            &feedback.name
        };
        self.text(left, y, name, name_columns, 1);
        self.ink = if feedback.pickup.is_some() {
            Role::Brand
        } else {
            Role::Active
        };
        self.text(value_end - count * 6, y, value, count, 1);
        self.travel_bar(feedback, right, compact);
    }

    fn travel_bar(&mut self, feedback: &ControlFeedback, right: usize, compact: bool) {
        let width = self.context_width;
        let height = self.grid.top;
        let (start, end, row) = if compact {
            (right + 3, width - 3, height / 2)
        } else {
            (3, width - 4, height - 3)
        };
        let at = start + feedback.position.at(end - start);
        self.ink = Role::Track;
        self.fill(start, row - 1, end - start + 1, 3);
        self.ink = Role::Tick;
        for x in (start..=end).step_by(4) {
            self.fill(x, row, 1, 1);
        }
        self.ink = if feedback.pickup.is_some() {
            Role::Brand
        } else {
            Role::Active
        };
        self.fill(start, row, at - start + 1, 1);
        self.fill(at - 1, row - 1, 3, 3);
        if let Some((target, _)) = &feedback.pickup {
            let hook = start + target.at(end - start);
            self.ink = Role::Value;
            self.fill(hook - 2, row - 2, 5, 1);
            self.fill(hook, row - 1, 1, 3);
        }
    }
}
