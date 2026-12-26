//! Compile optional package data once. No plugin code runs during projection.
use super::{Control, PlaySymbol, Role, Widget};
use rackforge_plugin_api::{ParameterDescriptor, ParameterKind};
use serde::Deserialize;
use std::collections::BTreeMap;

mod drawbars;
mod illustrations;
mod navigation;
mod programs;
pub(super) use drawbars::{Cap, DrawbarDirection, Drawbars};
pub(super) use navigation::{ChoiceCondition, Component, IllustrationRow, MenuItem, valid_rows};
pub(super) use programs::{BankMarker, ProgramAddress};

#[cfg(test)]
mod tests;

pub const MAX_INTERFACE_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub struct PluginInterface {
    live_parameters: Vec<String>,
    pub(super) actions: Vec<super::plugin_actions::ActionSpec>,
    pages: BTreeMap<String, PluginPage>,
    pub(super) symbol: PlaySymbol,
    pub(super) home: Vec<Component>,
    pub(super) sections: Vec<super::instrument_panel::Section>,
    pub(super) menu: Vec<MenuItem>,
    programs: Option<programs::ProgramBrowser>,
}

#[derive(Debug)]
pub(super) struct PluginPage {
    pub title: String,
    layout: Layout,
    accent: Role,
    illustration: PlaySymbol,
    controls: BTreeMap<String, Presentation>,
    drawbar_banks: Vec<drawbars::Bank>,
    drawbar_direction: DrawbarDirection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Portrait {
    pub illustration: PlaySymbol,
    pub accent: Role,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    live_parameters: Vec<String>,
    #[serde(default)]
    actions: Vec<super::plugin_actions::ActionSpec>,
    schema_version: u32,
    plugin_id: String,
    #[serde(default)]
    symbols: Vec<illustrations::SymbolSpec>,
    home: Option<navigation::HomeSpec>,
    menu: Option<navigation::MenuSpec>,
    programs: Option<programs::ProgramSpec>,
    #[serde(default)]
    pages: Vec<PageSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageSpec {
    page: String,
    #[serde(default)]
    drawbar_direction: DrawbarDirection,
    title: String,
    layout: Layout,
    #[serde(default)]
    illustration: Option<String>,
    #[serde(default)]
    accent: Accent,
    #[serde(default)]
    controls: Vec<ControlSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    Portrait,
    Bank,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Accent {
    #[default]
    Gold,
    Cyan,
    Green,
    Red,
}

impl Accent {
    fn role(&self) -> Role {
        match self {
            Self::Gold => Role::Value,
            Self::Cyan => Role::Brand,
            Self::Green => Role::Active,
            Self::Red => Role::Peak,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlSpec {
    parameter: String,
    label: Option<String>,
    drawbar: Option<drawbars::Stop>,
    widget: Option<Style>,
    format: Option<Format>,
    decimals: Option<u8>,
    #[serde(default)]
    frames: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Style {
    Knob,
    Fader,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Format {
    Percent,
    GainDb,
}

#[derive(Debug)]
struct Presentation {
    label: Option<String>,
    widget: Option<Style>,
    format: Option<Format>,
    decimals: Option<u8>,
    frames: Vec<PlaySymbol>,
}

fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 96 && !text.chars().any(char::is_control)
}

impl PluginInterface {
    /// Values changed inside the instrument, for example by a pedal or timer.
    pub fn live_parameters(&self) -> &[String] {
        &self.live_parameters
    }

    pub fn parse(source: &str, plugin_id: &str, symbol: &PlaySymbol) -> Result<Self, String> {
        if source.len() > MAX_INTERFACE_BYTES {
            return Err("SMALL interface exceeds 64 KiB".into());
        }
        let doc: Document = serde_json::from_str(source).map_err(|e| e.to_string())?;
        let custom_browser = !doc.live_parameters.is_empty()
            || !doc.actions.is_empty()
            || doc.home.is_some()
            || doc.menu.is_some()
            || doc.programs.is_some();
        if !matches!(doc.schema_version, 1 | 2)
            || doc.plugin_id != plugin_id
            || doc.live_parameters.len() > 16
            || doc
                .live_parameters
                .iter()
                .enumerate()
                .any(|(i, id)| !valid(id) || doc.live_parameters[..i].contains(id))
            || doc.pages.len() > 32
            || (doc.schema_version == 1 && custom_browser)
            || (doc.pages.is_empty() && !custom_browser)
        {
            return Err("Unsupported SMALL version, plugin ID or page count".into());
        }
        super::plugin_actions::validate(&doc.actions)?;
        let mut pages = BTreeMap::new();
        let mut artwork = illustrations::Catalog::compile(doc.symbols)?;
        let (home, sections) = match doc.home {
            Some(navigation::HomeSpec::Instrument { sections }) => {
                super::instrument_panel::validate(&sections)?;
                (Vec::new(), sections)
            }
            dashboard => (navigation::components(dashboard)?, Vec::new()),
        };
        let menu = navigation::items(doc.menu, &mut artwork)?;
        let programs = doc
            .programs
            .map(|spec| spec.compile(&mut artwork))
            .transpose()?;
        for spec in doc.pages {
            if !valid(&spec.page)
                || !valid(&spec.title)
                || spec.controls.len() > 128
                || pages.contains_key(&spec.page)
            {
                return Err("Invalid or duplicate SMALL page".into());
            }
            let illustration = spec
                .illustration
                .as_deref()
                .map(|source| artwork.resolve(source))
                .transpose()?
                .unwrap_or_else(|| symbol.clone());
            let mut controls = BTreeMap::new();
            let drawbar_banks = drawbars::banks(&spec.controls)?;
            for control in spec.controls {
                if control
                    .decimals
                    .is_some_and(|n| n > 6 || control.format.is_some())
                    || !valid(&control.parameter)
                    || control.label.as_ref().is_some_and(|s| !valid(s))
                    || control.frames.len() > 16
                    || controls.contains_key(&control.parameter)
                {
                    return Err("Invalid or duplicate SMALL control".into());
                }
                controls.insert(
                    control.parameter,
                    Presentation {
                        label: control.label,
                        widget: control.widget,
                        format: control.format,
                        decimals: control.decimals,
                        frames: control
                            .frames
                            .iter()
                            .map(|source| artwork.resolve(source))
                            .collect::<Result<_, _>>()?,
                    },
                );
            }
            pages.insert(
                spec.page,
                PluginPage {
                    title: spec.title,
                    layout: spec.layout,
                    accent: spec.accent.role(),
                    illustration,
                    controls,
                    drawbar_banks,
                    drawbar_direction: spec.drawbar_direction,
                },
            );
        }
        Ok(Self {
            live_parameters: doc.live_parameters,
            actions: doc.actions,
            pages,
            home,
            sections,
            menu,
            programs,
            symbol: symbol.clone(),
        })
    }

    pub(super) fn page(&self, id: &str) -> Option<&PluginPage> {
        self.pages.get(id)
    }

    pub(super) fn page_symbol(&self, id: &str) -> PlaySymbol {
        self.pages
            .get(id)
            .map_or(&self.symbol, |page| &page.illustration)
            .clone()
    }
}

impl PluginPage {
    // A drawing or label cannot change parameter identity, range, order or permissions.
    pub fn present(&self, parameter: &ParameterDescriptor, value: f64, control: &mut Control) {
        let Some(hint) = self.controls.get(&parameter.id) else {
            return;
        };
        if let Some(name) = &hint.label {
            control.name.clone_from(name);
        }
        self.format_value(parameter, value, &mut control.value);
        if let Widget::Knob { position, origin } | Widget::Fader { position, origin } =
            control.widget
        {
            control.widget = match hint.widget {
                Some(Style::Knob) => Widget::Knob { position, origin },
                Some(Style::Fader) => Widget::Fader { position, origin },
                None => control.widget,
            }
        }
    }

    pub(super) fn format_value(
        &self,
        parameter: &ParameterDescriptor,
        value: f64,
        text: &mut String,
    ) {
        let Some(hint) = self.controls.get(&parameter.id) else {
            return;
        };
        if let Some(precision) = hint.decimals {
            *text = crate::little_parameter_display(parameter, value, Some(precision));
        }
        if let ParameterKind::Float {
            minimum,
            maximum,
            unit,
            ..
        } = &parameter.kind
        {
            match hint.format {
                Some(Format::Percent)
                    if *minimum == 0.
                        && *maximum == 1.
                        && unit.as_deref().unwrap_or("").is_empty() =>
                {
                    *text = format!("{:.0}%", value * 100.0);
                }
                Some(Format::GainDb) if *minimum >= 0. && unit.as_deref() == Some("x") => {
                    *text = if value > 0. {
                        format!("{:.1} dB", 20. * value.log10())
                    } else {
                        "Muted".into()
                    };
                }
                _ => {}
            }
        }
        *text = text
            .replace('\u{b0}', "deg")
            .replace('¢', "ct")
            .replace('Ω', "Ohm")
            .replace('′', "'")
            .replace('–', "-")
            .replace('\u{b2}', "2")
            .replace('\u{b3}', "3")
            .replace('\u{d7}', "x");
    }

    pub(super) fn endpoint_symbols(&self, id: &str) -> Option<[&PlaySymbol; 2]> {
        let frames = &self.controls.get(id)?.frames;
        (frames.len() >= 2).then(|| [&frames[0], &frames[frames.len() - 1]])
    }

    pub(super) fn control_frame(&self, id: &str, widget: Widget) -> Option<&PlaySymbol> {
        let frames = &self.controls.get(id)?.frames;
        let index = match widget {
            Widget::Knob { position, .. } | Widget::Fader { position, .. } => {
                position.at(frames.len().saturating_sub(1))
            }
            Widget::Selector { selected, count } if count == frames.len() => selected,
            Widget::Toggle { on } if frames.len() == 2 => usize::from(on),
            _ if frames.len() == 1 => 0,
            _ => return None,
        };
        frames.get(index)
    }

    pub fn portrait(&self, id: &str, widget: Widget) -> Option<Portrait> {
        if !matches!(self.layout, Layout::Portrait) {
            return None;
        }
        Some(Portrait {
            illustration: self
                .control_frame(id, widget)
                .or_else(|| self.controls.get(id)?.frames.first())
                .unwrap_or(&self.illustration)
                .clone(),
            accent: self.accent,
        })
    }
}
