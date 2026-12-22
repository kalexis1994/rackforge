use super::{Destination, Menu, PluginInterface};
use crate::small::PlaySymbol;
use crate::small::plugin_interface::{Component, Drawbars};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginHome {
    pub(crate) selected: usize,
    pub(crate) symbol: PlaySymbol,
    pub(crate) tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tile {
    pub label: String,
    pub value: String,
    pub drawbars: Option<Drawbars>,
    destination: Destination,
}

impl PluginHome {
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
    pub(super) fn plugin_dashboard(&self, ui: &PluginInterface) -> Option<PluginHome> {
        let schema = self.plugin_parameter_schema.as_ref()?;
        let mut tiles = Vec::with_capacity(ui.home.len());
        for component in &ui.home {
            let tile = match component {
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
                        label: bank.clone(),
                        value,
                        drawbars: Some(drawbars),
                        destination,
                    }
                }
                Component::Indicator { parameter, label } => {
                    let descriptor = schema.parameters.iter().find(|p| p.id == *parameter)?;
                    let destination =
                        self.parameter_destination(&descriptor.page, Some(parameter))?;
                    let value = crate::little_parameter_display(
                        descriptor,
                        self.plugin_parameter_value(descriptor),
                        schema.display_decimals,
                    );
                    Tile {
                        label: label.clone(),
                        value,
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
            selected: self.small_plugin.home_index.min(tiles.len() - 1),
            symbol: ui.symbol.clone(),
            tiles,
        })
    }
}
