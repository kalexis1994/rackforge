use super::typography::{Align, Face};
use super::{Area, Canvas, Role};
use crate::small::{PlayCarousel, SoftKey};

impl Canvas {
    pub(super) fn play_carousel(&mut self, title: &str, carousel: &PlayCarousel) {
        self.header(
            title,
            &format!("{}/{}", carousel.selected + 1, carousel.total),
        );
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let horizontal = height < 28;
        let scale = (width / 118).min(height / 44).clamp(1, 3);
        let spacious = self.viewport.spacious();
        let caption = if spacious {
            (height / 4).clamp(14, 27)
        } else {
            7 * scale
        };
        let gap = (height / 16).clamp(2, 7);
        let size = if horizontal {
            height - 2
        } else {
            let padding = if spacious { height / 6 } else { 2 };
            (height - caption - gap - padding).min(width / 2)
        };
        let x = if horizontal { 2 } else { (width - size) / 2 };
        let y = if horizontal {
            top + 1
        } else {
            top + (height - size - caption - gap) / 2
        };
        let padding = (size / 8).clamp(1, 8);
        self.symbol_tile(
            Area {
                x,
                y,
                width: size,
                height: size,
            },
            Role::Focus,
        );
        self.symbol(
            carousel.symbol.drawing(),
            Area {
                x: x + padding,
                y: y + padding,
                width: size - 2 * padding,
                height: size - 2 * padding,
            },
            Role::OnFocus,
        );

        if horizontal {
            let left = x + size + gap;
            self.play_caption(
                carousel,
                left,
                width - left,
                top + (height - caption) / 2,
                scale,
            );
        } else {
            if carousel.total > 1 {
                self.play_neighbors(carousel, x, y + size / 2, size);
            }
            if spacious {
                let mut label = carousel.label.clone();
                if let Some(count) = carousel.count {
                    label.push_str(&format!("  ·  {count}"));
                }
                let color = if carousel.active {
                    Role::Active
                } else {
                    Role::Label
                };
                self.typeset(
                    Area {
                        x: 6,
                        y: y + size + gap,
                        width: width - 12,
                        height: caption,
                    },
                    &label,
                    Face::Title,
                    color,
                    Align::Center,
                );
            } else {
                self.play_caption(carousel, 0, width, y + size + gap, scale);
            }
        }
    }

    fn play_neighbors(
        &mut self,
        carousel: &PlayCarousel,
        margin: usize,
        middle: usize,
        size: usize,
    ) {
        let width = self.grid.width;
        let radius = (size / 8).clamp(2, 5);
        let inset = (margin / 5).clamp(3, 12);
        let available = margin - inset - radius;
        let edge = (size * 3 / 5).min(available.saturating_sub(4));
        let preview = carousel.neighbors.as_ref().filter(|_| edge >= 10);
        let offset = if preview.is_some() { inset } else { margin / 2 };
        for side in 0..2 {
            if let Some(neighbors) = preview {
                let left = (available - edge) / 2;
                self.symbol(
                    neighbors[side].drawing(),
                    Area {
                        x: if side == 0 { left } else { width - left - edge },
                        y: middle - edge / 2,
                        width: edge,
                        height: edge,
                    },
                    Role::Secondary,
                );
            }
            if self.viewport.spacious() {
                let key = if side == 0 {
                    SoftKey::Previous
                } else {
                    SoftKey::Next
                };
                let size = 2 * radius + 1;
                let x = margin - offset - radius;
                self.symbol(
                    key.vector_icon(),
                    Area {
                        x: if side == 0 { x } else { width - x - size },
                        y: middle - radius,
                        width: size,
                        height: size,
                    },
                    Role::Brand,
                );
                continue;
            }
            self.ink = Role::Brand;
            for row in 0..=2 * radius {
                let x = margin - offset - radius + row.abs_diff(radius);
                self.fill(
                    if side == 0 { x } else { width - x - 2 },
                    middle + row - radius,
                    2,
                    1,
                );
            }
        }
    }

    fn play_caption(
        &mut self,
        carousel: &PlayCarousel,
        left: usize,
        width: usize,
        y: usize,
        scale: usize,
    ) {
        let marker = if carousel.active { 7 * scale } else { 0 };
        let columns = (width - marker) / (6 * scale);
        let label = if carousel.label.chars().count() <= columns {
            &carousel.label
        } else {
            &carousel.short_label
        };
        let length = label.chars().take(columns).count() * 6 * scale;
        let count = carousel
            .count
            .map(|n| n.to_string())
            .filter(|s| length + (s.len() + 1) * 6 * scale <= width - marker);
        let extra = count.as_ref().map_or(0, |s| (s.len() + 1) * 6 * scale);
        let x = left + (width - length - marker - extra) / 2;
        if carousel.active {
            self.ink = Role::Active;
            for row in 0usize..7 {
                self.fill(x, y + row * scale, (5 - row.abs_diff(3)) * scale, scale);
            }
        }
        self.ink = Role::Label;
        self.text(x + marker, y, label, columns, scale);
        if let Some(count) = count {
            self.ink = Role::Value;
            self.text(
                x + marker + length + 6 * scale,
                y,
                &count,
                count.len(),
                scale,
            );
        }
    }
}
