use super::typography::{Align, Face};
use super::{Area, Canvas, Role};
use crate::small::SoftKey;
mod tab;

impl Canvas {
    pub(super) fn footer(&mut self, keys: [SoftKey; 4], hide_inactive: bool) {
        let top = self.grid.top + self.grid.body;
        let height = self.grid.height - top;
        let top_gap = usize::from(height > 9);
        let gutter = if self.viewport.spacious() {
            (self.grid.width / 85).max(2)
        } else if self.grid.width >= 192 {
            2
        } else {
            1
        };
        for (index, key) in keys.into_iter().enumerate() {
            if hide_inactive && key == SoftKey::Unavailable {
                continue;
            }
            let left = index * self.grid.width / 4;
            let width = (index + 1) * self.grid.width / 4 - left;
            let area = Area {
                x: left + gutter,
                y: top + top_gap,
                width: width - 2 * gutter,
                height: height - top_gap,
            };
            let highlighted = match key {
                SoftKey::Power(active) | SoftKey::Mute(active) | SoftKey::Solo(active) => active,
                _ => index == 0 && key.enabled(),
            };
            self.key_face(area, key, highlighted);
        }
    }

    fn key_face(&mut self, area: Area, key: SoftKey, primary: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let radius: usize = if height >= 10 { 2 } else { 1 };
        let accent = key.accent();
        let disabled = accent == Role::Disabled;
        let edge = if disabled {
            Role::Disabled
        } else if primary {
            accent
        } else {
            Role::Rule
        };
        let face = if disabled {
            Role::Background
        } else if primary {
            accent
        } else {
            Role::Face
        };
        if self.viewport.spacious() {
            self.open_tab(area, edge, face);
        } else {
            for row in 0..height {
                let inset = radius.saturating_sub(row);
                self.ink = edge;
                self.fill(x + inset, y + row, width - inset * 2, 1);
                // Break the outline on a one-bit panel without eroding tiny glyphs.
                if disabled {
                    self.ink = Role::Background;
                    if row == 0 {
                        for column in (inset + 1..width - inset).step_by(2) {
                            self.fill(x + column, y, 1, 1);
                        }
                    } else if row % 2 == 1 {
                        self.fill(x + inset, y + row, width - 2 * inset, 1);
                    }
                }
                // Open the lower edge where the tab meets the display bezel.
                if row > 0 {
                    self.ink = face;
                    self.fill(x + inset + 1, y + row, width - 2 * inset - 2, 1);
                }
            }
        }
        let label = match key {
            SoftKey::Apply if width < 36 => "USE",
            SoftKey::Tools if width < 36 => "OPT",
            SoftKey::Point if width < 36 => "SET",
            SoftKey::Tempo if width < 36 => "BPM",
            SoftKey::Launch if width < 40 => "GO",
            SoftKey::Slots if width < 36 => "ABCD",
            SoftKey::Mute(_) => "MUTE",
            SoftKey::Solo(_) => "SOLO",
            SoftKey::ClearPeaks if width < 32 => "CLR",
            SoftKey::Reset if width < 32 => "RST",
            _ => key.label(),
        };
        let icon_only = matches!(
            key,
            SoftKey::Decrease
                | SoftKey::Increase
                | SoftKey::DisabledDecrease
                | SoftKey::DisabledIncrease
                | SoftKey::Unavailable
        );
        if self.viewport.spacious() {
            self.vector_legend(area, key, primary, (!icon_only).then_some(label));
            return;
        }
        let full_width = label.len() * 6 + 9;
        let text_width = condensed_width(label);
        let compact_width = text_width + 9;
        let label_only = matches!(
            key,
            SoftKey::Delete
                | SoftKey::Discard
                | SoftKey::Cancel
                | SoftKey::Install
                | SoftKey::Retry
        ) && width < compact_width + 4
            && width >= text_width + 2;
        let padding = if key == SoftKey::Pause { 2 } else { 4 };
        let (used, compact) = if label_only {
            (text_width, true)
        } else if icon_only || width < compact_width + padding {
            (7, false)
        } else if width >= 38 && width >= full_width + 5 && height >= 10 {
            (full_width, false)
        } else {
            (compact_width, true)
        };
        let left = x + (width - used) / 2;
        let top = y + (height - 7) / 2;
        self.ink = if primary { Role::OnFocus } else { accent };
        if !label_only {
            for (row, bits) in key.icon().iter().enumerate() {
                for column in 0..7 {
                    if bits & (64 >> column) != 0 {
                        self.fill(left + column, top + row, 1, 1);
                    }
                }
            }
        }
        if used == 7 {
            return;
        }
        self.ink = if disabled {
            Role::Disabled
        } else if primary {
            Role::OnFocus
        } else {
            Role::Label
        };
        if compact {
            self.condensed_text(if label_only { left } else { left + 9 }, top + 1, label);
        } else {
            self.text(left + 10, top, label, label.len(), 1);
        }
    }

    fn vector_legend(&mut self, area: Area, key: SoftKey, primary: bool, label: Option<&str>) {
        let scale = self.grid.scale;
        let size = (area.height - 4).min(area.width / 3);
        let icon = (size * 4 / 5).max(8);
        let gap = (size / 4).max(2);
        let label_width = label.map_or(0, |text| {
            Face::Label
                .width(text, size * scale)
                .div_ceil(scale)
                .min(area.width - icon - gap - 6)
        });
        let used = icon + label_width + if label.is_some() { gap } else { 0 };
        let left = area.x + (area.width - used) / 2;
        self.symbol(
            key.vector_icon(),
            Area {
                x: left,
                y: area.y + (area.height - icon).div_ceil(2),
                width: icon,
                height: icon,
            },
            if primary { Role::OnFocus } else { key.accent() },
        );
        if let Some(label) = label {
            let ink = if primary {
                Role::OnFocus
            } else if key.enabled() {
                Role::Label
            } else {
                Role::Disabled
            };
            self.typeset(
                Area {
                    x: left + icon + gap,
                    y: area.y + (area.height - size) / 2,
                    width: label_width,
                    height: size,
                },
                label,
                Face::Label,
                ink,
                Align::Center,
            );
        }
    }

    pub(super) fn condensed_text(&mut self, mut pen: usize, y: usize, label: &str) {
        for letter in label.bytes() {
            let columns = if matches!(letter, b'N' | b'M') { 4 } else { 3 };
            for (row, bits) in condensed(letter).iter().enumerate() {
                for column in 0..columns {
                    if bits & (1 << (columns - column - 1)) != 0 {
                        self.fill(pen + column, y + row, 1, 1);
                    }
                }
            }
            pen += columns + 1;
        }
    }
}

pub(super) fn condensed_width(label: &str) -> usize {
    (label.len() * 4 + label.bytes().filter(|c| matches!(c, b'N' | b'M')).count()).saturating_sub(1)
}

/// Five-pixel capitals for the short legends on 128-pixel controllers.
pub(super) fn condensed(letter: u8) -> [u8; 5] {
    match letter {
        b'0' => [7, 5, 5, 5, 7],
        b'1' => [2, 6, 2, 2, 7],
        b'2' => [7, 1, 7, 4, 7],
        b'3' => [7, 1, 7, 1, 7],
        b'4' => [5, 5, 7, 1, 1],
        b'5' => [7, 4, 7, 1, 7],
        b'6' => [7, 4, 7, 5, 7],
        b'7' => [7, 1, 2, 2, 2],
        b'8' => [7, 5, 7, 5, 7],
        b'9' => [7, 5, 7, 1, 7],
        b'-' => [0, 0, 7, 0, 0],
        b'#' => [5, 7, 5, 7, 5],
        b'\'' => [2, 2, 0, 0, 0],
        b',' => [0, 0, 0, 2, 4],
        b' ' => [0; 5],
        b'~' => [0, 0, 0, 0, 5],
        b'.' => [0, 0, 0, 0, 2],
        b'/' => [1, 1, 2, 4, 4],
        b'+' => [0, 2, 7, 2, 0],
        b'%' => [5, 1, 2, 4, 5],
        b'&' => [2, 5, 2, 5, 3],
        b'J' => [1, 1, 1, 5, 2],
        b'Q' => [2, 5, 5, 7, 3],
        b'Z' => [7, 1, 2, 4, 7],
        b'A' => [2, 5, 7, 5, 5],
        b'B' => [6, 5, 6, 5, 6],
        b'C' => [3, 4, 4, 4, 3],
        b'D' => [6, 5, 5, 5, 6],
        b'E' => [7, 4, 6, 4, 7],
        b'F' => [7, 4, 6, 4, 4],
        b'G' => [7, 4, 5, 5, 7],
        b'H' => [5, 5, 7, 5, 5],
        b'W' => [5, 5, 7, 7, 5],
        b'I' => [7, 2, 2, 2, 7],
        b'K' => [5, 5, 6, 5, 5],
        b'M' => [9, 15, 15, 9, 9],
        b'L' => [4, 4, 4, 4, 7],
        b'Y' => [5, 5, 2, 2, 2],
        b'N' => [9, 13, 11, 9, 9],
        b'O' => [2, 5, 5, 5, 2],
        b'P' => [6, 5, 6, 4, 4],
        b'R' => [6, 5, 6, 5, 5],
        b'S' => [3, 4, 2, 1, 6],
        b'T' => [7, 2, 2, 2, 2],
        b'U' => [5, 5, 5, 5, 7],
        b'V' => [5, 5, 5, 5, 2],
        b'X' => [5, 5, 2, 5, 5],
        _ => [7, 1, 2, 0, 2],
    }
}
