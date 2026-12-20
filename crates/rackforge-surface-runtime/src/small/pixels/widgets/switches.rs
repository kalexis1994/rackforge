use super::{Area, Canvas, Role};

impl Canvas {
    pub(super) fn toggle(&mut self, area: Area, on: bool) {
        let radius = ((area.height - 1) / 2).min((area.width - 1) / 4).min(11);
        let left = area.x + area.width / 2 - radius;
        let right = left + radius * 2;
        let center = area.y + area.height / 2;
        let thumb = if on { right } else { left };
        for x in left - radius..=right + radius {
            let edge = x.clamp(left, right);
            for y in center - radius..=center + radius {
                let dy = y.abs_diff(center).pow(2);
                let distance = x.abs_diff(edge).pow(2) + dy;
                if distance > radius.pow(2) {
                    continue;
                }
                self.ink = if x.abs_diff(thumb).pow(2) + dy <= (radius - 3).pow(2) {
                    Role::Label
                } else if distance > (radius - 2).pow(2) {
                    if on { Role::Meter } else { Role::Rule }
                } else {
                    Role::Face
                };
                self.fill(x, y, 1, 1);
            }
        }
    }

    pub(super) fn selector(&mut self, area: Area, selected: usize, count: usize) {
        let width = area.width.min(76);
        let slots = count.min((width - 12) / 5).max(1);
        let focus = selected.min(count.saturating_sub(1)) % slots;
        let left = area.x + (area.width - width) / 2;
        let mid = area.y + area.height / 2;
        self.ink = Role::Label;
        self.text(left, mid - 3, "<", 1, 1);
        self.text(left + width - 5, mid - 3, ">", 1, 1);
        let half = (area.height / 4).clamp(3, 7);
        for index in 0..slots {
            let x = 6 + index * (width - 12) / slots;
            let span = 6 + (index + 1) * (width - 12) / slots - x;
            self.ink = if index == focus {
                Role::Edit
            } else {
                Role::Rule
            };
            let h = if index == focus { half } else { 1 };
            self.fill(left + x + 1, mid - h, span - 2, h * 2 + 1);
        }
    }

    pub(super) fn trigger(&mut self, area: Area) {
        let scale = (area.height / 15).min(area.width / 21).clamp(1, 3);
        let left = area.x + (area.width - scale * 21) / 2;
        let top = area.y + (area.height - scale * 15) / 2;
        self.ink = Role::Peak;
        self.fill(left + scale, top, 19 * scale, 15 * scale);
        self.fill(left, top + scale, 21 * scale, 13 * scale);
        self.ink = Role::OnFocus;
        for (row, (offset, width)) in [
            (10, 4),
            (9, 4),
            (9, 3),
            (8, 3),
            (7, 4),
            (7, 8),
            (10, 4),
            (10, 3),
            (9, 3),
            (9, 2),
            (8, 2),
        ]
        .into_iter()
        .enumerate()
        {
            self.fill(
                left + offset * scale,
                top + (row + 2) * scale,
                width * scale,
                scale,
            );
        }
    }
}
