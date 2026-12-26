use super::plugin_interface::{BankMarker, ProgramAddress};
use super::{
    Body, PlaySymbol, PluginInterface, SmallScreen, SoftKey, Viewport, keys::ListNavigation,
};
use crate::{Menu, PlaySound};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProgramMemory {
    pub address: ProgramAddress,
    pub bank: String,
}

impl Menu {
    /// A held arrow follows a patch column in catalog order. Imported and
    /// user sounds do not need to be contiguous or provide any addresses.
    pub(super) fn adjacent_patch_bank(&self, ui: &PluginInterface, forward: bool) -> Option<usize> {
        let sounds = self.filtered_sounds();
        let selected = self.plugin_play_index;
        let current = ui.program_address(&sounds.get(selected)?.id)?;
        if !matches!(current.marker, BankMarker::Group { .. }) {
            return None;
        }
        (1..sounds.len())
            .map(|offset| {
                let step = if forward {
                    offset
                } else {
                    sounds.len() - offset
                };
                (selected + step) % sounds.len()
            })
            .find(|&index| {
                ui.program_address(&sounds[index].id)
                    .is_some_and(|candidate| {
                        candidate.digits[1] == current.digits[1] && candidate != current
                    })
            })
    }

    pub(super) fn program_bank_label<'a>(&self, bank: &'a str) -> &'a str {
        bank.strip_prefix(&self.active_plugin_short_name)
            .and_then(|name| name.strip_prefix(' '))
            .filter(|label| {
                !label.is_empty() && !self.plugin_sounds.iter().any(|s| s.bank == *label)
            })
            .unwrap_or(bank)
    }

    pub(super) fn program_memory(
        &self,
        ui: &PluginInterface,
        sound: &PlaySound,
    ) -> Option<ProgramMemory> {
        Some(ProgramMemory {
            address: ui.program_address(&sound.id)?,
            bank: crate::clean_surface_text(self.program_bank_label(&sound.bank), ""),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramCard {
    pub(crate) memory: Option<ProgramMemory>,
    pub name: String,
    pub symbol: PlaySymbol,
    pub active: bool,
    pub selected: usize,
    pub total: usize,
}

impl ProgramCard {
    pub(super) fn description(&self) -> String {
        let marker = if self.active { "  active" } else { "" };
        format!(
            "{} of {}  {}{marker}",
            self.selected + 1,
            self.total,
            self.name
        )
    }
}

impl Menu {
    pub(super) fn program_card(
        &self,
        viewport: Viewport,
        ui: &PluginInterface,
        sounds: &[&PlaySound],
    ) -> Option<SmallScreen> {
        let selected = self.plugin_play_index;
        let sound = sounds.get(selected)?;
        let total = sounds.len();
        let card = ProgramCard {
            memory: self.program_memory(ui, sound),
            name: sound.display_name.clone(),
            symbol: ui.program_symbol(&sound.id),
            active: self.plugin_active_preset_id.is_none()
                && self.plugin_play_selected_sound_id() == Some(&sound.id),
            selected,
            total,
        };
        Some(SmallScreen {
            title: "PROGRAMS".into(),
            viewport,
            stage: None,
            section: Default::default(),
            feedback: None,
            keys: SoftKey::list(ListNavigation::Circular.neighbors(selected, total)),
            body: Body::Program(Box::new(card)),
        })
    }
}
