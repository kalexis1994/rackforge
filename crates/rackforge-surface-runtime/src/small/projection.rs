use super::{Body, Row, SmallScreen, Viewport};
use crate::{
    AUDIO_ITEMS, CONFIG_DETAILS, CONFIG_ITEMS, HOME_ITEMS, LIVE_DETAILS, LIVE_ITEMS, MIDI_DETAILS,
    MIDI_ITEMS, Menu, Page,
};

impl Menu {
    pub fn render_small(&self) -> SmallScreen {
        self.render_small_for(Viewport::KEYLAB)
    }
    pub fn render_small_for(&self, viewport: Viewport) -> SmallScreen {
        let mut screen = self.small_page(viewport).unwrap_or_else(|| {
            // Preserve the original handling of busy states, confirmations,
            // empty collections and less common settings.
            let screen = self.render();
            SmallScreen {
                section: Default::default(),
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
                keys: if self.is_plugin_loading() {
                    [super::SoftKey::Unavailable; 4]
                } else {
                    super::SoftKey::BROWSE
                },
            }
        });
        screen.section = super::Section::for_page(self.page);
        screen
    }

    fn small_page(&self, viewport: Viewport) -> Option<SmallScreen> {
        if self.is_plugin_loading() {
            return None;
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
            Page::Home => viewport.labels("RACKFORGE", self.home_index, &HOME_ITEMS),
            Page::Live => {
                viewport.menu_with_details("LIVE", self.live_index, &LIVE_ITEMS, &LIVE_DETAILS)
            }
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
            Page::Play => {
                viewport.list("PLAY", self.play_index, self.play_plugins.len() + 1, |i| {
                    self.play_plugins.get(i).map_or_else(
                        || Row::new("EFFECTS").value(self.play_chain.len().to_string()),
                        |plugin| {
                            Row::new(&plugin.full_name).active(
                                self.active_plugin_instance_id.as_ref()
                                    == Some(&plugin.instance_id),
                            )
                        },
                    )
                })
            }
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
                viewport.list("BANKS", self.plugin_program_bank_index, banks.len(), |i| {
                    let bank = banks[i];
                    Row::new(if bank.is_empty() { "PROGRAMS" } else { bank }).value(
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
                self.small_controls(viewport)
            }
            _ => None,
        }
    }
}
