//! A plugin illustration, a readable value and the live host control share a row.
use super::{Area, Canvas, Role, footer::condensed_width};
use crate::small::{Control, plugin_interface::Portrait};

impl Canvas {
    pub(super) fn list_illustration(&mut self, symbol: &crate::small::PlaySymbol) -> usize {
        let size = (self.grid.width / 4).min(self.grid.body - 4).min(88);
        self.symbol(
            symbol.drawing(),
            Area {
                x: 2,
                y: self.grid.top + (self.grid.body - size) / 2,
                width: size,
                height: size,
            },
            Role::Value,
        );
        size + 6
    }

    pub(super) fn plugin_portrait(
        &mut self,
        portrait: &Portrait,
        control: &Control,
        editing: bool,
    ) {
        let width = self.grid.width;
        let top = self.grid.top;
        let height = self.grid.body;
        let side = (width / 4).min(height - 4).min(88);
        let y = top + (height - side) / 2;
        let accent = portrait.accent;
        self.symbol(
            portrait.illustration.drawing(),
            Area {
                x: 2,
                y,
                width: side - 2,
                height: side,
            },
            accent,
        );
        self.widget(
            Area {
                x: width - side,
                y,
                width: side,
                height: side,
            },
            control.widget,
        );

        let center_width = width - 2 * side;
        let name_scale = if height >= 64 && center_width >= control.name.chars().count() * 12 + 4 {
            2
        } else {
            1
        };
        let value_scale = if height >= 38 && center_width >= control.value.chars().count() * 12 + 4
        {
            2
        } else {
            1
        };
        let gap = (height / 6).clamp(4, 11);
        let name_y = top + (height - (name_scale + value_scale) * 7 - gap) / 2;
        let value_y = name_y + 7 * name_scale + gap;
        self.ink = Role::Label;
        self.portrait_text(side, center_width, name_y, &control.name, name_scale);
        self.ink = if editing { Role::Edit } else { Role::Strip };
        self.fill(side + 1, value_y - 2, center_width - 2, 7 * value_scale + 4);
        self.ink = if editing { Role::OnFocus } else { accent };
        self.portrait_text(side, center_width, value_y, &control.value, value_scale);
    }

    fn portrait_text(&mut self, x: usize, width: usize, y: usize, text: &str, scale: usize) {
        if text.chars().count() * 6 * scale <= width - 2 {
            self.label_in(x, width, y, text, scale);
        } else {
            let label = super::stage::compact(text, width - 4);
            self.condensed_text(x + (width - condensed_width(&label)) / 2, y + 1, &label);
        }
    }
}
