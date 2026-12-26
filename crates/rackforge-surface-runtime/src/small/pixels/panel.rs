//! The bank and the enlarged editor share one widget painter. All placement
//! is in logical pixels, so a scale change also scales strokes and type.
use super::{Area, Canvas, Role};
use crate::small::{Control, ControlPanel, Widget};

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
        if let Some(bank) = &panel.drawbars
            && width >= 96
            && body >= 30
        {
            self.header(title, if panel.editing { "EDIT" } else { "" });
            self.drawbar_bank(bank, control, panel.editing);
            return;
        }
        if panel.visible.len() == 1
            && matches!(control.widget, Widget::KeyRange { .. } | Widget::Pan { .. })
        {
            self.horizontal_editor(title, control, &counter, panel.editing);
            return;
        }
        if body < 22 {
            self.header(&control.name, &counter);
            self.ink = Role::Value;
            self.centered(top + (body - 7) / 2, &control.value, 1);
            return;
        }
        self.header(title, &counter);
        if let Some(portrait) = &panel.portrait
            && width >= 98
            && body >= 32
        {
            self.plugin_portrait(portrait, control, panel.editing);
            return;
        }
        if panel.visible.len() == 1 {
            if let Widget::Envelope(envelope) = control.widget
                && body >= 28
            {
                self.envelope_editor(control, envelope);
                return;
            }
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

    fn envelope_editor(&mut self, control: &Control, envelope: crate::small::Envelope) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let scale = if height >= 62 && width >= 176 { 2 } else { 1 };
        let columns = (width - 4) / (6 * scale);
        let value_width = control.value.chars().count().min(columns.saturating_sub(3));
        self.ink = Role::Label;
        self.text(2, top + 1, &control.name, columns - value_width - 1, scale);
        self.ink = Role::Value;
        self.text(
            width - 2 - 6 * scale * value_width,
            top + 1,
            &control.value,
            value_width,
            scale,
        );
        let heading = 7 * scale + 4;
        let show_stages = height >= 48;
        let legend = if show_stages { 12 } else { 0 };
        self.widget(
            Area {
                x: 1,
                y: top + heading,
                width: width - 2,
                height: height - heading - legend - 1,
            },
            control.widget,
        );
        if show_stages {
            for (i, letter) in ["A", "D", "S", "R"].into_iter().enumerate() {
                let x = i * width / 4;
                let w = (i + 1) * width / 4 - x;
                let y = top + height - legend;
                let active = i == envelope.focus as usize;
                self.ink = if active { Role::Value } else { Role::Strip };
                self.fill(x + 1, y, w - 2, 10);
                self.ink = if active {
                    Role::OnFocus
                } else {
                    Role::Secondary
                };
                self.label_in(x, w, y + 1, letter, 1);
            }
        }
    }

    fn horizontal_editor(&mut self, title: &str, control: &Control, counter: &str, editing: bool) {
        let width = self.grid.width;
        let height = self.grid.body;
        let top = self.grid.top;
        let heading = if editing {
            control.name.as_str()
        } else {
            title
        };
        let value_width = control.value.chars().count() * 6;
        if height < 29 {
            self.header(heading, "");
            self.ink = Role::Value;
            self.centered(top + (height - 7) / 2, &control.value, 1);
            return;
        }
        let note = match control.widget {
            Widget::KeyRange { cursor, .. } if editing && width >= 120 => format!("MIDI {cursor}"),
            _ => counter.to_owned(),
        };
        self.header(heading, &note);
        let scale = ((height - 20) / 7)
            .min(width / value_width.max(1))
            .clamp(1, 3);
        self.ink = Role::Value;
        self.centered(top + 1, &control.value, scale);
        let label_height = scale * 7 + 3;
        self.widget(
            Area {
                x: 2,
                y: top + label_height,
                width: width - 4,
                height: height - label_height - 1,
            },
            control.widget,
        );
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
        let readout = match control.widget {
            Widget::Velocity { curve, handle } => {
                let (input, output) = handle.coordinates(curve);
                Some(format!("{input} > {output}"))
            }
            _ => None,
        };
        let (preferred, limit) =
            if readout.is_some() || matches!(control.widget, Widget::Waveform(_)) {
                (width / 2, height * 2)
            } else {
                (width * 2 / 5, height + 12)
            };
        let left = preferred.min(width - 6 - value_width).min(limit);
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
        let readout = readout.filter(|text| height >= 36 && text.len() * 6 <= right);
        let extra = if readout.is_some() { 10 } else { 0 };
        let gap = if height > 42 { 6 } else { 3 };
        let scale = (right / value_width.max(6))
            .min((height - 7 - gap - extra) / 7)
            .clamp(1, 4);
        let label_y = top + (height - 7 - 7 * scale - gap - extra) / 2;
        self.ink = Role::Label;
        self.label_in(left, right, label_y, &control.name, 1);
        self.ink = Role::Value;
        self.label_in(left, right, label_y + 7 + gap, &control.value, scale);
        if let Some(text) = readout {
            self.ink = Role::Brand;
            self.label_in(left, right, label_y + 7 + gap + 7 * scale + 3, &text, 1);
        }
    }

    pub(super) fn label_in(
        &mut self,
        left: usize,
        width: usize,
        y: usize,
        text: &str,
        scale: usize,
    ) {
        let columns = width / (6 * scale);
        let used = text.chars().take(columns).count() * 6 * scale;
        self.text(left + (width - used) / 2, y, text, columns, scale);
    }
}
