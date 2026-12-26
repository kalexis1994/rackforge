//! Graphical projection of the plugin's resolved program editor tree.
//! Navigation, preview, save and cancellation belong to the host menu.
use super::{
    Body, Control, Envelope, Position, Row, SmallScreen, SoftKey, Viewport, Waveform, Widget,
    synthesis::Reading,
};
use crate::{
    Menu, Page, ProgramEditorField as Field, ProgramEditorFieldKind as Kind,
    ProgramEditorValue as Value, editor_field_summary, editor_value_from_item,
};

impl Menu {
    pub(super) fn small_program(&self, viewport: Viewport) -> Option<SmallScreen> {
        let selected = self.current_editor_selection();
        match self.page {
            Page::ProgramEditorRoot => {
                let draft = self.program_draft.as_ref()?;
                viewport.list(
                    &draft.editor.title,
                    selected,
                    draft.editor.pages.len() + 2,
                    |i| {
                        if i == 0 {
                            return Row::new("NAME").value(&draft.name);
                        }
                        match draft.editor.pages.get(i - 1) {
                            Some(page) => Row::new(&page.label).value(&page.detail),
                            None => Row::new("SAVE"),
                        }
                    },
                )
            }
            Page::ProgramEditorSection => self.program_section(viewport, selected),
            Page::ProgramEditorField => {
                let editor = self.editor_field.as_ref()?;
                let mut field = self.active_editor_field()?.clone();
                field.value = editor_value_from_item(&field, editor.selected_item())?;
                let mut screen = self.program_control(viewport, &field, editor.is_editing())?;
                if editor.is_editing() {
                    let (decrease, increase) =
                        editor.selected_item().value().adjustment_availability();
                    screen.keys = SoftKey::edit_limits(decrease, increase);
                }
                Some(screen)
            }
            Page::ProgramEditorSound => {
                let choices = self.editor_sound_choices();
                let field = self.active_editor_field()?;
                let Value::SoundId(active) = &field.value else {
                    return None;
                };
                viewport.list(&field.label, self.plugin_timbre_index, choices.len(), |i| {
                    let sound = choices[i];
                    Row::new(&sound.name)
                        .value(&sound.detail)
                        .active(&sound.id == active)
                })
            }
            _ => None,
        }
    }

    fn program_section(&self, viewport: Viewport, selected: usize) -> Option<SmallScreen> {
        let page = self.current_editor_page()?;
        let current = page.fields.get(selected);
        if let Some(field) = current
            && (page.enabled || matches!(field.kind, Kind::Toggle))
            && let Some(screen) = self.program_control(viewport, field, false)
        {
            return Some(screen);
        }
        let mut screen = viewport.list(
            &page.label,
            selected,
            self.generic_editor_item_count(),
            |i| {
                if let Some(field) = page.fields.get(i) {
                    Row::new(&field.label).value(editor_field_summary(field))
                } else {
                    let child = &page.pages[i - page.fields.len()];
                    Row::new(&child.label).value(&child.detail)
                }
            },
        )?;
        if let Some(field) = current {
            screen.keys[0] = match field.kind {
                Kind::Toggle => SoftKey::Confirm,
                _ if !page.enabled => SoftKey::Unavailable,
                Kind::Sound { .. } => SoftKey::Confirm,
                _ => SoftKey::Edit,
            };
        }
        Some(screen)
    }

    fn program_control(
        &self,
        viewport: Viewport,
        field: &Field,
        editing: bool,
    ) -> Option<SmallScreen> {
        let page = self.current_editor_page()?;
        let in_field = self.page == Page::ProgramEditorField;
        let widget = program_widget(&page.fields, field, in_field);
        let Some(widget) = widget else {
            if !in_field || field.value != Value::Inherited {
                return None;
            }
            return Some(SmallScreen {
                section: Default::default(),
                stage: None,
                feedback: None,
                title: page.label.clone(),
                viewport,
                body: Body::Message {
                    first: field.label.clone(),
                    second: editor_field_summary(field),
                },
                keys: if editing {
                    SoftKey::EDIT
                } else {
                    [
                        SoftKey::Edit,
                        SoftKey::Unavailable,
                        SoftKey::Unavailable,
                        SoftKey::Back,
                    ]
                },
            });
        };
        let (selected, total) = if in_field {
            (0, 1)
        } else {
            (
                self.current_editor_selection(),
                self.generic_editor_item_count(),
            )
        };
        let mut screen = viewport.spotlight(
            &page.label,
            Control {
                name: field.label.clone(),
                value: editor_field_summary(field),
                widget,
                action: if matches!(field.kind, Kind::Toggle) {
                    SoftKey::Confirm
                } else {
                    SoftKey::Edit
                },
            },
            selected,
            total,
            editing,
        );
        if in_field && !editing {
            screen.keys[1] = SoftKey::Unavailable;
            screen.keys[2] = SoftKey::Unavailable;
        }
        Some(screen)
    }
}

fn program_widget(fields: &[Field], field: &Field, in_field: bool) -> Option<Widget> {
    if let Some(envelope) = program_envelope(fields, field) {
        return Some(Widget::Envelope(envelope));
    }
    match (&field.kind, &field.value) {
        (Kind::Toggle, Value::Boolean(on)) => Some(Widget::Toggle { on: *on }),
        (Kind::Choice { options }, Value::Choice(current)) => {
            let selected = options.iter().position(|choice| &choice.value == current)?;
            let names = options.iter().map(|option| option.value.as_str());
            if let Some(shape) = Waveform::choice(&field.id, names, selected) {
                Some(Widget::Waveform(shape))
            } else {
                in_field.then_some(Widget::Selector {
                    selected,
                    count: options.len(),
                })
            }
        }
        (
            Kind::Number {
                minimum, maximum, ..
            },
            Value::Integer(value),
        ) if in_field && maximum > minimum => {
            let span = *maximum as f64 - *minimum as f64;
            let position = Position::from_fraction((*value as f64 - *minimum as f64) / span);
            let origin = if *minimum < 0 && *maximum > 0 {
                -(*minimum as f64) / span
            } else {
                0.0
            };
            Some(Widget::Knob {
                position,
                origin: Position::from_fraction(origin),
            })
        }
        _ => None,
    }
}

fn program_envelope(fields: &[Field], field: &Field) -> Option<Envelope> {
    Envelope::resolve(
        &field.id,
        fields.iter(),
        |item| &item.id,
        |item| {
            let Kind::Number { decimals, unit, .. } = &item.kind else {
                return None;
            };
            let current = if item.id == field.id {
                &field.value
            } else {
                &item.value
            };
            let value = match current {
                Value::Inherited => None,
                Value::Integer(n) => Some(*n as f64 / 10f64.powi(i32::from(*decimals))),
                _ => return None,
            };
            Some(Reading {
                unit: unit.as_deref().unwrap_or(""),
                value,
            })
        },
    )
}
