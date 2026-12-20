//! A private menu exercises normal input and draft handling. Commands never
//! leave this preview. Its example browser is navigable with the same encoder.
use super::{Row, SmallScreen, SoftKey, Viewport};
use crate::{
    Action, Input, Menu, MenuCommand, MidiOutputRoute, PERFORMANCE_SCHEMA_VERSION, Page,
    PerformanceDraft, RackDefinition, RackId, RackSlot, RackSlotId, VelocityCurve, move_wrapped,
};

pub struct ComponentGallery {
    menu: Menu,
    pulse: usize,
    browsing: bool,
    selected: usize,
}

#[derive(Clone, Copy)]
enum Example {
    Studio,
    Velocity,
    Split,
    Slot(SlotField),
}

/// Indices in the host's RACK_SLOT_EDITOR_ITEMS.
#[derive(Clone, Copy)]
enum SlotField {
    LowKey = 3,
    HighKey = 4,
    Level = 8,
    Pan = 9,
}

const EXAMPLES: [(&str, Example); 7] = [
    ("Studio", Example::Studio),
    ("Velocity", Example::Velocity),
    ("Low key", Example::Slot(SlotField::LowKey)),
    ("High key", Example::Slot(SlotField::HighKey)),
    ("Split key", Example::Split),
    ("Level", Example::Slot(SlotField::Level)),
    ("Pan", Example::Slot(SlotField::Pan)),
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
        }
    }
}

impl ComponentGallery {
    pub fn apply_input(&mut self, input: Input) {
        if input == Input::Button4Long {
            *self = Self::default();
            return;
        }
        let Some(action) = input.default_navigation() else {
            return;
        };
        if self.browsing {
            match action {
                Action::Previous => move_wrapped(&mut self.selected, EXAMPLES.len(), -1),
                Action::Next => move_wrapped(&mut self.selected, EXAMPLES.len(), 1),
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
        self.browsing = self.menu.page == Page::ConfigRackSlotEditor;
    }

    fn open_example(&mut self) {
        let menu = &mut self.menu;
        let example = EXAMPLES[self.selected].1;
        self.browsing = false;
        menu.keyboard_parts_editing = matches!(example, Example::Split);
        match example {
            Example::Studio => menu.page = Page::PluginParameters,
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

    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        if !self.browsing {
            return self.menu.render_small_for(viewport);
        }
        let mut screen = viewport
            .list("COMPONENTS", self.selected, EXAMPLES.len(), |i| {
                let (name, example) = EXAMPLES[i];
                let value = match example {
                    Example::Studio => "6".into(),
                    Example::Velocity => "".into(),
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
        screen.keys[3] = SoftKey::Reset;
        screen
    }
}

fn example_rack() -> RackDefinition {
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
