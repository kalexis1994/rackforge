//! The dashboard uses the same physical stops as the detailed bank editor.
use super::{Area, Canvas, Role};
use crate::small::PluginHome;

impl Canvas {
    pub(super) fn plugin_home(&mut self, title: &str, home: &PluginHome) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let selected = &home.tiles[home.selected];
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
        self.header(
            title,
            &format!("{}/{}", home.selected + 1, home.tiles.len()),
        );
        let stops = home.tiles[0].drawbars.as_ref();
        let first_indicator = usize::from(stops.is_some());
        let rows = home.tiles.len() - first_indicator;
        let left = match stops {
            Some(bank) => {
                let margin = if rows == 0 { 0 } else { (width / 3).max(40) };
                let pitch = ((width - margin) / bank.stops.len()).min(42);
                let span = pitch * bank.stops.len();
                let x = (width - margin - span) / 2;
                for (i, &(level, cap)) in bank.stops.iter().enumerate() {
                    let slot = Area {
                        x: x + i * pitch,
                        y: top + 1,
                        width: pitch,
                        height: height - 4,
                    };
                    self.drawbar(slot, level, cap, bank.direction, None);
                }
                self.ink = if home.selected == 0 {
                    Role::Focus
                } else {
                    Role::Track
                };
                self.fill(x, top + height - 2, span, 2);
                width - margin + 1
            }
            None => self.list_illustration(&home.symbol),
        };
        for (row, tile) in home.tiles.iter().skip(first_indicator).enumerate() {
            let y = top + row * height / rows;
            let h = top + (row + 1) * height / rows - y - 1;
            let w = width - left;
            let focused = row + first_indicator == home.selected;
            self.ink = if focused { Role::Focus } else { Role::Strip };
            self.fill(left, y, w, h);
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
