//! The three destinations share the same focus treatment in color and mono.
use super::{Area, Canvas, Role, footer::condensed_width};
use crate::small::HomeItem;

mod icons;

impl HomeItem {
    fn accent(self) -> Role {
        match self {
            Self::Live => Role::Brand,
            Self::Play => Role::Value,
            Self::Settings => Role::Edit,
        }
    }
}

impl Canvas {
    pub(super) fn home(&mut self, title: &str, selected: HomeItem) {
        let stacked = self.viewport.stacked_home();
        let count = HomeItem::ALL.len();
        let width = self.grid.width;
        let height = self.grid.body;
        let (length, across) = if stacked {
            (height, width)
        } else {
            (width, height)
        };
        let gap = (length / 60).clamp(1, 6);
        let span = (length - gap) / count - gap;
        let margin = (length - count * span - (count - 1) * gap) / 2;
        let inset = (across / 18).clamp(1, 6);
        let (w, h) = if stacked {
            (across - 2 * inset, span)
        } else {
            (span, across - 2 * inset)
        };
        let captions = w >= condensed_width(HomeItem::Settings.label()) + 4 && h >= 24;
        self.home_header(if captions { title } else { selected.label() }, selected);
        for (index, item) in HomeItem::ALL.into_iter().enumerate() {
            let along = margin + index * (span + gap);
            let (x, y) = if stacked {
                (inset, along)
            } else {
                (along, inset)
            };
            let tile = Area {
                x,
                y: self.grid.top + y,
                width: w,
                height: h,
            };
            self.home_tile(tile, item, item == selected, captions);
        }
    }

    fn home_tile(&mut self, tile: Area, item: HomeItem, focused: bool, captions: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = tile;
        let radius = (width.min(height) / 7).clamp(2, 9);
        self.ink = if focused { item.accent() } else { Role::Strip };
        for row in 0..height {
            let depth = row.min(height - 1 - row);
            let rise = radius.saturating_sub(depth);
            let inset = radius - (radius * radius - rise * rise).isqrt();
            self.fill(x + inset, y + row, width - inset * 2, 1);
        }

        let scale = (width / 50).min(height / 42).clamp(1, 3);
        let condensed = width < 54;
        let label_height = if !captions {
            0
        } else if condensed {
            5
        } else {
            7 * scale
        };
        let gap = if captions {
            (height / 10).clamp(2, 8)
        } else {
            0
        };
        let padding = (height / 11).clamp(1, 8);
        let size = (height - label_height - gap - 2 * padding).min(width - 4);
        let top = y + (height - size - label_height - gap) / 2;
        let icon = Area {
            x: x + (width - size) / 2,
            y: top,
            width: size,
            height: size,
        };
        self.home_icon(
            item,
            icon,
            if focused {
                Role::OnFocus
            } else {
                item.accent()
            },
        );
        if captions {
            self.ink = if focused { Role::OnFocus } else { Role::Label };
            let baseline = top + size + gap;
            if condensed {
                self.condensed_text(
                    x + (width - condensed_width(item.label())) / 2,
                    baseline,
                    item.label(),
                );
            } else {
                self.label_in(x, width, baseline, item.label(), scale);
            }
        }
    }

    fn home_header(&mut self, label: &str, selected: HomeItem) {
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 7) / 2;
        let show_mark = width >= 106 && height >= 11;
        let left = if show_mark { 29 } else { 2 };
        if show_mark {
            self.signal_mark((height - 10) / 2);
        }
        self.ink = Role::Label;
        self.text(left, y, label, label.len(), 1);
        if width >= left + label.len() * 6 + 23 {
            let mut pen = width - 21;
            for item in HomeItem::ALL {
                let focused = item == selected;
                let length = if focused { 9 } else { 3 };
                self.ink = if focused {
                    selected.accent()
                } else {
                    Role::Tick
                };
                self.fill(pen, y + 2, length, 3);
                pen += length + 2;
            }
        }
    }

    // Pixel-aligned version of the RF signal path from the brand mark.
    fn signal_mark(&mut self, y: usize) {
        self.ink = Role::Peak;
        self.fill(3, y + 4, 10, 1);
        self.fill(2, y + 3, 3, 3);
        self.fill(5, y, 8, 1);
        self.fill(5, y + 1, 1, 2);
        self.fill(13, y + 1, 1, 3);
        self.ink = Role::Brand;
        for i in 0..5 {
            self.fill(10 + i, y + 5 + i, 2, 1);
        }
        self.fill(15, y + 9, 3, 1);
        self.fill(18, y + 5, 1, 4);
        self.ink = Role::Value;
        self.fill(18, y + 1, 1, 4);
        self.fill(19, y, 6, 1);
        self.fill(18, y + 4, 8, 1);
        self.fill(23, y + 3, 2, 3);
    }
}
