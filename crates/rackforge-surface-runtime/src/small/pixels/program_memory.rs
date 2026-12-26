//! Discrete program positions stay readable on a one-bit LCD.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role, program_card::title_scale};
use crate::small::{
    plugin_interface::{BankMarker, ProgramAddress},
    program_card::ProgramMemory,
};

impl Canvas {
    pub(super) fn program_memory(&mut self, memory: &ProgramMemory, title: &str, area: Area) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let [a, b] = memory.address.digits;
        let prefix = match memory.address.marker {
            BankMarker::Group { letter, .. } => format!("{}{a}{b} ", char::from(letter)),
            _ => format!("{a}-{b} "),
        };
        let name = title.strip_prefix(&prefix).unwrap_or(title);
        if self.viewport.spacious() {
            self.memory_ribbon(area, memory, name);
            return;
        }
        if width < 60 && matches!(memory.address.marker, BankMarker::Group { .. }) {
            self.ink = Role::Peak;
            self.fill(x, y + (height - 9) / 2, 16, 9);
            self.ink = Role::OnFocus;
            self.condensed_text(x + 2, y + (height - 5) / 2, prefix.trim_end());
            self.program_title(name, x + 18, y, width - 18, height);
            return;
        }
        if height < 26 || width < 70 {
            let inset = self.display_address(memory.address, x, y + (height - 11) / 2, 1) + 2;
            self.program_title(name, x + inset, y, width - inset, height);
            return;
        }

        let scale = (width / 70).min(height / 30).clamp(1, 4);
        let ribbon = scale * 11 + 2;
        let inset = self.display_address(memory.address, x, y + 1, scale) + 3 * scale;
        if let BankMarker::Group { buttons, .. } = memory.address.marker {
            self.patch_buttons(
                Area {
                    x: x + inset,
                    y: y + 1,
                    width: width - inset,
                    height: 11 * scale,
                },
                buttons,
                b,
            );
        } else {
            let size = title_scale(&memory.bank, width - inset, scale);
            self.ink = Role::Secondary;
            self.program_line(
                x + inset,
                y + (ribbon - 7 * size) / 2,
                width - inset,
                &memory.bank,
                size,
            );
        }

        let room = height - ribbon;
        let size = title_scale(name, width, room / 7);
        if size >= 2 * scale || !name.contains(' ') || room < 16 {
            self.ink = Role::Label;
            self.program_line(x, y + ribbon + (room - 7 * size) / 2, width, name, size);
        } else {
            self.program_title(name, x, y + ribbon, width, room);
        }
    }

    fn memory_ribbon(&mut self, area: Area, memory: &ProgramMemory, name: &str) {
        let [a, b] = memory.address.digits;
        let code = match memory.address.marker {
            BankMarker::Group { letter, .. } => format!("{}{a}{b}", char::from(letter)),
            BankMarker::PointAfter(0) => format!("{a}.{b}"),
            BankMarker::PointAfter(1) => format!("{a}{b}."),
            _ => format!("{a}{b}"),
        };
        let height = (area.height / 3).clamp(10, 21);
        let gap = (height / 4).max(2);
        let width = (height * 2).min(area.width / 3);
        let badge = Area {
            width,
            height,
            ..area
        };
        self.rounded_panel(badge, 2, Role::Peak);
        self.typeset(badge, &code, Face::Label, Role::OnFocus, Align::Center);
        let bank = Area {
            x: area.x + width + gap,
            width: area.width - width - gap,
            height,
            ..area
        };
        if let BankMarker::Group { buttons, .. } = memory.address.marker {
            let pitch = (bank.width / usize::from(buttons)).min(height + 2);
            for index in 0..buttons {
                let active = b == index + 1;
                let button = Area {
                    x: bank.x + usize::from(index) * pitch,
                    width: pitch - 1,
                    ..bank
                };
                self.rounded_panel(button, 2, if active { Role::Brand } else { Role::Strip });
                self.typeset(
                    button,
                    &(index + 1).to_string(),
                    Face::Label,
                    if active {
                        Role::OnFocus
                    } else {
                        Role::Secondary
                    },
                    Align::Center,
                );
            }
        } else {
            self.typeset(
                bank,
                &memory.bank,
                Face::Label,
                Role::Secondary,
                Align::Left,
            );
        }
        self.display_title(
            Area {
                y: area.y + height + gap,
                height: area.height - height - gap,
                ..area
            },
            name,
        );
    }

    fn patch_buttons(&mut self, area: Area, count: u8, selected: u8) {
        let pitch = (area.width / usize::from(count)).min(area.height);
        let gap = (pitch / 5).max(1);
        let cap = pitch - gap;
        let top = area.y + (area.height - cap) / 2;
        for index in 0..count {
            let left = area.x + usize::from(index) * pitch;
            let active = index + 1 == selected;
            self.ink = if active { Role::Brand } else { Role::Strip };
            self.fill(left, top, cap, cap);
            self.ink = if active {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            if cap >= 9 {
                self.glyph(left + (cap - 5) / 2, top + (cap - 7) / 2, b'1' + index, 1);
            } else if cap >= 7 {
                self.condensed_text(
                    left + (cap - 3) / 2,
                    top + (cap - 5) / 2,
                    &(index + 1).to_string(),
                );
            } else if !active {
                self.fill(left + 1, top + 1, cap - 2, cap - 2);
                self.ink = Role::Strip;
                if cap > 4 {
                    self.fill(left + 2, top + 2, cap - 4, cap - 4);
                }
            }
        }
    }

    fn display_address(
        &mut self,
        address: ProgramAddress,
        x: usize,
        y: usize,
        scale: usize,
    ) -> usize {
        let offset = if let BankMarker::Group { letter, .. } = address.marker {
            self.ink = Role::Brand;
            self.fill(x, y, 9 * scale, 11 * scale);
            self.ink = Role::OnFocus;
            self.glyph(x + 2 * scale, y + 2 * scale, letter, scale);
            10 * scale
        } else {
            0
        };
        let x = x + offset;
        self.ink = Role::Peak;
        self.fill(x, y, 17 * scale, 11 * scale);
        self.ink = Role::OnFocus;
        for (i, digit) in address.digits.iter().enumerate() {
            let left = x + (1 + 8 * i) * scale;
            self.segment_digit(left, y + scale, *digit, scale);
            if address.marker == BankMarker::PointAfter(i) {
                self.fill(left + 6 * scale, y + 9 * scale, scale, scale);
            }
        }
        offset + 17 * scale
    }

    fn segment_digit(&mut self, x: usize, y: usize, digit: u8, scale: usize) {
        if digit == 1 {
            self.fill(x + 2 * scale, y, scale, 9 * scale);
            self.fill(x + scale, y + scale, scale, scale);
            self.fill(x + scale, y + 8 * scale, 3 * scale, scale);
            return;
        }
        // Start at the top, clockwise around the perimeter, then the bridge.
        const SEGMENTS: [u8; 10] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
        let bars = [
            (0, 0, 5, 1),
            (4, 0, 1, 5),
            (4, 4, 1, 5),
            (0, 8, 5, 1),
            (0, 4, 1, 5),
            (0, 0, 1, 5),
            (0, 4, 5, 1),
        ];
        for (bit, (dx, dy, w, h)) in bars.into_iter().enumerate() {
            if SEGMENTS[digit as usize] & (1 << bit) != 0 {
                self.fill(x + dx * scale, y + dy * scale, w * scale, h * scale);
            }
        }
    }
}
