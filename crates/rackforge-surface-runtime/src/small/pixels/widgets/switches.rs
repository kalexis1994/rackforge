use super::{Area, Canvas, Role};

fn choice_slot(selected: usize, count: usize, slots: usize) -> usize {
    let end = count.saturating_sub(1).max(1) as u128;
    (((selected as u128).min(end) * (slots - 1) as u128 + end / 2) / end) as usize
}

#[test]
fn choice_marker_reaches_both_ends_without_wrapping() {
    for count in [1, 2, 6, 15, 127] {
        let slots = count.min(6);
        let positions: Vec<_> = (0..count).map(|i| choice_slot(i, count, slots)).collect();
        assert_eq!(positions[0], 0);
        assert_eq!(positions[count - 1], slots - 1);
        assert!(positions.is_sorted());
    }
}

impl Canvas {
    pub(super) fn toggle(&mut self, area: Area, on: bool) {
        if self.viewport.spacious() {
            let width = area.width.min(area.height * 2).min(76);
            let height = width / 2;
            let x = area.x + (area.width - width) / 2;
            let y = area.y + (area.height - height) / 2;
            let inset = (height / 8).max(1);
            let side = height - 2 * inset;
            self.rounded_panel(
                Area {
                    x,
                    y,
                    width,
                    height,
                },
                height / 2,
                if on { Role::Meter } else { Role::Track },
            );
            self.rounded_panel(
                Area {
                    x: if on {
                        x + width - inset - side
                    } else {
                        x + inset
                    },
                    y: y + inset,
                    width: side,
                    height: side,
                },
                side / 2,
                if on { Role::OnFocus } else { Role::Label },
            );
            return;
        }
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
        if self.viewport.spacious() {
            self.choice_position(area, selected, count);
            return;
        }
        let width = area.width.min(76);
        let slots = count.min((width - 12) / 5).max(1);
        let focus = choice_slot(selected, count, slots);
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

    fn choice_position(&mut self, area: Area, selected: usize, count: usize) {
        use crate::small::SoftKey;
        let side = (area.width / 5).clamp(5, 14).min(area.height);
        let mid = area.y + area.height / 2;
        for (key, x) in [
            (SoftKey::Previous, area.x),
            (SoftKey::Next, area.x + area.width - side),
        ] {
            self.symbol(
                key.vector_icon(),
                Area {
                    x,
                    y: mid - side / 2,
                    width: side,
                    height: side,
                },
                Role::Secondary,
            );
        }
        let width = area.width - 2 * side;
        let slots = count.min(width / 5).max(1);
        // Long lists keep the thumb at the relative position, even past the last visible tick.
        let focus = choice_slot(selected, count, slots);
        for i in 0..slots {
            let x = i * width / slots;
            let span = (i + 1) * width / slots - x;
            let height = if i == focus {
                (area.height / 3).clamp(6, 18)
            } else {
                4
            };
            self.rounded_panel(
                Area {
                    x: area.x + side + x + 1,
                    y: mid - height / 2,
                    width: span - 2,
                    height,
                },
                2,
                if i == focus { Role::Edit } else { Role::Rule },
            );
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
