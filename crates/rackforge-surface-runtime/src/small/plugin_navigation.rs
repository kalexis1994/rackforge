//! SMALL-only navigation inside the instrument library. The host still owns
//! loading, preset operations, parameter editing, undo and the LITTLE menu.
use super::{Body, PlayCarousel, PlaySymbol, PluginInterface, SmallScreen, SoftKey, Viewport};
use crate::{Action, Input, Menu, Page, PluginPlayContext};

mod carousel;
mod dashboard;
pub use dashboard::PluginHome;
#[cfg(test)]
mod tests;

#[derive(Debug, Default)]
pub(crate) struct PluginNavigation {
    menu_open: bool,
    home_index: usize,
    section_index: usize,
    menu_index: Option<usize>,
    shortcut_page: Option<Page>,
    program_origin: Option<Page>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Library(usize),
    Parameter { page: usize, index: usize },
}

impl Menu {
    /// Restore the playing sound and its browser cursor, then show the instrument.
    pub fn show_small_active_mode(&mut self) {
        self.show_active_mode();
        self.small_plugin = PluginNavigation::default();
        if self.active_mode == crate::ActiveMode::Play {
            self.plugin_library_index = 0;
            self.page = if self.active_plugin_instance_id.is_some() {
                Page::PluginLibrary
            } else {
                Page::Play
            };
        }
    }

    fn matches_choice(&self, condition: &super::plugin_interface::ChoiceCondition) -> Option<bool> {
        let parameter = self
            .plugin_parameter_schema
            .as_ref()?
            .parameters
            .iter()
            .find(|p| p.id == condition.parameter)?;
        let crate::ParameterKind::Enum { choices, .. } = &parameter.kind else {
            return None;
        };
        choices
            .iter()
            .any(|choice| choice.value == condition.value)
            .then(|| self.plugin_parameter_value(parameter) == f64::from(condition.value))
    }

    /// Accept values from mapped controls and other views only for the displayed instance.
    pub fn sync_instance_parameter(&mut self, instance: &str, index: u32, value: f64) {
        let target = self
            .parameter_target
            .as_deref()
            .or(self.active_plugin_instance_id.as_deref());
        if target == Some(instance) && !self.is_plugin_loading() {
            self.complete_plugin_parameter_set(index, value);
        }
    }

    /// A controller shortcut targets the current standalone instrument only.
    /// Keep its editor and Home focus intact until a sound is confirmed.
    pub fn open_small_programs(&mut self) {
        if self.plugin_play_context != PluginPlayContext::Standalone
            || self.parameter_target.is_some()
            || self.active_plugin_instance_id.is_none()
            || self.is_plugin_loading()
            || self.plugin_sounds.is_empty()
        {
            return;
        }
        match self.page {
            Page::Home
            | Page::Play
            | Page::PlayEffects
            | Page::PlayEffect
            | Page::PlayEffectAdd
            | Page::Live
            | Page::LiveRacks
            | Page::LiveSongs
            | Page::LiveSongParts
            | Page::LiveSetlists
            | Page::LiveSetlistEntries
            | Page::Config
            | Page::System
            | Page::Audio
            | Page::Midi
            | Page::MidiDevices
            | Page::Plugins
            | Page::PluginLibrary
            | Page::PluginParameters
            | Page::PluginParameterPages
            | Page::PluginParameterValue
            | Page::PluginPresets => {
                self.small_plugin.program_origin = Some(self.page);
                let active = self.plugin_active_sound_id.clone();
                self.focus_plugin_play_sound(active.as_deref());
                self.page = Page::PluginPlay;
            }
            Page::PluginPrograms | Page::PluginPlay => {
                self.page = self
                    .small_plugin
                    .program_origin
                    .take()
                    .unwrap_or(Page::PluginLibrary);
            }
            _ => {}
        }
    }

    /// Use the same instance lookup for every gesture and for the rendered frame.
    pub fn apply_small_input<'a>(
        &mut self,
        input: Input,
        lookup: impl FnOnce(&str) -> Option<&'a PluginInterface>,
    ) {
        if self.at_live_boundary(input) {
            return;
        }
        if self.plugin_play_context != PluginPlayContext::Standalone
            || self.parameter_target.is_some()
            || self.is_plugin_loading()
        {
            return self.apply_input(input);
        }
        if self.page == Page::PluginPlay && matches!(input, Input::Button2Long | Input::Button3Long)
        {
            if let Some(ui) = self.active_plugin_instance_id.as_deref().and_then(lookup)
                && let Some(index) = self.adjacent_patch_bank(ui, input == Input::Button3Long)
            {
                self.plugin_play_index = index;
                return;
            }
            return self.apply_input(input);
        }
        let Some(action) = input.default_navigation() else {
            return self.apply_input(input);
        };
        if self.small_plugin.program_origin.is_some() {
            match (self.page, action) {
                (Page::PluginPlay, Action::Select) => {
                    self.apply_input(input);
                    if matches!(
                        self.pending_command,
                        Some(crate::MenuCommand::SelectSound { .. })
                    ) {
                        self.small_plugin.program_origin = None;
                        self.small_plugin.menu_open = false;
                        self.small_plugin.shortcut_page = None;
                        self.plugin_parameter_editor = None;
                        self.page = Page::PluginLibrary;
                    }
                    return;
                }
                (Page::PluginPrograms, Action::Back) | (Page::PluginPlay, Action::Back)
                    if self.page == Page::PluginPrograms || self.plugin_banks().len() <= 1 =>
                {
                    self.open_small_programs();
                    return;
                }
                (Page::PluginPrograms | Page::PluginPlay, _) => {}
                _ => self.small_plugin.program_origin = None,
            }
        }
        if self.small_plugin.shortcut_page == Some(self.page) {
            match self.page {
                Page::PluginParameterValue => {
                    self.apply_input(input);
                    if self.page == Page::PluginParameters {
                        self.return_from_small_shortcut();
                    }
                    return;
                }
                Page::PluginParameters if action == Action::Back => {
                    self.return_from_small_shortcut();
                    return;
                }
                _ => {}
            }
        }
        if self.page == Page::PluginPrograms && action == Action::Select {
            self.apply_input(input);
            if self.page == Page::PluginPlay
                && self.plugin_active_preset_id.is_none()
                && self
                    .active_plugin_instance_id
                    .as_deref()
                    .and_then(lookup)
                    .is_some_and(PluginInterface::has_program_cards)
                && let Some(index) = self.filtered_sounds().iter().position(|sound| {
                    Some(sound.id.as_str()) == self.plugin_active_sound_id.as_deref()
                })
            {
                self.plugin_play_index = index;
            }
            return;
        }
        if self.page != Page::PluginLibrary {
            return self.apply_input(input);
        }
        let ui = self.active_plugin_instance_id.as_deref().and_then(lookup);
        let home = ui.and_then(|ui| self.plugin_dashboard(ui));
        if !self.small_plugin.menu_open
            && let Some(home) = &home
        {
            match input {
                Input::Button1 => self.small_plugin.menu_open = true,
                Input::EncoderPress => self.open_home_control(home, ui),
                Input::Button4 => self.apply_input(input),
                Input::Button2 | Input::Button3 if home.panel.is_some() => {
                    let panel = home.panel.as_ref().unwrap();
                    self.small_plugin.section_index = turn(action, panel.index, panel.count);
                    self.small_plugin.home_index = 0;
                }
                _ => {
                    self.small_plugin.home_index =
                        home.tiles[turn(action, home.selected, home.len())].slot
                }
            }
            return;
        }
        let (items, selected) = self.plugin_carousel(ui);
        match action {
            Action::Previous | Action::Next => {
                let next = turn(action, selected, items.len());
                self.small_plugin.menu_index = Some(items[next].slot);
                if let Destination::Library(index) = items[next].destination {
                    self.plugin_library_index = index;
                }
            }
            Action::Select => {
                self.small_plugin.menu_index = Some(items[selected].slot);
                self.open_destination(items[selected].destination, ui);
            }
            Action::Back if home.is_some() => self.small_plugin.menu_open = false,
            Action::Back => self.apply_input(input),
        }
    }

    fn open_home_control(&mut self, home: &PluginHome, ui: Option<&PluginInterface>) {
        self.open_destination(home.destination(), ui);
        let tile = &home.tiles[home.selected];
        if self.page != Page::PluginParameters || tile.drawbars.is_some() || tile.switches.is_some()
        {
            return;
        }
        self.open_plugin_parameter();
        if self.page == Page::PluginParameterValue {
            self.small_plugin.shortcut_page = Some(self.page);
        } else if matches!(
            self.pending_command,
            Some(crate::MenuCommand::TriggerPluginParameter { .. })
        ) {
            self.return_from_small_shortcut();
        }
    }

    fn return_from_small_shortcut(&mut self) {
        self.small_plugin.shortcut_page = None;
        self.page = Page::PluginLibrary;
    }

    fn open_destination(&mut self, destination: Destination, ui: Option<&PluginInterface>) {
        match destination {
            Destination::Library(index) => {
                self.small_plugin.shortcut_page = None;
                self.plugin_library_index = index;
                self.apply_input(Input::Button1);
                if matches!(self.page, Page::PluginPrograms | Page::PluginPlay)
                    && ui.is_some_and(PluginInterface::has_program_cards)
                    && self.plugin_active_preset_id.is_none()
                {
                    let active = self.plugin_active_sound_id.clone();
                    self.focus_plugin_play_sound(active.as_deref());
                }
            }
            Destination::Parameter { page, index } => {
                self.small_plugin.shortcut_page = Some(Page::PluginParameters);
                self.plugin_parameter_page_index = page;
                self.plugin_parameter_index = index;
                self.page = Page::PluginParameters;
            }
        }
    }

    fn parameter_destination(&self, page: &str, parameter: Option<&str>) -> Option<Destination> {
        let page_index = self
            .plugin_parameter_pages()
            .iter()
            .position(|p| p.id == page)?;
        let index = match parameter {
            Some(id) => self
                .parameters_on_page(page)
                .iter()
                .position(|p| p.id == id)?,
            None => 0,
        };
        Some(Destination::Parameter {
            page: page_index,
            index,
        })
    }

    pub(super) fn small_plugin_library(
        &self,
        viewport: Viewport,
        ui: Option<&PluginInterface>,
    ) -> SmallScreen {
        let (title, body, keys) = if !self.small_plugin.menu_open
            && let Some(home) = ui.and_then(|ui| self.plugin_dashboard(ui))
        {
            let mut keys = SoftKey::browse(home.panel.as_ref().map_or(home.len(), |p| p.count));
            keys[0] = SoftKey::Menu;
            (
                home.panel.as_ref().map_or_else(
                    || home.tiles[home.selected].label.clone(),
                    |p| p.title.clone(),
                ),
                Body::PluginHome(Box::new(home)),
                keys,
            )
        } else {
            let (items, selected) = self.plugin_carousel(ui);
            let total = items.len();
            let focused = &items[selected];
            let carousel = PlayCarousel {
                selected,
                total,
                label: focused.label.clone(),
                short_label: focused.label.clone(),
                active: false,
                symbol: focused.symbol.clone(),
                count: focused.count,
                neighbors: (total > 2).then(|| {
                    [
                        items[(selected + total - 1) % total].symbol.clone(),
                        items[(selected + 1) % total].symbol.clone(),
                    ]
                }),
            };
            (
                "MENU".into(),
                Body::Play(Box::new(carousel)),
                SoftKey::browse(total),
            )
        };
        SmallScreen {
            viewport,
            title,
            section: Default::default(),
            stage: None,
            feedback: None,
            body,
            keys,
        }
    }
}

fn turn(action: Action, selected: usize, total: usize) -> usize {
    match action {
        Action::Next => (selected + 1) % total,
        Action::Previous => (selected + total - 1) % total,
        _ => selected,
    }
}
