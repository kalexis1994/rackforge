//! Discrete program positions stay readable on a one-bit LCD.
use super::{Area, Canvas, Role, program_card::title_scale};
use crate::small::{plugin_interface::ProgramAddress, program_card::ProgramMemory};

impl Canvas {
    pub(super) fn program_memory(&mut self, memory: &ProgramMemory, title: &str, area: Area) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let [a, b] = memory.address.digits;
        let name = title.strip_prefix(&format!("{a}-{b} ")).unwrap_or(title);
        if height < 26 || width < 70 {
            self.display_address(memory.address, x, y + (height - 11) / 2, 1);
            self.program_title(name, x + 19, y, width - 19, height);
            return;
        }

        let scale = (width / 70).min(height / 30).clamp(1, 4);
        let ribbon = scale * 11 + 2;
        self.display_address(memory.address, x, y + 1, scale);
        let inset = 20 * scale;
        let size = title_scale(&memory.bank, width - inset, scale);
        self.ink = Role::Secondary;
        self.program_line(
            x + inset,
            y + (ribbon - 7 * size) / 2,
            width - inset,
            &memory.bank,
            size,
        );

        let room = height - ribbon;
        let size = title_scale(name, width, room / 7);
        if size >= 2 * scale || !name.contains(' ') || room < 16 {
            self.ink = Role::Label;
            self.program_line(x, y + ribbon + (room - 7 * size) / 2, width, name, size);
        } else {
            self.program_title(name, x, y + ribbon, width, room);
        }
    }

    fn display_address(&mut self, address: ProgramAddress, x: usize, y: usize, scale: usize) {
        self.ink = Role::Peak;
        self.fill(x, y, 17 * scale, 11 * scale);
        self.ink = Role::OnFocus;
        for (i, digit) in address.digits.iter().enumerate() {
            let left = x + (1 + 8 * i) * scale;
            self.segment_digit(left, y + scale, *digit, scale);
            if address.point_after == Some(i) {
                self.fill(left + 6 * scale, y + 9 * scale, scale, scale);
            }
        }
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
