//! A read-only snapshot of the existing character editors. Passwords never
//! enter the text buffer, accessibility strings or diagnostic formatting.
use super::{Body, SmallScreen, SoftKey, Viewport};
use crate::{Menu, Page, SecretEditor, TextEditor};
use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct TextField {
    pub(super) name: Option<String>,
    pub(super) length: usize,
    pub(super) limit: usize,
    pub(super) cursor: Option<usize>,
    pub(super) glyph: Option<u8>,
    pub(super) neighbors: Option<[u8; 4]>,
}

impl fmt::Debug for TextField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("TextField")
            .field(&self.description())
            .finish()
    }
}

impl TextField {
    fn name(editor: &TextEditor) -> Self {
        Self {
            name: Some(editor.value().to_owned()),
            length: editor.value().len(),
            limit: editor.maximum_length(),
            cursor: editor.is_editing().then(|| editor.cursor()),
            glyph: Some(editor.glyph_at_offset(0)),
            neighbors: Some([-2, -1, 1, 2].map(|offset| editor.glyph_at_offset(offset))),
        }
    }

    fn password(editor: &SecretEditor) -> Self {
        let active = editor.active_cursor();
        let (_, length, glyph) = active.unwrap_or_default();
        Self {
            name: None,
            length,
            limit: editor.maximum_length(),
            cursor: active.map(|(index, ..)| index),
            glyph: active.map(|_| glyph),
            neighbors: None,
        }
    }

    pub(super) fn description(&self) -> String {
        let label = self.name.as_deref().unwrap_or("Masked password");
        match self.cursor {
            Some(index) => format!(
                "{label}  character {} of {}  length {}",
                index + 1,
                self.limit,
                self.length
            ),
            None => format!("{label}  press to edit"),
        }
    }
}

impl SmallScreen {
    /// Hosts may hide the active character after a short inactivity interval.
    pub fn mask_password_cursor(&mut self) {
        if let Body::Text(field) = &mut self.body
            && field.name.is_none()
        {
            field.glyph = None;
        }
    }
}

impl Menu {
    pub fn editing_password(&self) -> bool {
        self.page == Page::SystemWifiPassword && self.wifi_password.is_editing()
    }

    pub(super) fn small_text_field(&self, viewport: Viewport) -> Option<SmallScreen> {
        let (title, field) = match self.page {
            Page::ConfigRackName => ("Rack name", TextField::name(&self.performance_name)),
            Page::ConfigSongName => ("Song name", TextField::name(&self.performance_name)),
            Page::ConfigSetlistName => ("Setlist name", TextField::name(&self.performance_name)),
            Page::ConfigRackSlotName => {
                ("Slot name", TextField::name(&self.performance_child_name))
            }
            Page::ConfigSongPartName => {
                ("Part name", TextField::name(&self.performance_child_name))
            }
            Page::PluginName => ("Program name", TextField::name(&self.program_name)),
            Page::PluginPresetName => ("Preset name", TextField::name(&self.plugin_preset_name)),
            Page::SystemWifiPassword => ("Password", TextField::password(&self.wifi_password)),
            _ => return None,
        };
        let keys = if field.cursor.is_some() {
            [
                SoftKey::Done,
                SoftKey::Previous,
                SoftKey::Next,
                SoftKey::Undo,
            ]
        } else {
            [
                SoftKey::Edit,
                SoftKey::Unavailable,
                SoftKey::Unavailable,
                SoftKey::Back,
            ]
        };
        Some(SmallScreen {
            viewport,
            title: title.into(),
            section: Default::default(),
            stage: None,
            feedback: None,
            keys,
            body: Body::Text(field),
        })
    }
}
