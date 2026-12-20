//! An independent menu exercises the same input path as a plugin. It has
//! no host channel, audio resources or hardware access.
use super::{SmallScreen, SoftKey, Viewport};
use crate::{Input, Menu, MenuCommand, Page};

pub struct ComponentGallery {
    menu: Menu,
    pulse: usize,
}

const LEVELS: [f64; 4] = [-12.0, -2.0, -38.0, -24.0];
const OUTPUT: u32 = 5;

impl Default for ComponentGallery {
    fn default() -> Self {
        let mut menu = Menu::default();
        let schema =
            serde_json::from_str(include_str!("gallery.json")).expect("Built-in component schema");
        menu.sync_active_plugin("preview.studio", "preview.studio", "Studio", vec![], None);
        menu.sync_plugin_parameters(schema, [(OUTPUT, LEVELS[0])]);
        menu.page = Page::PluginParameters;
        Self { menu, pulse: 0 }
    }
}

impl ComponentGallery {
    pub fn apply_input(&mut self, input: Input) {
        if input == Input::Button4Long
            || (input == Input::Button4 && self.menu.page == Page::PluginParameters)
        {
            *self = Self::default();
            return;
        }
        if !matches!(
            input,
            Input::EncoderLeft
                | Input::EncoderRight
                | Input::EncoderPress
                | Input::Button1
                | Input::Button2
                | Input::Button3
                | Input::Button4
        ) {
            return;
        }
        self.menu.apply_input(input);
        if let Some(MenuCommand::TriggerPluginParameter { .. }) = self.menu.take_command() {
            self.pulse = (self.pulse + 1) % LEVELS.len();
            self.menu
                .complete_plugin_parameter_set(OUTPUT, LEVELS[self.pulse]);
        }
    }

    pub fn screen(&self, viewport: Viewport) -> SmallScreen {
        let mut screen = self.menu.render_small_for(viewport);
        if self.menu.page == Page::PluginParameters {
            screen.keys[3] = SoftKey::Reset;
        }
        screen
    }
}
