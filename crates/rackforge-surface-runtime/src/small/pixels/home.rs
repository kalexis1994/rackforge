//! The three destinations share the same focus treatment in color and mono.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role, footer::condensed_width};
use crate::small::{HomeItem, symbols};
use rackforge_ui::symbols::VectorSymbol;

impl HomeItem {
    fn symbol(self) -> &'static VectorSymbol {
        match self {
            Self::Live => &symbols::LIVE,
            Self::Play => &symbols::PLAY,
            Self::Settings => &symbols::SETTINGS,
        }
    }

    fn accent(self) -> Role {
        match self {
            Self::Live => Role::Brand,
            Self::Play => Role::Value,
            Self::Settings => Role::Edit,
        }
    }
}

struct Destination {
    label: &'static str,
    symbol: &'static VectorSymbol,
    accent: Role,
}

impl Canvas {
    pub(super) fn home(&mut self, title: &str, selected: HomeItem) {
        let tiles = HomeItem::ALL.map(|item| Destination {
            label: item.label(),
            symbol: item.symbol(),
            accent: item.accent(),
        });
        self.destination_tiles(title, selected as usize, tiles, Some(selected));
    }

    pub(super) fn live_home(&mut self, title: &str, selected: usize) {
        let tiles = [
            Destination {
                label: crate::LIVE_ITEMS[0],
                symbol: &symbols::RACK,
                accent: Role::Brand,
            },
            Destination {
                label: crate::LIVE_ITEMS[1],
                symbol: &symbols::SONG,
                accent: Role::Value,
            },
            Destination {
                label: crate::LIVE_ITEMS[2],
                symbol: &symbols::SETLIST,
                accent: Role::Edit,
            },
        ];
        self.destination_tiles(title, selected, tiles, None);
    }

    fn destination_tiles(
        &mut self,
        title: &str,
        selected: usize,
        tiles: [Destination; 3],
        home: Option<HomeItem>,
    ) {
        let stacked = self.viewport.stacked_home();
        let count = tiles.len();
        let width = self.grid.width;
        let height = self.grid.body;
        let (length, across) = if stacked {
            (height, width)
        } else {
            (width, height)
        };
        let gap = if self.viewport.spacious() {
            (length / 30).clamp(4, 10)
        } else {
            (length / 60).clamp(1, 6)
        };
        let span = (length - gap) / count - gap;
        let margin = (length - count * span - (count - 1) * gap) / 2;
        let inset = (across / 18).clamp(1, 6);
        let (w, h) = if stacked {
            (across - 2 * inset, span)
        } else {
            (span, across - 2 * inset)
        };
        let captions = w >= condensed_width(HomeItem::Settings.label()) + 4 && h >= 24;
        let label = if captions {
            title
        } else {
            tiles[selected].label
        };
        if let Some(home) = home {
            self.home_header(label, home);
        } else {
            self.header(label, "");
        }
        for (index, item) in tiles.into_iter().enumerate() {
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
            self.home_tile(tile, item, index == selected, captions);
        }
    }

    pub(super) fn symbol_tile(&mut self, tile: Area, background: Role) {
        let Area {
            x,
            y,
            width,
            height,
        } = tile;
        let radius = (width.min(height) / 7).clamp(2, 9);
        if self.viewport.spacious() {
            self.rounded_panel(tile, radius, background);
            return;
        }
        self.ink = background;
        for row in 0..height {
            let depth = row.min(height - 1 - row);
            let rise = radius.saturating_sub(depth);
            let inset = radius - (radius * radius - rise * rise).isqrt();
            self.fill(x + inset, y + row, width - inset * 2, 1);
        }
    }

    fn home_tile(&mut self, tile: Area, item: Destination, focused: bool, captions: bool) {
        self.symbol_tile(tile, if focused { item.accent } else { Role::Strip });
        let Area {
            x,
            y,
            width,
            height,
        } = tile;
        let scale = (width / 50).min(height / 42).clamp(1, 3);
        let condensed = width < 54;
        let label_height = if !captions {
            0
        } else if self.viewport.spacious() {
            (height / 5).clamp(10, 20)
        } else if condensed {
            5
        } else {
            7 * scale
        };
        let gap = if captions && self.viewport.spacious() {
            (height / 13).clamp(2, 8)
        } else if captions {
            (height / 10).clamp(2, 8)
        } else {
            0
        };
        let padding = (height / if self.viewport.spacious() { 13 } else { 11 }).clamp(1, 8);
        let size = (height - label_height - gap - 2 * padding).min(width - 4);
        let top = y + (height - size - label_height - gap) / 2;
        let icon = Area {
            x: x + (width - size) / 2,
            y: top,
            width: size,
            height: size,
        };
        self.symbol(
            item.symbol,
            icon,
            if focused { Role::OnFocus } else { item.accent },
        );
        if captions {
            self.ink = if focused { Role::OnFocus } else { Role::Label };
            let baseline = top + size + gap;
            if self.viewport.spacious() {
                self.typeset(
                    Area {
                        x: x + 3,
                        y: baseline,
                        width: width - 6,
                        height: label_height,
                    },
                    item.label,
                    Face::Label,
                    self.ink,
                    Align::Center,
                );
            } else if condensed {
                self.condensed_text(
                    x + (width - condensed_width(item.label)) / 2,
                    baseline,
                    item.label,
                );
            } else {
                self.label_in(x, width, baseline, item.label, scale);
            }
        }
    }

    fn home_header(&mut self, label: &str, selected: HomeItem) {
        if self.context_width < self.grid.width || self.viewport.spacious() {
            self.section_context(label, "");
            return;
        }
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

    fn signal_mark(&mut self, y: usize) {
        let area = Area {
            x: 2,
            y,
            width: 23,
            height: 10,
        };
        self.symbol(&symbols::LEG, area, Role::Brand);
        self.symbol(&symbols::BOWL, area, Role::Peak);
        self.symbol(&symbols::ARM, area, Role::Value);
    }
}
