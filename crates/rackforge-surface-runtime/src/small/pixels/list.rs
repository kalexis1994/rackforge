use super::typography::{Align, Face};
use super::{Area, Canvas, Role};
use crate::small::Row;

impl Canvas {
    pub(super) fn list_row(&mut self, row: &Row, left: usize, y: usize, focused: bool) {
        let margin = (self.grid.width / 32).clamp(4, 12);
        let x = left + margin;
        let width = self.grid.width - x - margin;
        let height = self.grid.row_height - 1;
        let label = match (focused, row.active) {
            (true, _) => Role::OnFocus,
            (false, true) => Role::Active,
            _ => Role::Label,
        };
        if focused {
            self.symbol_tile(
                Area {
                    x,
                    y,
                    width,
                    height,
                },
                Role::Focus,
            );
        }
        if row.active {
            self.ink = label;
            self.fill(x + 3, y + height / 4, 2, height / 2);
        }
        let inset = 8;
        let content = Area {
            x: x + inset,
            y,
            width: width - 2 * inset,
            height,
        };
        let mut name = content;
        if !row.value.is_empty() {
            let scale = self.grid.scale;
            let value_width = Face::Label
                .width(&row.value, height * scale)
                .div_ceil(scale)
                .min(content.width / 2);
            name.width -= value_width + inset;
            self.typeset(
                Area {
                    x: content.x + content.width - value_width,
                    width: value_width,
                    ..content
                },
                &row.value,
                Face::Label,
                if focused { Role::OnFocus } else { Role::Value },
                Align::Right,
            );
        }
        self.typeset(name, &row.label, Face::Label, label, Align::Left);
    }
}
