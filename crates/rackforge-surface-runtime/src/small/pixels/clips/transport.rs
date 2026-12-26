use super::{Canvas, Role};
use crate::small::Transport;
impl Canvas {
    pub(super) fn transport_header(&mut self, clock: Transport) {
        if self.context_width < self.grid.width {
            let label = if clock.running { "RUN" } else { "STOP" };
            self.section_context(label, &Transport::tempo_label(clock.tenths));
            return;
        }
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 8) / 2;
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        self.ink = if clock.running {
            Role::Active
        } else {
            Role::Value
        };
        self.fill(0, 0, 11, height - 1);
        self.ink = Role::OnFocus;
        if clock.running {
            for col in 0..4 {
                self.fill(4 + col, y + col, 1, 7 - 2 * col);
            }
        } else {
            self.fill(3, y + 1, 2, 5);
            self.fill(7, y + 1, 2, 5);
        }
        let tempo = Transport::tempo_label(clock.tenths);
        self.ink = Role::Value;
        self.text(14, y, &tempo, 5, 1);
        let mut left = 14 + tempo.len() * 6 + 3;
        if width >= 168 {
            self.ink = Role::Secondary;
            self.text(left, y, "BPM", 3, 1);
            left += 24;
        }
        let position = format!("{:02}.{}", clock.bar, clock.beat);
        let mut right = width - 1;
        self.ink = Role::Label;
        if position.len() * 6 + left + 8 <= width {
            right -= position.len() * 6;
            self.text(right, y, &position, position.len(), 1);
            right -= 2;
        }
        if width >= 150 && right > left + 48 {
            let signature = format!("{}/{}", clock.beats, clock.unit);
            right -= signature.len() * 6 + 4;
            self.ink = Role::Edit;
            self.text(right, y, &signature, signature.len(), 1);
            right -= 2;
        }
        let beats = usize::from(clock.beats.max(1));
        let beat = usize::from(clock.beat.clamp(1, clock.beats.max(1)) - 1);
        let length = right - left;
        let phase = usize::from(clock.phase.min(999));
        let divisions = if length >= beats * 3 { beats } else { 1 };
        let progress = length * (beat * 1000 + phase) / (beats * 1000);
        for i in 0..divisions {
            let start = i * length / divisions;
            let end = (i + 1) * length / divisions - 1;
            let selected = divisions == 1 || i == beat;
            self.ink = if selected { Role::Rule } else { Role::Track };
            self.fill(left + start, y + 2, end - start, 3);
            // Show future beat divisions even on a one-bit panel.
            if !selected && start > progress {
                self.ink = Role::Tick;
                self.fill(left + start, y + 2, 1, 3);
            }
            self.ink = Role::Brand;
            self.fill(left + start, y + 2, progress.clamp(start, end) - start, 3);
            if selected {
                self.ink = Role::Label;
                self.fill(left + progress, y, 1, 7);
            }
        }
    }

    pub(super) fn tempo_ruler(&mut self, tenths: u16) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let scale = (height / 17).clamp(1, 4).min(width / 32);
        let label = Transport::tempo_label(tenths);
        self.ink = Role::Value;
        self.centered(top + height / 4 - 7 * scale / 2, &label, scale);
        let middle = width / 2;
        let base = top + height - 2;
        let spacing = (width / 22).clamp(3, 16);
        let max_height = (height / 3).min(22);
        let first = (tenths / 10)
            .saturating_sub((middle / spacing + 1) as u16)
            .max(20);
        let last = (tenths / 10 + (middle / spacing + 1) as u16).min(400);
        for bpm in first..=last {
            let offset = (i32::from(10 * bpm) - i32::from(tenths)) * spacing as i32 / 10;
            let x = middle as i32 + offset;
            if x < 1 || x >= width as i32 - 1 {
                continue;
            }
            let major = bpm % 5 == 0;
            let length = if major { max_height } else { max_height / 2 };
            self.ink = if major { Role::Secondary } else { Role::Rule };
            self.fill(x as usize, base + 1 - length, 1, length);
            if major && height >= 60 && spacing >= 5 && x >= 10 && x + 10 < width as i32 {
                self.text(
                    x as usize - 9,
                    base - max_height - 9,
                    &bpm.to_string(),
                    3,
                    1,
                );
            }
        }
        self.ink = Role::Focus;
        self.fill(middle - 1, base - max_height, 3, max_height + 1);
        self.fill(middle - 2, base - max_height, 5, 1);
    }
}
