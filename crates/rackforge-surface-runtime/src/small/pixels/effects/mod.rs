use super::{Area, Canvas, Role};
use crate::small::{EffectPage, EffectsFrame};
mod analyzer;
mod dynamics;
mod response;

impl Canvas {
    pub(super) fn effects(&mut self, frame: &EffectsFrame) {
        let fields = frame.fields();
        self.effect_header(frame, &fields);
        let mut area = Area {
            x: 2,
            y: self.grid.top + 1,
            width: self.grid.width - 4,
            height: self.grid.body - 2,
        };
        if area.width >= 176 && area.height >= fields.len() * 10 + 6 {
            let width = (area.width / 3).clamp(80, 102);
            area.width -= width + 4;
            self.effect_fields(
                Area {
                    x: area.x + area.width + 4,
                    width,
                    ..area
                },
                frame,
                &fields,
            );
        }
        match frame.page {
            EffectPage::Equalizer | EffectPage::Filter => self.response_plot(area, frame),
            EffectPage::Compressor => self.dynamics_plot(area, frame),
            EffectPage::Spectrum => self.spectrum_plot(area, frame),
        }
    }

    fn effect_header(&mut self, frame: &EffectsFrame, fields: &[(&str, String)]) {
        if self.context_width < self.grid.width {
            let (name, value) = &fields[frame.selected];
            self.section_context(name, value);
            return;
        }
        let width = self.grid.width;
        let height = self.grid.top;
        let y = (height - 7) / 2;
        let (name, value) = &fields[frame.selected];
        let title = if width >= 192 {
            match frame.page {
                EffectPage::Equalizer => format!("PARAMETRIC EQ  B{}", frame.band + 1),
                EffectPage::Filter => format!("FILTER  {}", frame.filter_name()),
                EffectPage::Compressor => "COMPRESSOR".to_string(),
                EffectPage::Spectrum => format!("SPECTRUM  {}", frame.short_title()),
            }
        } else {
            frame.short_title()
        };
        let (label, value) = if frame.page == EffectPage::Spectrum {
            (
                if width >= 126 {
                    format!("{title}  {}", value)
                } else {
                    value.clone()
                },
                fields[1].1.clone(),
            )
        } else {
            (format!("{title}  {name}"), value.clone())
        };
        self.ink = Role::Strip;
        self.fill(0, 0, width, height);
        let accent = if frame.editing {
            Role::Edit
        } else if frame.enabled() {
            Role::Brand
        } else {
            Role::Secondary
        };
        let right = width - value.len() * 6 - 2;
        self.ink = if frame.editing {
            Role::Edit
        } else {
            Role::Value
        };
        self.text(right, y, &value, value.len(), 1);
        if label.len() * 6 + 7 <= right {
            self.ink = accent;
            self.fill(0, 1, 2, height - 2);
            self.text(5, y, &label, label.len(), 1);
        } else {
            let compact = if frame.page == EffectPage::Filter {
                let mode = frame.short_title();
                format!(
                    "{} {}",
                    if mode == "NOTCH" { "NT" } else { &mode },
                    &name[..1]
                )
            } else if frame.page == EffectPage::Spectrum {
                fields[0].1.trim_end_matches("HZ").to_owned()
            } else if frame.page == EffectPage::Equalizer {
                format!("{}{}", frame.band + 1, &name[..1])
            } else {
                name.to_string()
            };
            self.ink = accent;
            self.mini_label(1, y + 1, &compact, (right - 1) / 4);
        }
        self.ink = Role::Rule;
        self.fill(0, height - 1, width, 1);
    }

    fn mini_label(&mut self, x: usize, y: usize, label: &str, columns: usize) {
        let mut pen = x;
        for ch in label.bytes().take(columns) {
            if ch == b' ' {
                pen += 3;
                continue;
            }
            let width = if matches!(ch, b'M' | b'N') { 4 } else { 3 };
            for (row, bits) in super::footer::condensed(ch).iter().enumerate() {
                for column in 0..width {
                    if bits & (1 << (width - 1 - column)) != 0 {
                        self.fill(pen + column, y + row, 1, 1);
                    }
                }
            }
            pen += width + 1;
        }
    }

    fn effect_fields(&mut self, area: Area, frame: &EffectsFrame, fields: &[(&str, String)]) {
        let row_height = ((area.height - 2) / fields.len()).min(17);
        self.ink = Role::Strip;
        self.fill(area.x, area.y, area.width, area.height);
        let top = area.y + (area.height - fields.len() * row_height) / 2;
        for (i, (name, value)) in fields.iter().enumerate() {
            let y = top + i * row_height;
            let focus = i == frame.selected;
            let accent = if frame.editing {
                Role::Edit
            } else {
                Role::Brand
            };
            if focus {
                self.ink = Role::Track;
                self.fill(area.x, y, area.width, row_height);
                self.ink = accent;
                self.fill(area.x, y, 2, row_height);
            }
            let baseline = y + (row_height - 7) / 2;
            self.ink = if focus { accent } else { Role::Secondary };
            self.text(area.x + 5, baseline, name, name.len(), 1);
            self.ink = if focus { Role::Value } else { Role::Label };
            self.text(
                area.x + area.width - 3 - value.len() * 6,
                baseline,
                value,
                value.len(),
                1,
            );
        }
    }

    fn guide(&mut self, area: Area, x: usize) {
        self.ink = Role::Tick;
        for y in (area.y + 1..area.y + area.height).step_by(4) {
            self.fill(x, y, 1, 1);
        }
    }

    fn node(&mut self, x: usize, y: usize, accent: Role, radius: usize) {
        self.ink = Role::Background;
        self.fill(x - radius, y - radius, 2 * radius + 1, 2 * radius + 1);
        self.ink = accent;
        for i in 0..radius {
            let half = radius - i;
            self.fill(x - half, y - i, 2 * half + 1, 1);
            self.fill(x - half, y + i, 2 * half + 1, 1);
        }
        self.fill(x, y - radius, 1, radius * 2 + 1);
        if radius > 1 {
            self.ink = Role::OnFocus;
            self.fill(x - 1, y, 3, 1);
            self.fill(x, y - 1, 1, 3);
        }
    }
}

fn vertical(area: Area, db: f64, min: f64, max: f64) -> usize {
    area.y
        + ((area.height - 1) as f64 * ((max - db) / (max - min)).clamp(0.0, 1.0)).round() as usize
}
