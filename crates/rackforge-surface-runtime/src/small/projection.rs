use super::{Body, Row, SmallScreen, Viewport};
use crate::{AUDIO_ITEMS, CONFIG_DETAILS, CONFIG_ITEMS, MIDI_DETAILS, MIDI_ITEMS, Menu, Page};

impl Menu {
    pub fn render_small(&self) -> SmallScreen {
        self.render_small_for(Viewport::LCD_128X64)
    }
    pub fn render_small_for(&self, viewport: Viewport) -> SmallScreen {
        self.render_small_with_interface(viewport, |_| None)
    }

    /// Look up the actual edit target after input. The carousel cursor may
    /// point at a different plugin, and effects own their own parameters.
    pub fn render_small_with_interface<'a>(
        &self,
        viewport: Viewport,
        lookup: impl FnOnce(&str) -> Option<&'a super::PluginInterface>,
    ) -> SmallScreen {
        let mut screen = self.small_page(viewport, lookup).unwrap_or_else(|| {
            // Preserve the original handling of empty collections and less common settings.
            let screen = self.render();
            SmallScreen {
                section: Default::default(),
                stage: None,
                feedback: None,
                viewport,
                title: screen
                    .header
                    .text((viewport.layout().width - 16) / 6)
                    .unwrap_or_default(),
                body: Body::Message {
                    first: screen.line_1,
                    second: screen.line_2,
                },
                keys: super::SoftKey::BROWSE,
            }
        });
        screen.section = super::Section::for_page(self.page);
        screen
    }

    fn small_page<'a>(
        &self,
        viewport: Viewport,
        lookup: impl FnOnce(&str) -> Option<&'a super::PluginInterface>,
    ) -> Option<SmallScreen> {
        if let Some(screen) = self.small_status(viewport) {
            return Some(screen);
        }

        match self.page {
            Page::ConfigRackName
            | Page::ConfigRackSlotName
            | Page::ConfigSongName
            | Page::ConfigSongPartName
            | Page::ConfigSetlistName
            | Page::PluginPresetName
            | Page::PluginName
            | Page::SystemWifiPassword => self.small_text_field(viewport),
            Page::ProgramEditorRoot
            | Page::ProgramEditorSection
            | Page::ProgramEditorField
            | Page::ProgramEditorSound => self.small_program(viewport),
            Page::Home => viewport.home(self.home_index),
            Page::Live => Some(SmallScreen {
                viewport,
                title: "LIVE".into(),
                section: super::Section::Live,
                stage: None,
                feedback: None,
                body: Body::LiveHome {
                    selected: self.live_index,
                },
                keys: if viewport.stacked_home() {
                    super::SoftKey::BROWSE_LIST
                } else {
                    super::SoftKey::BROWSE
                },
            }),
            Page::Config => viewport.menu_with_details(
                "SETTINGS",
                self.config_index,
                &CONFIG_ITEMS,
                &CONFIG_DETAILS,
            ),
            Page::Midi => {
                viewport.menu_with_details("MIDI", self.midi_index, &MIDI_ITEMS, &MIDI_DETAILS)
            }
            Page::MidiVelocityTarget | Page::MidiVelocityPoints | Page::MidiVelocityValue => {
                self.small_velocity(viewport)
            }
            Page::ConfigRackSlotEditor
            | Page::ConfigRackSlotLowKey
            | Page::ConfigRackSlotHighKey
            | Page::ConfigRackSlotPan
            | Page::ConfigRackSlotLevel
            | Page::KeyboardParts => self.small_rack(viewport),
            Page::Audio => viewport.list("AUDIO", self.audio_index, AUDIO_ITEMS.len(), |index| {
                Row::new(AUDIO_ITEMS[index]).value(self.audio_setting_detail(index))
            }),
            Page::LiveRacks
            | Page::LiveSongs
            | Page::LiveSongParts
            | Page::LiveSetlists
            | Page::LiveSetlistEntries => self.small_live(viewport),
            Page::Play => Some(self.small_play(viewport)),
            Page::PlayEffects => viewport.list(
                "EFFECTS",
                self.play_effects_index,
                self.play_chain.len() + 1,
                |i| {
                    if i == 0 {
                        return Row::new("+ ADD EFFECT");
                    }
                    let effect = &self.play_chain[i - 1];
                    Row::new(&effect.name).value(if effect.enabled { "ON" } else { "OFF" })
                },
            ),
            Page::PlayEffectAdd => viewport.list(
                "ADD EFFECT",
                self.play_effect_add_index,
                self.play_effect_plugins.len(),
                |i| Row::new(&self.play_effect_plugins[i].full_name),
            ),
            Page::PlayEffect => {
                let effect = self.open_play_effect()?;
                viewport.list(
                    &effect.short_name,
                    self.play_effect_menu_index,
                    3,
                    |i| match i {
                        0 => Row::new("ENABLED").value(if effect.enabled { "ON" } else { "OFF" }),
                        1 => Row::new("PANEL"),
                        _ => Row::new("REMOVE"),
                    },
                )
            }
            Page::PluginLibrary
                if self.plugin_play_context == crate::PluginPlayContext::Standalone =>
            {
                let interface = self.active_plugin_instance_id.as_deref().and_then(lookup);
                Some(self.small_plugin_library(viewport, interface))
            }
            Page::PluginLibrary => {
                let entries = self.plugin_library_entries();
                viewport.list(
                    &self.active_plugin_short_name,
                    self.plugin_library_index,
                    entries.len(),
                    |i| {
                        let (name, count, _) = entries[i];
                        Row::new(name).value(count.to_string())
                    },
                )
            }
            Page::PluginPresets => viewport.list(
                "PRESETS",
                self.plugin_preset_index,
                self.plugin_presets.len() + 1,
                |i| {
                    if i == 0 {
                        return Row::new("+ SAVE CURRENT");
                    }
                    let preset = &self.plugin_presets[i - 1];
                    Row::new(&preset.name)
                        .active(self.plugin_active_preset_id.as_ref() == Some(&preset.id))
                },
            ),
            Page::PluginPrograms => {
                let banks = self.plugin_banks();
                let cards = self.plugin_play_context == crate::PluginPlayContext::Standalone
                    && self
                        .active_plugin_instance_id
                        .as_deref()
                        .and_then(lookup)
                        .is_some_and(super::PluginInterface::has_program_cards);
                viewport.list("BANKS", self.plugin_program_bank_index, banks.len(), |i| {
                    let bank = banks[i];
                    let title = if cards {
                        self.program_bank_label(bank)
                    } else {
                        bank
                    };
                    Row::new(if title.is_empty() { "PROGRAMS" } else { title }).value(
                        self.plugin_sounds
                            .iter()
                            .filter(|sound| sound.bank == bank)
                            .count()
                            .to_string(),
                    )
                })
            }
            Page::PluginPlay => {
                let sounds = self.filtered_sounds();
                if self.plugin_play_context == crate::PluginPlayContext::Standalone
                    && let Some(ui) = self.active_plugin_instance_id.as_deref().and_then(lookup)
                    && ui.has_program_cards()
                {
                    return self.program_card(viewport, ui, &sounds);
                }
                viewport.list(
                    &self.active_plugin_short_name,
                    self.plugin_play_index,
                    sounds.len(),
                    |i| {
                        Row::new(&sounds[i].name)
                            .value(if viewport.layout().width >= 160 {
                                sounds[i].detail.as_str()
                            } else {
                                ""
                            })
                            .active(
                                self.plugin_play_selected_sound_id() == Some(sounds[i].id.as_str()),
                            )
                    },
                )
            }
            Page::PluginParameterPages | Page::PluginParameters | Page::PluginParameterValue => {
                let target = self
                    .parameter_target
                    .as_deref()
                    .or(self.active_plugin_instance_id.as_deref());
                self.small_controls(viewport, target.and_then(lookup))
            }
            _ => None,
        }
    }
}
