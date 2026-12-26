//! A console strip keeps every setting visible while the encoder moves focus.
use super::{Align, Area, Canvas, Diagram, Face, Panel, PluginHome, Role};
use crate::small::Position;

impl Canvas {
    pub(super) fn console_panel(&mut self, home: &PluginHome, panel: &Panel) {
        let accent = match panel.diagram {
            Diagram::Rockers => Role::Peak,
            Diagram::Scanner => Role::Edit,
            Diagram::Rotor => Role::Meter,
            _ => Role::Brand,
        };
        let large = self.viewport.spacious();
        let width = self.grid.width;
        let gap = if large { (width / 48).clamp(3, 9) } else { 2 };
        let top = self.grid.top + gap;
        let height = self.grid.body - 2 * gap;
        let caption = if large {
            (height / 5).clamp(10, 20).min(height / 3)
        } else {
            9
        };
        let span = width - gap;
        let weights = home.tiles.len()
            + usize::from(matches!(panel.diagram, Diagram::Scanner | Diagram::Rotor));
        let mut start = 0;
        for (index, tile) in home.tiles.iter().enumerate() {
            let x = gap + start * span / weights;
            start += if index == 0 {
                1 + weights - home.tiles.len()
            } else {
                1
            };
            let cell = Area {
                x,
                y: top,
                width: start * span / weights - x,
                height,
            };
            let active = home.selected == index;
            let value = Area {
                height: caption,
                ..cell
            };
            let label = Area {
                y: top + height - caption,
                ..value
            };
            let graphic = Area {
                y: top + caption,
                height: height - 2 * caption,
                ..cell
            };
            self.ink = Role::Face;
            self.fill(x, top, cell.width, height);
            let position = panel.levels[index];
            match (panel.diagram, index) {
                (Diagram::Rotor, 0) => self.symbol(home.symbol.drawing(), graphic, accent),
                (Diagram::Scanner, 0) => self.scanner_selector(graphic, position, accent),
                (Diagram::Scanner | Diagram::Rockers, _) => {
                    self.rocker(graphic, position.at(1) == 1, accent)
                }
                _ => self.knob(graphic, position, Position::from_fraction(0.)),
            }
            self.console_caption(
                value,
                &tile.value,
                if active { accent } else { Role::Value },
                Face::Title,
            );
            self.ink = if active { accent } else { Role::Strip };
            self.fill(x, label.y, label.width, label.height);
            self.console_caption(
                label,
                &tile.label,
                if active { Role::OnFocus } else { Role::Label },
                Face::Label,
            );
        }
    }

    pub(super) fn console_caption(&mut self, area: Area, text: &str, ink: Role, face: Face) {
        if self.viewport.spacious() {
            self.typeset(area, text, face, ink, Align::Center);
            return;
        }
        self.ink = ink;
        let millimeters;
        let text = if let Some(meters) = text.strip_suffix(" m").and_then(|s| s.parse::<f64>().ok())
            && meters.abs() < 1.0
        {
            millimeters = format!("{:.0}mm", meters * 1000.);
            &millimeters
        } else {
            text
        };
        let compact = text.to_ascii_uppercase();
        let length = super::super::footer::condensed_width(&compact);
        if text.len() * 6 > area.width + 1
            && length <= area.width
            && compact
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'%' | b'/'))
        {
            self.condensed_text(
                area.x + (area.width - length) / 2,
                area.y + (area.height - 5) / 2,
                &compact,
            );
        } else {
            self.portrait_text(area.x, area.width, area.y + (area.height - 7) / 2, text, 1);
        }
    }

    fn rocker(&mut self, slot: Area, raised: bool, accent: Role) {
        let height = slot.height.saturating_sub(2);
        let width = (slot.width * 3 / 5).min(height * 5 / 4);
        if height < 6 || width < 6 {
            return;
        }
        let x = slot.x + (slot.width - width) / 2;
        let y = slot.y + 1;
        self.ink = Role::Rule;
        self.fill(x, y, width, height);
        self.ink = Role::Background;
        self.fill(x + 1, y + 1, width - 2, height - 2);
        let lip = (height / 6).max(1);
        let cap = height - 2 - lip;
        let surface = y + 1 + if raised { 0 } else { lip };
        self.ink = if raised { accent } else { Role::Label };
        self.fill(x + 1, surface, width - 2, cap);
        self.ink = Role::Background;
        self.fill(
            x + width / 4,
            surface + if raised { lip } else { cap - lip - 1 },
            width / 2,
            lip,
        );
    }

    fn scanner_selector(&mut self, area: Area, position: Position, accent: Role) {
        self.knob(area, position, Position::from_fraction(0.));
        let size = area.width.min(area.height);
        let side = (area.width - size) / 2;
        if side < 12 {
            return;
        }
        let height = area.height.max(21);
        let top = area.y.saturating_sub(height - area.height + 1);
        let current = position.at(6);
        for (i, name) in ["V1", "V2", "V3", "C1", "C2", "C3"].iter().enumerate() {
            let row = i % 3;
            let slot = Area {
                x: area.x + if i < 3 { 0 } else { area.width - side },
                y: top + row * height / 3,
                width: side,
                height: (row + 1) * height / 3 - row * height / 3,
            };
            let selected = current == i + 1;
            if selected {
                self.ink = accent;
                self.fill(slot.x + 1, slot.y, slot.width - 2, slot.height);
            }
            let ink = if selected {
                Role::OnFocus
            } else {
                Role::Secondary
            };
            if slot.height < 9 {
                self.ink = ink;
                self.condensed_text(slot.x + (side - 7) / 2, slot.y + 1, name);
            } else {
                self.console_caption(slot, name, ink, Face::Label);
            }
        }
    }
}
