//! A plugin illustration, a readable value and the live host control share a row.
use super::typography::{Align, Face};
use super::{Area, Canvas, Role, footer::condensed_width};
use crate::small::{Control, Widget, plugin_interface::Portrait};

impl Canvas {
    pub(super) fn list_illustration(&mut self, symbol: &crate::small::PlaySymbol) -> usize {
        let pad = if self.viewport.spacious() { 7 } else { 2 };
        let size = (self.grid.width / 4).min(self.grid.body - 2 * pad).min(88);
        self.symbol(
            symbol.drawing(),
            Area {
                x: pad,
                y: self.grid.top + (self.grid.body - size) / 2,
                width: size,
                height: size,
            },
            Role::Value,
        );
        size + 3 * pad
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
        if self.viewport.spacious() {
            self.display_control(portrait, control, editing);
            return;
        }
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
        let center_width = width - 2 * side;
        if matches!(control.widget, Widget::Selector { .. })
            && control.value.chars().count() * 6 > center_width - 2
        {
            self.choice_caption(control, side, accent, editing);
            return;
        }
        self.widget(
            Area {
                x: width - side,
                y,
                width: side,
                height: side,
            },
            control.widget,
        );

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

    fn display_control(&mut self, portrait: &Portrait, control: &Control, editing: bool) {
        let width = self.grid.width;
        let height = self.grid.body;
        let pad = width / 24;
        let side = (width / 5).min(height - 12);
        let top = self.grid.top + (height - side) / 2;
        let accent = if editing { Role::Edit } else { portrait.accent };
        self.symbol(
            portrait.illustration.drawing(),
            Area {
                x: pad,
                y: top,
                width: side,
                height: side,
            },
            accent,
        );
        self.widget(
            Area {
                x: width - side - pad,
                y: top,
                width: side,
                height: side,
            },
            control.widget,
        );
        let x = side + pad + pad / 2;
        let middle = width - 2 * x;
        let caption = (height / 4).min(21);
        let value = (height / 3).min(36);
        let gap = (height / 14).clamp(3, 10);
        let y = self.grid.top + (height - caption - value - gap) / 2;
        self.typeset(
            Area {
                x,
                y,
                width: middle,
                height: caption,
            },
            &control.name.to_uppercase(),
            Face::Label,
            Role::Secondary,
            Align::Center,
        );
        let area = Area {
            x,
            y: y + caption + gap,
            width: middle,
            height: value,
        };
        if editing {
            self.symbol_tile(area, accent);
        }
        self.typeset(
            Area {
                x: x + 2,
                width: middle - 4,
                ..area
            },
            &control.value.replace(" %", "%"),
            Face::Title,
            if editing { Role::OnFocus } else { Role::Label },
            Align::Center,
        );
    }

    // Use the selector's space for long program names. Keep the illustration
    // fixed and split at a word boundary when both lines can share the width.
    fn choice_caption(&mut self, control: &Control, left: usize, accent: Role, editing: bool) {
        let width = self.grid.width - left;
        let value = control.value.as_str();
        let split = (value.chars().count() * 6 > width - 2)
            .then(|| {
                value
                    .match_indices(' ')
                    .min_by_key(|(i, _)| i.abs_diff(value.len() / 2))
                    .map(|(i, _)| value.split_at(i))
            })
            .flatten();
        let (first, second) = split.unwrap_or((value, ""));
        let height = if split.is_some() { 20 } else { 11 };
        let top = self.grid.top + (self.grid.body - height - 10) / 2;
        self.ink = Role::Label;
        self.portrait_text(left, width, top, &control.name, 1);
        self.ink = if editing { Role::Edit } else { Role::Strip };
        self.fill(left + 1, top + 10, width - 2, height);
        self.ink = if editing { Role::OnFocus } else { accent };
        self.portrait_text(left, width, top + 12, first, 1);
        if !second.is_empty() {
            self.portrait_text(left, width, top + 21, second.trim(), 1);
        }
    }

    pub(super) fn portrait_text(
        &mut self,
        x: usize,
        width: usize,
        y: usize,
        text: &str,
        scale: usize,
    ) {
        if text.chars().count() * 6 * scale <= width {
            self.label_in(x, width, y, text, scale);
        } else {
            let label = super::stage::compact(text, width - 4);
            self.condensed_text(x + (width - condensed_width(&label)) / 2, y + 1, &label);
        }
    }
}
