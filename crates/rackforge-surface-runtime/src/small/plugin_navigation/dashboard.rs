use super::{Destination, Menu, PluginInterface};
use crate::small::plugin_interface::{Component, Drawbars, IllustrationRow};
use crate::small::{PlaySymbol, Position, Widget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHome {
    pub(crate) panel: Option<crate::small::instrument_panel::Panel>,
    pub(crate) memory: Option<crate::small::program_card::ProgramMemory>,
    pub(crate) selected: usize,
    pub(crate) symbol: PlaySymbol,
    pub(crate) illustration_rows: Vec<Option<PlaySymbol>>,
    pub(crate) knobs: Vec<DashboardKnob>,
    pub(crate) tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DashboardKnob {
    pub position: Position,
    pub origin: Position,
}

impl DashboardKnob {
    fn from_widget(widget: Widget) -> Option<Self> {
        match widget {
            Widget::Knob { position, origin } | Widget::Fader { position, origin } => {
                Some(Self { position, origin })
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(super) slot: usize,
    pub label: String,
    pub value: String,
    pub drawbars: Option<Drawbars>,
    pub switches: Option<Vec<bool>>,
    destination: Destination,
}

impl PluginHome {
    pub(crate) fn shows_program(&self) -> bool {
        matches!(self.tiles[0].destination, Destination::Library(_))
    }

    pub(super) fn len(&self) -> usize {
        self.tiles.len()
    }

    pub(super) fn destination(&self) -> Destination {
        self.tiles[self.selected].destination
    }

    pub(crate) fn description(&self) -> String {
        self.tiles
            .iter()
            .enumerate()
            .map(|(index, tile)| {
                let marker = if index == self.selected { "> " } else { "" };
                format!("{marker}{} {}", tile.label, tile.value)
            })
            .collect::<Vec<_>>()
            .join("  ")
    }
}

impl Menu {
    fn instrument_dashboard(&self, ui: &PluginInterface) -> Option<PluginHome> {
        use crate::small::instrument_panel::{Diagram, Panel, position};
        let visible = ui.sections.iter().filter(|section| {
            section
                .when
                .as_ref()
                .is_none_or(|c| self.matches_choice(c) == Some(true))
        });
        let count = visible.clone().count();
        let index = self.small_plugin.section_index.min(count.checked_sub(1)?);
        let section = visible.into_iter().nth(index)?;
        let schema = self.plugin_parameter_schema.as_ref()?;
        let mut tiles = Vec::new();
        let mut levels = Vec::new();
        let mut steps = Vec::new();
        for (slot, control) in section.controls.iter().enumerate() {
            let Some(descriptor) = schema
                .parameters
                .iter()
                .find(|p| p.id == control.parameter && !p.flags.read_only)
            else {
                if control.optional {
                    continue;
                }
                return None;
            };
            let current = self.plugin_parameter_value(descriptor);
            if section.diagram == Diagram::Scanner && slot == 0 {
                let crate::ParameterKind::Enum { choices, .. } = &descriptor.kind else {
                    return None;
                };
                if !choices
                    .iter()
                    .map(|choice| choice.name.as_str())
                    .eq(["Off", "V1", "V2", "V3", "C1", "C2", "C3"])
                {
                    return None;
                }
            }
            levels.push(position(descriptor, current)?);
            steps.push(match &descriptor.kind {
                crate::ParameterKind::Float {
                    minimum: 0.,
                    maximum: 1.,
                    step: 1.,
                    ..
                } if section.diagram == Diagram::Ads && slot == 3 => 2,
                crate::ParameterKind::Boolean { .. } => 2,
                crate::ParameterKind::Enum { choices, .. } if choices.len() <= 5 => choices.len(),
                _ => 0,
            });
            let mut value =
                crate::little_parameter_display(descriptor, current, schema.display_decimals);
            if let Some(page) = ui.page(&descriptor.page) {
                page.format_value(descriptor, current, &mut value);
            }
            if matches!(&descriptor.kind, crate::ParameterKind::Float {unit: Some(unit), ..} if unit == "note")
                && (0.0..=127.0).contains(&current)
            {
                value = crate::midi_note_name(current.round() as u8);
            }
            if section.diagram == Diagram::Ads && slot == 3 && steps[slot] == 2 {
                value = if current >= 0.5 { "On" } else { "Off" }.into();
            }
            if let crate::ParameterKind::Enum { choices, .. } = &descriptor.kind
                && choices.len() == control.choice_labels.len()
                && let Some(index) = choices
                    .iter()
                    .position(|choice| f64::from(choice.value) == current)
            {
                value.clone_from(&control.choice_labels[index]);
            }
            let destination = self.parameter_destination(&descriptor.page, Some(&descriptor.id))?;
            let drawbars = if slot == 0 && section.diagram == Diagram::Drawbars {
                let Destination::Parameter { index, .. } = destination else {
                    return None;
                };
                let (_, bank) = ui.page(&descriptor.page)?.drawbars(
                    &self.parameters_on_page(&descriptor.page),
                    index,
                    |p| self.plugin_parameter_value(p),
                )?;
                value = bank
                    .stops
                    .iter()
                    .map(|(level, _)| char::from(b'0' + *level))
                    .collect();
                Some(bank)
            } else {
                None
            };
            // The selector can move when its own value changes the panel layout.
            const VARIANT_SELECTOR: usize = usize::MAX;
            let selector = section
                .when
                .as_ref()
                .is_some_and(|c| c.parameter == control.parameter);
            tiles.push(Tile {
                slot: if selector { VARIANT_SELECTOR } else { slot },
                label: control.label.clone(),
                value,
                drawbars,
                switches: None,
                destination,
            });
        }
        Some(PluginHome {
            panel: Some(Panel {
                index,
                count,
                title: section.title.clone(),
                short_title: section.short_title.clone(),
                diagram: section.diagram,
                fm: section.fm.as_ref().and_then(|spec| {
                    spec.read(|id| {
                        let p = schema.parameters.iter().find(|p| p.id == id)?;
                        self.plugin_parameter_values.get(&p.index).copied()
                    })
                }),
                rotary_controls: section.uses_rotary_controls(),
                levels,
                steps,
            }),
            selected: tiles
                .iter()
                .position(|tile| tile.slot == self.small_plugin.home_index)
                .unwrap_or(0),
            tiles,
            memory: None,
            knobs: vec![],
            illustration_rows: if section.diagram == Diagram::Crossfade {
                let id = &section.controls[0].parameter;
                let descriptor = schema.parameters.iter().find(|p| p.id == *id)?;
                ui.page(&descriptor.page)?
                    .endpoint_symbols(id)?
                    .into_iter()
                    .map(|symbol| Some(symbol.clone()))
                    .collect()
            } else {
                self.program_rows(ui, &section.illustration_rows)?
            },
            symbol: if matches!(
                section.diagram,
                Diagram::Rotor | Diagram::Illustrated | Diagram::WaveSelector
            ) {
                self.live_program_symbol(ui, &section.controls[0].parameter)
                    .cloned()
                    .unwrap_or_default()
            } else {
                PlaySymbol::default()
            },
        })
    }

    fn switch_bank_tile(&self, slot: usize, page: &str, label: &str) -> Option<Tile> {
        let controls = self.parameters_on_page(page);
        if !(2..=8).contains(&controls.len())
            || controls
                .iter()
                .any(|p| !matches!(p.kind, crate::ParameterKind::Boolean { .. }))
        {
            return None;
        }
        let switches: Vec<_> = controls
            .iter()
            .map(|p| self.plugin_parameter_value(p) >= 0.5)
            .collect();
        let value = switches
            .iter()
            .enumerate()
            .map(|(index, &on)| {
                if on {
                    char::from(b'1' + index as u8)
                } else {
                    '-'
                }
            })
            .collect();
        Some(Tile {
            slot,
            label: label.into(),
            value,
            switches: Some(switches),
            drawbars: None,
            destination: self.parameter_destination(page, None)?,
        })
    }

    fn live_program_symbol<'a>(&self, ui: &'a PluginInterface, id: &str) -> Option<&'a PlaySymbol> {
        let schema = self.plugin_parameter_schema.as_ref()?;
        let parameter = schema.parameters.iter().find(|p| p.id == id)?;
        let widget = crate::small::controls::parameter_widget(
            parameter,
            self.plugin_parameter_value(parameter),
        );
        ui.page(&parameter.page)?.control_frame(id, widget)
    }

    fn program_rows(
        &self,
        ui: &PluginInterface,
        rows: &[IllustrationRow],
    ) -> Option<Vec<Option<PlaySymbol>>> {
        let schema = self.plugin_parameter_schema.as_ref()?;
        let mut frames = Vec::with_capacity(rows.len());
        for row in rows {
            let frame = self.live_program_symbol(ui, &row.parameter)?;
            let enabled = if let Some(id) = &row.enabled_by {
                let parameter = schema.parameters.iter().find(|p| &p.id == id)?;
                if !matches!(parameter.kind, crate::ParameterKind::Boolean { .. }) {
                    return None;
                }
                self.plugin_parameter_value(parameter) >= 0.5
            } else {
                true
            };
            frames.push(enabled.then(|| frame.clone()));
        }
        Some(frames)
    }

    pub(super) fn plugin_dashboard(&self, ui: &PluginInterface) -> Option<PluginHome> {
        if !ui.sections.is_empty() {
            return self.instrument_dashboard(ui);
        }
        let mut symbol = ui.symbol.clone();
        let mut rows = Vec::new();
        let mut knobs = Vec::new();
        let mut memory = None;
        let mut tiles = Vec::with_capacity(ui.home.len());
        for (slot, component) in ui.home.iter().enumerate() {
            if let Component::Knob {
                when: Some(condition),
                ..
            } = component
                && !self.matches_choice(condition)?
            {
                continue;
            }
            let tile = match component {
                Component::Program {
                    illustration_parameter,
                    illustration_rows,
                } => {
                    if !illustration_rows.is_empty() {
                        rows = self.program_rows(ui, illustration_rows).unwrap_or_default();
                    }
                    let programs = self
                        .plugin_library_entries()
                        .iter()
                        .position(|(name, _, _)| *name == "PROGRAMS")?;
                    let current = self.plugin_sounds.iter().find(|sound| {
                        Some(sound.id.as_str()) == self.plugin_play_selected_sound_id()
                    });
                    if let Some(sound) = current {
                        symbol = ui.program_symbol(&sound.id);
                        if self.plugin_active_preset_id.is_none() {
                            memory = self.program_memory(ui, sound);
                        }
                    }
                    if let Some(frame) = illustration_parameter
                        .as_deref()
                        .and_then(|id| self.live_program_symbol(ui, id))
                    {
                        symbol = frame.clone();
                    }
                    let preset = self
                        .plugin_presets
                        .iter()
                        .find(|preset| Some(&preset.id) == self.plugin_active_preset_id.as_ref());
                    let value = preset
                        .map(|p| p.name.clone())
                        .or_else(|| current.map(|s| s.display_name.clone()))
                        .unwrap_or_else(|| "Programs".into());
                    Tile {
                        slot,
                        label: "Program".into(),
                        value,
                        switches: None,
                        drawbars: None,
                        destination: Destination::Library(programs),
                    }
                }
                Component::Drawbars { page, bank } => {
                    let design = ui.page(page)?;
                    let stop = design.first_stop(bank)?;
                    let destination = self.parameter_destination(page, Some(stop))?;
                    let Destination::Parameter { index, .. } = destination else {
                        return None;
                    };
                    let (_, drawbars) =
                        design.drawbars(&self.parameters_on_page(page), index, |p| {
                            self.plugin_parameter_value(p)
                        })?;
                    let value = drawbars
                        .stops
                        .iter()
                        .map(|(level, _)| char::from(b'0' + *level))
                        .collect();
                    Tile {
                        slot,
                        label: bank.clone(),
                        value,
                        drawbars: Some(drawbars),
                        switches: None,
                        destination,
                    }
                }
                Component::SwitchBank { page, label } => {
                    self.switch_bank_tile(slot, page, label)?
                }
                Component::Indicator { parameter, label }
                | Component::Knob {
                    parameter, label, ..
                } => {
                    let schema = self.plugin_parameter_schema.as_ref()?;
                    let descriptor = schema.parameters.iter().find(|p| p.id == *parameter)?;
                    let destination =
                        self.parameter_destination(&descriptor.page, Some(parameter))?;
                    let current = self.plugin_parameter_value(descriptor);
                    if matches!(component, Component::Knob { .. }) {
                        if descriptor.flags.read_only {
                            return None;
                        }
                        knobs.push(DashboardKnob::from_widget(
                            crate::small::controls::parameter_widget(descriptor, current),
                        )?);
                    }
                    let mut value = crate::little_parameter_display(
                        descriptor,
                        current,
                        schema.display_decimals,
                    );
                    if let Some(page) = ui.page(&descriptor.page) {
                        page.format_value(descriptor, current, &mut value);
                    }
                    Tile {
                        slot,
                        label: label.clone(),
                        value,
                        switches: None,
                        drawbars: None,
                        destination,
                    }
                }
            };
            tiles.push(tile);
        }
        if tiles.is_empty() {
            return None;
        }
        Some(PluginHome {
            panel: None,
            knobs,
            illustration_rows: rows,
            memory,
            selected: tiles
                .iter()
                .position(|tile| tile.slot == self.small_plugin.home_index)
                .unwrap_or(0),
            symbol,
            tiles,
        })
    }
}
