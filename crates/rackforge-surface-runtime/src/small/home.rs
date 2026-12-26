//! The host owns selection and activation. The display only chooses the layout.
use super::{Body, SmallScreen, SoftKey, Viewport};
use crate::HOME_ITEMS;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeItem {
    Live,
    Play,
    Settings,
}

impl HomeItem {
    pub(super) const ALL: [Self; HOME_ITEMS.len()] = [Self::Live, Self::Play, Self::Settings];

    pub fn label(self) -> &'static str {
        HOME_ITEMS[self as usize]
    }
}

impl Viewport {
    pub(super) fn stacked_home(self) -> bool {
        let grid = self.layout();
        grid.body >= 90 && grid.body > grid.width
    }

    pub(super) fn home(self, selected: usize) -> Option<SmallScreen> {
        Some(SmallScreen {
            viewport: self,
            title: "RACKFORGE".into(),
            section: super::Section::Home,
            stage: None,
            feedback: None,
            body: Body::Home(*HomeItem::ALL.get(selected)?),
            keys: if self.stacked_home() {
                SoftKey::BROWSE_LIST
            } else {
                SoftKey::BROWSE
            },
        })
    }
}
