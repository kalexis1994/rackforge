//! The dashboard uses the same physical stops as the detailed bank editor.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role};
use crate::small::PluginHome;

impl Canvas {
    pub(super) fn plugin_home(&mut self, title: &str, home: &PluginHome) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let selected = &home.tiles[home.selected];
        if let Some(panel) = &home.panel
            && home.tiles[0].drawbars.is_none()
        {
            self.instrument_panel(home, panel);
            return;
        }
        if home.shows_program() && (home.selected == 0 || (height >= 32 && width >= 98)) {
            self.program_home(title, home);
            return;
        }
        if height < 32 || width < 98 {
            self.header(&selected.label, "");
            self.ink = Role::Value;
            self.portrait_text(0, width, top + (height - 7) / 2, &selected.value, 1);
            return;
        }
        let (index, count) = home
            .panel
            .as_ref()
            .map_or((home.selected, home.tiles.len()), |p| (p.index, p.count));
        self.header(title, &format!("{}/{}", index + 1, count));
        let stops = home.tiles[0].drawbars.as_ref();
        let first_indicator = usize::from(stops.is_some());
        let rows = home.tiles.len() - first_indicator;
        let left = match stops {
            Some(bank) => {
                let margin = if rows == 0 { 0 } else { (width / 3).max(40) };
                let padding = if self.viewport.spacious() {
                    (height / 14).clamp(3, 9)
                } else {
                    0
                };
                let pitch = ((width - margin - 2 * padding) / bank.stops.len()).min(42);
                let span = pitch * bank.stops.len();
                let x = (width - margin - span) / 2;
                for (i, &(level, cap)) in bank.stops.iter().enumerate() {
                    let slot = Area {
                        x: x + i * pitch,
                        y: top + 1 + padding,
                        width: pitch,
                        height: height - 4 - 2 * padding,
                    };
                    self.drawbar(slot, level, cap, bank.direction, None);
                }
                self.ink = if home.selected == 0 {
                    Role::Focus
                } else {
                    Role::Track
                };
                self.fill(x, top + height - 2 - padding / 2, span, 2);
                width - margin + 1
            }
            None => self.list_illustration(&home.symbol),
        };
        for (row, tile) in home.tiles.iter().skip(first_indicator).enumerate() {
            let y = top + row * height / rows;
            let h = top + (row + 1) * height / rows - y - 1;
            let w = width - left;
            let focused = row + first_indicator == home.selected;
            if self.viewport.spacious() && h >= 22 {
                let inset = (h / 10).clamp(2, 6);
                let panel = Area {
                    x: left,
                    y: y + inset,
                    width: w - 2 * inset,
                    height: h - 2 * inset,
                };
                self.symbol_tile(panel, if focused { Role::Focus } else { Role::Strip });
                let caption = panel.height * 2 / 5;
                self.typeset(
                    Area {
                        y: panel.y + 1,
                        height: caption,
                        ..panel
                    },
                    &tile.label.to_uppercase(),
                    Face::Label,
                    if focused {
                        Role::OnFocus
                    } else {
                        Role::Secondary
                    },
                    Align::Center,
                );
                self.typeset(
                    Area {
                        x: left + 2,
                        y: panel.y + caption,
                        width: panel.width - 4,
                        height: panel.height - caption - 1,
                    },
                    &tile.value,
                    Face::Title,
                    if focused { Role::OnFocus } else { Role::Brand },
                    Align::Center,
                );
                continue;
            }
            self.ink = if focused { Role::Focus } else { Role::Strip };
            self.fill(left, y, w, h);
            if h < 16 {
                self.ink = if focused { Role::OnFocus } else { Role::Value };
                let caption = match tile.value.to_ascii_lowercase().as_str() {
                    "on" => format!("{} +", tile.label),
                    "off" => format!("{} -", tile.label),
                    _ => tile.value.clone(),
                };
                self.portrait_text(left, w, y + h.saturating_sub(7) / 2, &caption, 1);
                continue;
            }
            let scale = if h >= 36 && tile.value.chars().count() * 12 <= w {
                2
            } else {
                1
            };
            let gap = (h / 8).clamp(1, 5);
            let name_y = y + (h - 7 * (scale + 1) - gap) / 2;
            self.ink = if focused {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            self.portrait_text(left, w, name_y, &tile.label, 1);
            self.ink = if focused { Role::OnFocus } else { Role::Value };
            self.portrait_text(left, w, name_y + 7 + gap, &tile.value, scale);
        }
    }
}
