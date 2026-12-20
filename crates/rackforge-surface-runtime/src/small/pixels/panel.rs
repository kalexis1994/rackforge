//! The bank and the enlarged editor share one widget painter. All placement
//! is in logical pixels, so a scale change also scales strokes and type.
use super::{Area, Canvas, Role};
use crate::small::{Control, ControlPanel};

impl Canvas {
    pub(super) fn panel(&mut self, title: &str, panel: &ControlPanel) {
        let counter = if panel.editing {
            String::from("EDIT")
        } else {
            format!("{}/{}", panel.selected + 1, panel.total)
        };
        let control = panel.focused();
        let body = self.grid.body;
        let width = self.grid.width;
        let top = self.grid.top;
        if body < 22 {
            self.header(&control.name, &counter);
            self.ink = Role::Value;
            self.centered(top + (body - 7) / 2, &control.value, 1);
            return;
        }
        self.header(title, &counter);
        if panel.visible.len() == 1 {
            self.detail(control);
            return;
        }
        let columns = panel.columns;
        let rows = panel.visible.len().div_ceil(columns);
        for (index, control) in panel.visible.iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            let x = col * width / columns;
            let y = row * body / rows;
            let area = Area {
                x,
                y: y + top,
                width: (col + 1) * width / columns - x,
                height: (row + 1) * body / rows - y,
            };
            self.tile(control, area, index == panel.focus);
        }
    }

    fn tile(&mut self, control: &Control, area: Area, focused: bool) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let band = if height >= 48 { 11 } else { 9 };
        self.ink = if focused { Role::Focus } else { Role::Strip };
        self.fill(x + 1, y + 1, width - 2, band);
        self.ink = if focused {
            Role::OnFocus
        } else {
            Role::Secondary
        };
        self.label_in(x + 2, width - 4, y + 1 + (band - 7) / 2, &control.name, 1);
        let value_y = y + height - 9;
        self.ink = if control.action.enabled() {
            Role::Value
        } else {
            Role::Meter
        };
        self.label_in(x + 2, width - 4, value_y, &control.value, 1);
        if x > 0 {
            self.ink = Role::Track;
            self.fill(x, y + band + 2, 1, height - band - 4);
        }
        let instrument = Area {
            x: x + 4,
            y: y + band + 2,
            width: width - 8,
            height: height - band - 12,
        };
        self.widget(instrument, control.widget);
    }

    fn detail(&mut self, control: &Control) {
        let top = self.grid.top;
        let height = self.grid.body;
        let width = self.grid.width;
        // Prioritize the formatted value on narrow displays.
        let value_width = control.value.chars().count() * 6;
        if width < 88 || value_width > width.saturating_sub(38) {
            self.ink = Role::Label;
            self.centered(top + 1, &control.name, 1);
            self.ink = Role::Value;
            self.centered(top + height - 9, &control.value, 1);
            if height >= 36 {
                self.widget(
                    Area {
                        x: 4,
                        y: top + 10,
                        width: width - 8,
                        height: height - 20,
                    },
                    control.widget,
                );
            }
            return;
        }
        let left = (width * 2 / 5)
            .min(width - 6 - value_width)
            .min(height + 12);
        self.widget(
            Area {
                x: 2,
                y: top + 2,
                width: left - 4,
                height: height - 4,
            },
            control.widget,
        );
        let right = width - left - 2;
        let scale = (right / value_width.max(6))
            .min((height - 11) / 7)
            .clamp(1, 4);
        let gap = if height > 42 { 6 } else { 3 };
        let label_y = top + (height - 7 - 7 * scale - gap) / 2;
        self.ink = Role::Label;
        self.label_in(left, right, label_y, &control.name, 1);
        self.ink = Role::Value;
        self.label_in(left, right, label_y + 7 + gap, &control.value, scale);
    }

    fn label_in(&mut self, left: usize, width: usize, y: usize, text: &str, scale: usize) {
        let columns = width / (6 * scale);
        let used = text.chars().take(columns).count() * 6 * scale;
        self.text(left + (width - used) / 2, y, text, columns, scale);
    }
}
