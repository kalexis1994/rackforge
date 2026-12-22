use super::{
    Body, PlaySymbol, PluginInterface, SmallScreen, SoftKey, Viewport, keys::ListNavigation,
};
use crate::{Menu, PlaySound};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramCard {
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
