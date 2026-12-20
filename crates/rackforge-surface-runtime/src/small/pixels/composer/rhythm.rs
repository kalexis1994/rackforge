use super::{Area, Canvas, Hit, Role};

impl Canvas {
    pub(super) fn rhythm(&mut self, area: Area, hits: &[Hit]) {
        let steps = hits.len();
        let pulses = hits.iter().filter(|n| n.key().is_some()).count();
        let diameter = area.height.min(area.width / 2);
        let show_wheel = diameter >= 24 && diameter >= steps + 4;
        let mut x = area.x;
        let mut width = area.width;
        if show_wheel {
            let radius = (diameter - 6) / 2;
            let left = (area.width / 8).saturating_sub(diameter / 2);
            let middle = (area.x + left + diameter / 2, area.y + area.height / 2);
            let point = |i: usize| {
                let angle = std::f64::consts::TAU * i as f64 / steps as f64;
                (
                    (middle.0 as f64 + radius as f64 * angle.sin()).round() as usize,
                    (middle.1 as f64 - radius as f64 * angle.cos()).round() as usize,
                )
            };
            let active: Vec<_> = hits
                .iter()
                .enumerate()
                .filter_map(|(i, h)| h.key().map(|_| point(i)))
                .collect();
            self.ink = Role::Edit;
            for (&p, &q) in active.iter().zip(active.iter().cycle().skip(1)) {
                self.trace(p, q, false, false);
            }
            let size = if diameter >= 60 && steps <= 24 { 5 } else { 3 };
            for (i, hit) in hits.iter().enumerate() {
                let (cx, cy) = point(i);
                self.ink = if i == 0 {
                    Role::Value
                } else if hit.key().is_some() {
                    Role::Brand
                } else {
                    Role::Secondary
                };
                let side = if hit.key().is_some() { size } else { 1 };
                self.fill(cx - side / 2, cy - side / 2, side, side);
                if side > 1 {
                    self.ink = Role::Background;
                    self.fill(cx, cy, 1, 1);
                }
            }
            self.ink = Role::Value;
            self.fill(middle.0 - 1, middle.1 - radius - 3, 3, 1);
            x = middle.0 + diameter / 2 + 3;
            width = area.x + area.width - x;
        }
        let label = format!("{pulses} / {steps}");
        let show_label = area.height >= 19 && width >= label.len() * 6;
        let rows = if width / steps < 4 { 2 } else { 1 };
        let columns = steps.div_ceil(rows);
        let scale = if width >= label.len() * 12 && area.height >= 38 {
            2
        } else {
            1
        };
        let text_height = if show_label { scale * 7 + 3 } else { 0 };
        let row_height = ((area.height - text_height) / rows).min(15);
        let top = area.y + (area.height - rows * row_height - text_height) / 2;
        if show_label {
            self.ink = Role::Value;
            self.label_in(x, width, top, &label, scale);
        }
        for (i, &hit) in hits.iter().enumerate() {
            let col = i % columns;
            let left = x + col * width / columns;
            let w = (x + (col + 1) * width / columns - left)
                .saturating_sub(1)
                .max(1);
            let y = top + text_height + i / columns * row_height;
            let h = row_height - 1;
            match hit {
                Hit::Rest => {
                    self.ink = Role::Track;
                    self.fill(left, y, w, h);
                    self.ink = Role::Tick;
                    self.fill(left + w / 2, y + h / 2, 1, 1);
                }
                _ => {
                    self.ink = if i == 0 { Role::Value } else { Role::Brand };
                    self.fill(left, y, w, h);
                    if matches!(hit, Hit::Occupied(_)) && w > 2 {
                        self.ink = Role::Background;
                        self.fill(left + 1, y + 1, w - 2, h - 2);
                    }
                }
            }
        }
    }

    /// White ticks show straight sixteenths. Only the second onset in each
    /// pair moves. The pattern's stored ticks stay at their authored positions.
    pub(super) fn swing(&mut self, mut area: Area, amount: u8) {
        if area.width >= 166 && area.height >= 32 {
            self.ink = Role::Secondary;
            self.text(area.x, area.y + area.height / 6 - 3, "GRID", 4, 1);
            self.ink = Role::Value;
            self.text(area.x, area.y + area.height * 5 / 6 - 3, "SWING", 5, 1);
            area.x += 34;
            area.width -= 34;
        }
        let pairs = if area.width >= 100 { 4 } else { 2 };
        let top = area.y;
        let h = area.height;
        let thick = if h >= 44 { 3 } else { 1 };
        for i in 0..pairs {
            let x = area.x + i * area.width / pairs;
            let w = area.x + (i + 1) * area.width / pairs - x;
            let straight = x + w / 2;
            let delayed = x + (w * usize::from(amount) + 50) / 100;
            self.ink = Role::Face;
            self.fill(x, top, w - 1, h);
            self.ink = Role::Secondary;
            self.fill(x, top, thick, h / 3);
            self.fill(straight, top, thick, h / 3);
            self.ink = Role::Tick;
            self.trace(
                (straight, top + h / 3),
                (delayed, top + h * 2 / 3),
                false,
                false,
            );
            self.ink = Role::Brand;
            self.fill(x, top + h * 2 / 3, thick + 1, h - h * 2 / 3);
            self.fill(x, top + h - 2, delayed - x - 1, 2);
            self.ink = Role::Value;
            self.fill(delayed, top + h * 2 / 3, thick + 1, h - h * 2 / 3);
            self.fill(delayed, top + h - 2, x + w - delayed - 2, 2);
            if h >= 22 {
                self.fill(delayed - 1, top + h * 2 / 3 - 1, thick + 3, 2);
            }
        }
    }
}
