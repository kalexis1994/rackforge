use super::{Area, Canvas, Position, Role};

impl Canvas {
    pub(in crate::small::pixels) fn pan(&mut self, area: Area, position: Position) {
        let mid = area.y + area.height / 2;
        let center = area.x + area.width / 2;
        let half = area.width / 2 - 11;
        let cursor = center - half + position.at(2 * half);
        self.ink = Role::Secondary;
        self.text(area.x, mid - 3, "L", 1, 1);
        self.text(area.x + area.width - 5, mid - 3, "R", 1, 1);
        let radius = (area.height / 3).clamp(4, 12);
        self.ink = Role::Track;
        self.fill(center - half, mid - 1, half * 2 + 1, 3);
        for i in 0..=8 {
            let h = if i == 4 {
                radius
            } else if i % 2 == 0 {
                3
            } else {
                1
            };
            self.ink = if i == 4 { Role::Label } else { Role::Rule };
            self.fill(center - half + half * i / 4, mid - h, 1, 2 * h + 1);
        }
        self.ink = if cursor < center {
            Role::Brand
        } else {
            Role::Edit
        };
        self.fill(center.min(cursor), mid - 1, center.abs_diff(cursor) + 1, 3);
        self.ink = Role::Value;
        self.fill(cursor - 2, mid - radius + 1, 5, 2 * radius - 1);
        self.ink = Role::OnFocus;
        self.fill(cursor, mid - radius + 2, 1, 2 * radius - 3);
    }
}
