use super::{Body, Row, SmallScreen, Viewport};
use crate::{Menu, Page, ParameterKind, ParameterTaper, little_parameter_display};

impl Menu {
    pub(super) fn small_controls(&self, viewport: Viewport) -> Option<SmallScreen> {
        let pages = self.plugin_parameter_pages();
        let schema = self.plugin_parameter_schema.as_ref()?;
        if self.page == Page::PluginParameterPages {
            let title = self
                .open_play_effect()
                .filter(|_| self.parameter_target.is_some())
                .map_or(self.active_plugin_short_name.as_str(), |fx| {
                    fx.short_name.as_str()
                });
            return viewport.list(title, self.plugin_parameter_page_index, pages.len(), |i| {
                let page = pages[i];
                let count = schema
                    .parameters
                    .iter()
                    .filter(|p| p.page == page.id)
                    .count();
                Row::new(&page.name).value(count.to_string())
            });
        }
        let page = pages.get(self.plugin_parameter_page_index)?;
        let parameters = self.current_plugin_parameters();
        let current = parameters.get(self.plugin_parameter_index)?;
        if self.page == Page::PluginParameterValue {
            self.plugin_parameter_editor.as_ref()?;
            let value = self.plugin_parameter_value(current);
            return Some(SmallScreen {
                viewport,
                title: page.name.clone(),
                body: Body::Control {
                    name: current.name.clone(),
                    value: little_parameter_display(current, value, schema.display_decimals),
                    percent: travel(&current.kind, value),
                },
                keys: super::SoftKey::EDIT,
            });
        }
        let mut screen = viewport.list(
            &page.name,
            self.plugin_parameter_index,
            parameters.len(),
            |i| {
                let parameter = parameters[i];
                Row::new(&parameter.name).value(little_parameter_display(
                    parameter,
                    self.plugin_parameter_value(parameter),
                    schema.display_decimals,
                ))
            },
        )?;
        screen.keys[0] =
            if current.flags.read_only || matches!(current.kind, ParameterKind::Meter { .. }) {
                super::SoftKey::Unavailable
            } else if matches!(current.kind, ParameterKind::Trigger) {
                super::SoftKey::Trigger
            } else {
                super::SoftKey::Edit
            };
        Some(screen)
    }
}

fn travel(kind: &ParameterKind, value: f64) -> u8 {
    let fraction = match kind {
        ParameterKind::Float {
            minimum,
            maximum,
            taper: ParameterTaper::Logarithmic,
            ..
        } if *minimum > 0.0 => (value / minimum).ln() / (maximum / minimum).ln(),
        ParameterKind::Float {
            minimum, maximum, ..
        }
        | ParameterKind::Meter {
            minimum, maximum, ..
        } => (value - minimum) / (maximum - minimum),
        ParameterKind::Integer {
            minimum, maximum, ..
        } => (value - *minimum as f64) / (*maximum as f64 - *minimum as f64),
        ParameterKind::Enum { choices, .. } => {
            choices
                .iter()
                .position(|choice| f64::from(choice.value) == value)
                .unwrap_or(0) as f64
                / choices.len().saturating_sub(1).max(1) as f64
        }
        ParameterKind::Boolean { .. } => value,
        ParameterKind::Trigger => 0.0,
    };
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u8
}
