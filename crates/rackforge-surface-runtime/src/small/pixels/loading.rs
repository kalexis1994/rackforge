use super::{Canvas, Role};
use crate::small::Loading;

impl Canvas {
    pub(super) fn loading(&mut self, title: &str, loading: &Loading, can_leave: bool) {
        let width = self.grid.width;
        let top = self.grid.top;
        let height = if can_leave {
            self.grid.body
        } else {
            self.grid.height - top
        };
        self.header(title, "");
        let center_y = top + height / 2;
        if height >= 66 {
            let scale = if width >= loading.label.chars().count() * 12 + 8 && height >= 86 {
                2
            } else {
                1
            };
            let label_height = 7 * scale;
            let radius = ((height - label_height - 27) / 2).min(26).min(width / 3);
            let start = top + (height - 2 * radius - label_height - 20) / 2;
            self.spinner(width / 2, start + radius, radius, loading.phase);
            let label_y = start + radius * 2 + 8;
            self.ink = Role::Label;
            self.centered(label_y, &loading.label, scale);
            self.ink = Role::Secondary;
            self.centered(label_y + label_height + 5, &loading.detail, 1);
        } else {
            let radius = ((height - 4) / 2).clamp(5, 14).min(width / 9);
            let text_x = 2 * radius + if width < 80 { 5 } else { 8 };
            self.spinner(radius + 3, center_y, radius, loading.phase);
            let detail = height >= 23;
            let label_y = if detail { center_y - 9 } else { center_y - 3 };
            self.ink = Role::Label;
            self.label_in(text_x, width - text_x - 1, label_y, &loading.label, 1);
            if detail {
                self.ink = Role::Secondary;
                self.label_in(text_x, width - text_x - 1, center_y + 2, &loading.detail, 1);
            }
        }
    }

    // Clockwise spokes with a short luminous trail. The head is also
    // longer and thicker so its motion survives one-bit conversion.
    fn spinner(&mut self, x: usize, y: usize, radius: usize, phase: usize) {
        const RING: [(isize, isize); Loading::STEPS] = [
            (0, -100),
            (50, -87),
            (87, -50),
            (100, 0),
            (87, 50),
            (50, 87),
            (0, 100),
            (-50, 87),
            (-87, 50),
            (-100, 0),
            (-87, -50),
            (-50, -87),
        ];
        for age in (0..Loading::STEPS).rev() {
            let (dx, dy) = RING[(phase + Loading::STEPS - age) % Loading::STEPS];
            let project = |distance: usize| {
                let offset = |component: isize| {
                    (component * distance as isize + 50 * component.signum()) / 100
                };
                (
                    x.wrapping_add_signed(offset(dx)),
                    y.wrapping_add_signed(offset(dy)),
                )
            };
            self.ink = match age {
                0 => Role::Label,
                1..=2 => Role::Brand,
                3..=4 => Role::Tick,
                _ => Role::Track,
            };
            let thickness = match age {
                0 => 2 + radius / 12,
                1..=3 => 1 + radius / 10,
                _ => 1 + radius / 17,
            };
            let inner = match age {
                0 => radius * 2 / 5,
                1..=3 => radius * 3 / 5,
                _ => radius * 2 / 3,
            };
            for distance in inner..=radius - 1 {
                let (px, py) = project(distance);
                self.fill(px - thickness / 2, py - thickness / 2, thickness, thickness);
            }
        }
    }
}
