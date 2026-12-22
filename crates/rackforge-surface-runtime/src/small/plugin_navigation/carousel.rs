use super::{Destination, Menu, PlaySymbol, PluginInterface};
use crate::small::plugin_interface::MenuItem;
use std::sync::LazyLock;

macro_rules! library_symbol {
    ($name:literal) => {
        LazyLock::new(|| {
            PlaySymbol::from_svg(
                Some(include_str!(concat!("../symbols/", $name, "/small.svg"))),
                Some(include_str!(concat!("../symbols/", $name, "/medium.svg"))),
                Some(include_str!(concat!("../symbols/", $name, "/large.svg"))),
            )
            .expect("invalid plugin library symbol")
        })
    };
}

static PROGRAMS: LazyLock<PlaySymbol> = library_symbol!("programs");
static PRESETS: LazyLock<PlaySymbol> = library_symbol!("presets");
static CONTROLS: LazyLock<PlaySymbol> = library_symbol!("controls");

pub(super) struct Entry {
    pub slot: usize,
    pub label: String,
    pub symbol: PlaySymbol,
    pub count: Option<usize>,
    pub destination: Destination,
}

impl Menu {
    pub(super) fn plugin_carousel(&self, ui: Option<&PluginInterface>) -> (Vec<Entry>, usize) {
        let mut required = self
            .plugin_library_entries()
            .into_iter()
            .enumerate()
            .map(|(index, (label, count, _))| Entry {
                slot: ui.map_or(0, |ui| ui.menu.len()) + index,
                label: label.to_string(),
                symbol: match label {
                    "PROGRAMS" => PROGRAMS.clone(),
                    "PRESETS" => PRESETS.clone(),
                    _ => CONTROLS.clone(),
                },
                count: Some(count),
                destination: Destination::Library(index),
            })
            .collect::<Vec<_>>();
        let mut entries = Vec::new();
        if let Some(ui) = ui {
            for (slot, item) in ui.menu.iter().enumerate() {
                let mut entry = if let Some(page) = item.target.strip_prefix("page:") {
                    let Some(entry) = self.page_shortcut(ui, slot, page, item) else {
                        continue;
                    };
                    entry
                } else {
                    let Some(i) = required
                        .iter()
                        .position(|entry| entry.label.eq_ignore_ascii_case(&item.target))
                    else {
                        continue;
                    };
                    Entry {
                        slot,
                        ..required.remove(i)
                    }
                };
                if let Some(label) = &item.label {
                    entry.label.clone_from(label);
                }
                if let Some(symbol) = &item.illustration {
                    entry.symbol = symbol.clone();
                }
                entries.push(entry);
            }
        }
        // A partial menu can reorder existing destinations, never remove them.
        entries.extend(required);
        let selected = self
            .small_plugin
            .menu_index
            .and_then(|slot| entries.iter().position(|entry| entry.slot == slot))
            .unwrap_or_else(|| {
                if ui.is_some_and(|ui| !ui.menu.is_empty()) {
                    0
                } else {
                    self.plugin_library_index
                }
            })
            .min(entries.len() - 1);
        (entries, selected)
    }

    fn page_shortcut(
        &self,
        ui: &PluginInterface,
        slot: usize,
        page: &str,
        item: &MenuItem,
    ) -> Option<Entry> {
        if let Some(condition) = &item.when
            && !self.matches_choice(condition)?
        {
            return None;
        }
        let destination = self.parameter_destination(page, item.parameter.as_deref())?;
        let label = ui.page(page).map(|p| p.title.clone()).or_else(|| {
            self.plugin_parameter_pages()
                .iter()
                .find(|p| p.id == page)
                .map(|p| p.name.clone())
        })?;
        Some(Entry {
            slot,
            label,
            destination,
            count: None,
            symbol: ui.page_symbol(page),
        })
    }
}
