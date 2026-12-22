use super::{Body, Control, ControlPanel, Position, Row, SmallScreen, SoftKey, Viewport, Widget};
use crate::{Menu, Page, ParameterKind, ParameterTaper, little_parameter_display};
use rackforge_plugin_api::{ParameterDescriptor, SuggestedControl};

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

        let editing = self.page == Page::PluginParameterValue;
        let mut keys = if editing {
            let value = self
                .plugin_parameter_editor
                .as_ref()?
                .selected_item()
                .value();
            let (decrease, increase) = value.adjustment_availability();
            SoftKey::edit_limits(decrease, increase)
        } else {
            SoftKey::browse(parameters.len())
        };
        let index = self.plugin_parameter_index;
        let selected = *parameters.get(index)?;
        let control = |i: usize| {
            let parameter = parameters[i];
            let value = self.plugin_parameter_value(parameter);
            let widget = parameter_widget(parameter, value);
            let action = match widget {
                _ if parameter.flags.read_only => SoftKey::Unavailable,
                Widget::Trigger => SoftKey::Trigger,
                Widget::Meter { .. } if matches!(parameter.kind, ParameterKind::Meter { .. }) => {
                    SoftKey::Unavailable
                }
                _ => SoftKey::Edit,
            };
            Control {
                name: parameter.name.clone(),
                value: if widget == Widget::Trigger {
                    "FIRE".to_owned()
                } else {
                    little_parameter_display(parameter, value, schema.display_decimals)
                },
                widget,
                action,
            }
        };
        if let Some(envelope) = super::Envelope::resolve(
            &selected.id,
            parameters.iter().copied(),
            |parameter| &parameter.id,
            |parameter| {
                let unit = match &parameter.kind {
                    ParameterKind::Float { unit, .. } | ParameterKind::Integer { unit, .. } => {
                        unit.as_deref().unwrap_or("")
                    }
                    _ => return None,
                };
                Some(super::synthesis::Reading {
                    unit,
                    value: Some(self.plugin_parameter_value(parameter)),
                })
            },
        ) {
            let focused = Control {
                widget: Widget::Envelope(envelope),
                ..control(index)
            };
            let mut screen =
                viewport.spotlight(&page.name, focused, index, parameters.len(), editing);
            if editing {
                screen.keys = keys;
            }
            return Some(screen);
        }
        let panel = ControlPanel::new(viewport, parameters.len(), index, editing, control)?;
        if !editing {
            keys[0] = panel.focused().action;
        }
        Some(SmallScreen {
            section: Default::default(),
            stage: None,
            feedback: None,
            title: page.name.clone(),
            viewport,
            body: Body::Controls(panel),
            keys,
        })
    }
}

fn parameter_widget(parameter: &ParameterDescriptor, value: f64) -> Widget {
    let (min, max, logarithmic) = match &parameter.kind {
        ParameterKind::Boolean { .. } => return Widget::Toggle { on: value >= 0.5 },
        ParameterKind::Trigger => return Widget::Trigger,
        ParameterKind::Enum { choices, .. } => {
            let selected = choices
                .iter()
                .position(|choice| f64::from(choice.value) == value);
            if let Some(wave) = selected.and_then(|index| {
                super::Waveform::choice(
                    &parameter.id,
                    choices.iter().map(|c| c.name.as_str()),
                    index,
                )
            }) {
                return Widget::Waveform(wave);
            }
            return Widget::Selector {
                selected: selected.unwrap_or(0),
                count: choices.len(),
            };
        }
        ParameterKind::Meter {
            minimum, maximum, ..
        } => {
            return Widget::Meter {
                level: Position::from_fraction((value - minimum) / (maximum - minimum)),
            };
        }
        ParameterKind::Float {
            minimum,
            maximum,
            taper,
            ..
        } => (*minimum, *maximum, *taper == ParameterTaper::Logarithmic),
        ParameterKind::Integer {
            minimum, maximum, ..
        } => (*minimum as f64, *maximum as f64, false),
    };
    let position = Position::from_fraction(if logarithmic && min > 0.0 {
        (value.clamp(min, max) / min).ln() / (max / min).ln()
    } else {
        (value - min) / (max - min)
    });
    let origin = Position::from_fraction(if min < 0.0 && max > 0.0 {
        -min / (max - min)
    } else {
        0.0
    });
    match parameter.suggested_control {
        SuggestedControl::Knob => Widget::Knob { position, origin },
        SuggestedControl::Meter => Widget::Meter { level: position },
        _ if parameter.flags.read_only => Widget::Meter { level: position },
        _ if logarithmic => Widget::Knob { position, origin },
        _ => Widget::Fader { position, origin },
    }
}
