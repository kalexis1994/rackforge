//! A private menu exercises normal input and draft handling. Commands never
//! leave this preview. Its example browser is navigable with the same encoder.
use super::pattern::composer::Generator;
use super::{EffectPage, Row, SmallScreen, SoftKey, Viewport};
use crate::{
    Action, Input, Menu, MenuCommand, MidiOutputRoute, PERFORMANCE_SCHEMA_VERSION, Page,
    PerformanceDraft, RackDefinition, RackId, RackSlot, RackSlotId, VelocityCurve,
};

pub struct ComponentGallery {
    menu: Menu,
    pulse: usize,
    browsing: bool,
    selected: usize,
    pickup: super::pickup_example::PickupExample,
    pattern: super::PatternEditor,
    composition: Option<super::PatternEditor>,
    clips: super::clips::ClipDemo,
    effects: super::EffectsPanel,
    mixer: super::Mixer,
}

#[derive(Clone, Copy)]
enum Example {
    Studio,
    Envelope,
    Waveform,
    Name,
    Password,
    Pickup,
    Pattern(super::PatternLens),
    Composition(Generator),
    Effects(EffectPage),
    Clips,
    Mixer,
    Status(StatusExample),
    Velocity,
    Split,
    Slot(SlotField),
}

#[derive(Clone, Copy)]
enum StatusExample {
    Unsaved,
    Delete,
    Retry,
    Spinner,
}

/// Indices in the host's RACK_SLOT_EDITOR_ITEMS.
#[derive(Clone, Copy)]
enum SlotField {
    LowKey = 3,
    HighKey = 4,
    Level = 8,
    Pan = 9,
}

const EXAMPLES: [(&str, Example); 30] = [
    ("Studio", Example::Studio),
    ("Velocity", Example::Velocity),
    ("Low key", Example::Slot(SlotField::LowKey)),
    ("High key", Example::Slot(SlotField::HighKey)),
    ("Split key", Example::Split),
    ("Level", Example::Slot(SlotField::Level)),
    ("Pan", Example::Slot(SlotField::Pan)),
    ("Envelope", Example::Envelope),
    ("Waveform", Example::Waveform),
    ("Text", Example::Name),
    ("Password", Example::Password),
    ("Pickup", Example::Pickup),
    ("Unsaved", Example::Status(StatusExample::Unsaved)),
    ("Delete", Example::Status(StatusExample::Delete)),
    ("Error", Example::Status(StatusExample::Retry)),
    ("Steps", Example::Pattern(super::PatternLens::Steps)),
    ("Piano roll", Example::Pattern(super::PatternLens::Piano)),
    (
        "Note velocity",
        Example::Pattern(super::PatternLens::Velocity),
    ),
    (
        "Automation",
        Example::Pattern(super::PatternLens::Automation),
    ),
    ("Chord", Example::Composition(Generator::Chord)),
    ("Arpeggio", Example::Composition(Generator::Arpeggio)),
    ("Euclidean", Example::Composition(Generator::Euclidean)),
    ("Swing", Example::Composition(Generator::Swing)),
    ("Parametric EQ", Example::Effects(EffectPage::Equalizer)),
    ("Filter", Example::Effects(EffectPage::Filter)),
    ("Compressor", Example::Effects(EffectPage::Compressor)),
    ("Spectrum", Example::Effects(EffectPage::Spectrum)),
    ("Clips", Example::Clips),
    ("Mixer", Example::Mixer),
    ("Spinner", Example::Status(StatusExample::Spinner)),
];

const LEVELS: [f64; 4] = [-12.0, -2.0, -38.0, -24.0];
const OUTPUT: u32 = 5;

impl Default for ComponentGallery {
    fn default() -> Self {
        let mut menu = Menu::default();
        let schema =
            serde_json::from_str(include_str!("gallery.json")).expect("Built-in component schema");
        menu.sync_active_plugin("preview.studio", "preview.studio", "Studio", vec![], None);
        menu.sync_plugin_parameters(schema, [(OUTPUT, LEVELS[0])]);
        menu.shared_velocity_curve = VelocityCurve {
            low: 8,
            mid_input: 48,
            mid_output: 86,
            high: 123,
        };
        menu.midi_velocity_restore = Some(menu.shared_velocity_curve);
        menu.midi_velocity_point_index = 2;
        menu.performance_draft = Some(PerformanceDraft::Rack(example_rack()));
        menu.page = Page::PluginParameters;
        Self {
            menu,
            pulse: 0,
            browsing: false,
            selected: 0,
            pickup: Default::default(),
            pattern: super::PatternEditor::example(),
            composition: None,
            clips: Default::default(),
            effects: super::EffectsPanel::demo(),
            mixer: super::Mixer::demo(),
        }
    }
}

impl ComponentGallery {
    fn neighbors(&self) -> [Option<usize>; 2] {
        super::keys::ListNavigation::Bounded.neighbors(self.selected, EXAMPLES.len())
    }

    /// Advance only the gallery clock, before dispatching a gesture or rendering.
    pub fn advance_to(&mut self, elapsed: std::time::Duration) {
        self.clips.advance(elapsed);
        if !self.browsing && matches!(EXAMPLES[self.selected].1, Example::Effects(_)) {
            self.effects.sample_demo(elapsed.as_secs_f32());
        }
    }

    pub fn apply_input(&mut self, input: Input) {
        if input == Input::Button4Long {
            *self = Self::default();
            return;
        }
        if !self.browsing {
            match EXAMPLES[self.selected].1 {
                Example::Effects(_) => {
                    self.browsing = self.effects.apply_input(input);
                    return;
                }
                Example::Composition(_) => {
                    let editor = self.composition.as_mut().expect("Open composition");
                    self.browsing = editor.apply_input(input);
                    return;
                }
                Example::Pattern(_) => {
                    self.browsing = self.pattern.apply_input(input);
                    return;
                }
                Example::Clips => {
                    self.browsing = self.clips.apply_input(input);
                    return;
                }
                Example::Mixer => {
                    self.browsing = self.mixer.apply_input(input);
                    return;
                }
                Example::Status(_) => {
                    self.navigate_status(input);
                    return;
                }
                Example::Name | Example::Password => {
                    self.menu.apply_input(input);
                    self.menu.take_command();
                    self.browsing = !matches!(
                        self.menu.page,
                        Page::PluginPresetName | Page::SystemWifiPassword
                    );
                    if self.menu.page == Page::SystemWifiPassword
                        && !self.menu.wifi_password.is_editing()
                    {
                        self.menu.wifi_password.clear();
                        self.browsing = true;
                    }
                    return;
                }
                Example::Pickup => {
                    if let Some(action) = input.default_navigation() {
                        self.browsing = self.pickup.navigate(action);
                    }
                    return;
                }
                _ => {}
            }
        }
        let Some(action) = input.default_navigation() else {
            return;
        };
        if self.browsing {
            let [previous, next] = self.neighbors();
            match action {
                Action::Previous => self.selected = previous.unwrap_or(self.selected),
                Action::Next => self.selected = next.unwrap_or(self.selected),
                Action::Select => self.open_example(),
                Action::Back => *self = Self::default(),
            }
            return;
        }
        if input == Input::Button4
            && matches!(
                self.menu.page,
                Page::PluginParameters | Page::MidiVelocityPoints
            )
        {
            self.browsing = true;
            return;
        }
        self.menu.apply_input(input);
        if let Some(MenuCommand::TriggerPluginParameter { .. }) = self.menu.take_command() {
            self.pulse = (self.pulse + 1) % LEVELS.len();
            self.menu
                .complete_plugin_parameter_set(OUTPUT, LEVELS[self.pulse]);
        }
        // A completed rack edit normally returns to the slot editor.
        self.browsing = self.menu.page == Page::ConfigRackSlotEditor
            || (matches!(EXAMPLES[self.selected].1, Example::Waveform)
                && self.menu.page == Page::PluginParameters);
    }

    fn open_example(&mut self) {
        let menu = &mut self.menu;
        let example = EXAMPLES[self.selected].1;
        self.browsing = false;
        menu.keyboard_parts_editing = matches!(example, Example::Split);
        match example {
            Example::Studio | Example::Envelope | Example::Waveform => {
                menu.page = Page::PluginParameters;
                menu.plugin_parameter_page_index =
                    usize::from(matches!(example, Example::Envelope));
                menu.plugin_parameter_index = if matches!(example, Example::Waveform) {
                    3
                } else {
                    0
                };
                if matches!(example, Example::Waveform) {
                    menu.apply_input(Input::EncoderPress);
                }
            }
            Example::Name => {
                menu.page = Page::PluginPresetName;
                menu.plugin_preset_name = crate::plugin_preset_name_editor("NEON KEYS");
                menu.apply_input(Input::EncoderPress);
            }
            Example::Password => {
                menu.page = Page::SystemWifiPassword;
                menu.wifi_password.clear();
                menu.apply_input(Input::EncoderPress);
            }
            Example::Pickup => {
                self.pickup = Default::default();
            }
            Example::Composition(kind) => {
                self.composition = Some(super::PatternEditor::composition_example(kind))
            }
            Example::Effects(page) => self.effects.open(page),
            Example::Pattern(lens) => self.pattern.select_view(lens),
            Example::Clips | Example::Mixer => {}
            Example::Status(status) => match status {
                StatusExample::Unsaved => {
                    menu.performance_confirm = crate::performance_confirmation();
                    menu.page = Page::PerformanceUnsaved;
                }
                StatusExample::Delete => {
                    menu.performance_confirm = crate::delete_confirmation();
                    menu.page = Page::PerformanceDelete;
                }
                StatusExample::Retry | StatusExample::Spinner => {
                    menu.page = Page::SystemUpdate;
                    menu.software.phase = if matches!(status, StatusExample::Retry) {
                        crate::UpdatePhase::Failed
                    } else {
                        crate::UpdatePhase::Checking
                    };
                }
            },
            Example::Velocity => menu.page = Page::MidiVelocityPoints,
            Example::Slot(_) | Example::Split => {
                menu.performance_child_editor_index = match example {
                    Example::Slot(field) => field as usize,
                    _ => 1, // Split key in the keyboard part editor.
                };
                menu.page = Page::ConfigRackSlotEditor;
                menu.apply_input(Input::EncoderPress);
            }
        }
    }

    /// Exercise the host's choice navigation, but resolve the selection
    /// locally so neither the sample rack nor any real data can be deleted.
    fn navigate_status(&mut self, input: Input) {
        match input.default_navigation() {
            Some(Action::Back) => self.browsing = true,
            Some(Action::Select) => {
                let message = match (self.menu.page, self.menu.performance_confirm.selected()) {
                    (Page::SystemUpdate, _) => {
                        self.menu.software.phase = crate::UpdatePhase::Checking;
                        return;
                    }
                    (Page::PerformanceUnsaved, 0) => "CHANGES SAVED",
                    (Page::PerformanceUnsaved, _) => "CHANGES DISCARDED",
                    (Page::PerformanceDelete, 0) => "ITEM DELETED",
                    _ => {
                        self.browsing = true;
                        return;
                    }
                };
                self.menu.performance_result = Some((true, message.into()));
                self.menu.page = Page::PerformanceResult;
            }
            Some(Action::Previous | Action::Next) => self.menu.apply_input(input),
            None => {}
        }
    }

    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        if !self.browsing {
            if matches!(EXAMPLES[self.selected].1, Example::Effects(_)) {
                return self.effects.screen(viewport);
            }
            if matches!(EXAMPLES[self.selected].1, Example::Composition(_)) {
                return self
                    .composition
                    .as_ref()
                    .expect("Open composition")
                    .screen(viewport);
            }
            if matches!(EXAMPLES[self.selected].1, Example::Pattern(_)) {
                return self.pattern.screen(viewport);
            }
            if matches!(EXAMPLES[self.selected].1, Example::Clips) {
                return self
                    .clips
                    .cursor
                    .screen(viewport, self.clips.session.clone());
            }
            if matches!(EXAMPLES[self.selected].1, Example::Mixer) {
                return self.mixer.screen(viewport);
            }
            if matches!(EXAMPLES[self.selected].1, Example::Pickup) {
                return self.pickup.screen(viewport);
            }
            return self.menu.render_small_for(viewport);
        }
        let mut screen = viewport
            .list("COMPONENTS", self.selected, EXAMPLES.len(), |i| {
                let (name, example) = EXAMPLES[i];
                let value = match example {
                    Example::Effects(_) | Example::Composition(_) => String::new(),
                    Example::Pattern(_) => "16".into(),
                    Example::Clips => "8X4".into(),
                    Example::Mixer => "6 CH".into(),
                    Example::Studio => "6".into(),
                    Example::Envelope => "ADSR".into(),
                    Example::Waveform => "OSC".into(),
                    Example::Status(_)
                    | Example::Name
                    | Example::Password
                    | Example::Pickup
                    | Example::Velocity => "".into(),
                    Example::Split => crate::midi_note_name(self.menu.keyboard_split_key()),
                    Example::Slot(field) => self
                        .menu
                        .focused_rack_slot()
                        .map(|slot| self.menu.rack_slot_detail(slot, field as usize))
                        .unwrap_or_default(),
                };
                Row::new(name).value(value)
            })
            .expect("Gallery selection is always in range");
        screen.section = super::Section::Gallery;
        screen.keys = SoftKey::list(self.neighbors());
        screen.keys[3] = SoftKey::Reset;
        screen
    }
}

pub(super) fn example_rack() -> RackDefinition {
    RackDefinition {
        schema_version: PERFORMANCE_SCHEMA_VERSION,
        id: RackId::new("preview.rack").unwrap(),
        name: "Studio".into(),
        enabled: true,
        keyboard_parts: None,
        graph: None,
        slots: vec![RackSlot {
            id: RackSlotId::new("preview.keys").unwrap(),
            name: "Stage keys".into(),
            plugin_id: "preview.studio".into(),
            state: None,
            legacy_program_id: None,
            enabled: true,
            midi_input_channel: None,
            midi_note_low: 48,
            midi_note_high: 84,
            midi_transpose: 0,
            midi_output: MidiOutputRoute::None,
            audio_output_bus: "main".into(),
            level_per_mille: 740,
            pan_per_mille: -350,
        }],
    }
}

#[cfg(test)]
pub(super) fn example(label: &str) -> ComponentGallery {
    let mut gallery = ComponentGallery::default();
    gallery.apply_input(Input::Button4);
    for _ in 0..EXAMPLES.len() {
        let screen = gallery.screen(Viewport::LCD_128X64);
        let super::Body::List {
            rows,
            selected,
            first,
            ..
        } = screen.body
        else {
            panic!("Expected the example browser")
        };
        if rows[selected - first].label == label {
            gallery.apply_input(Input::EncoderPress);
            return gallery;
        }
        gallery.apply_input(Input::EncoderRight);
    }
    panic!("Missing example {label}");
}
