mod pads;
#[cfg(test)]
mod tests;
pub use pads::LivePads;

use super::keys::ListNavigation;
use super::{Body, Row, SmallScreen, SoftKey, Viewport};
use crate::{Action, Input, LiveLocation, Menu, Page};
use rackforge_performance_api::RackSlot;

fn count_label(count: usize, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "S" })
}

fn layers(slots: &[RackSlot]) -> String {
    let mut enabled = slots.iter().filter(|slot| slot.enabled);
    let Some(first) = enabled.next() else {
        return "NO LAYERS".into();
    };
    let count = 1 + enabled.count();
    if count == 1 && !first.name.trim().is_empty() {
        first.name.clone()
    } else {
        count_label(count, "LAYER")
    }
}

impl Menu {
    // Keep physical turns and arrows aligned with the disabled legends. The
    // three destination tiles still cycle, but a show has a definite end.
    pub(super) fn at_live_boundary(&self, input: Input) -> bool {
        let direction = match input.default_navigation() {
            Some(Action::Previous) => 0,
            Some(Action::Next) => 1,
            _ => return false,
        };
        let (index, count) = match self.page {
            Page::LiveRacks => (self.live_rack_index, self.live_racks().len()),
            Page::LiveSongs => (self.live_song_index, self.live_songs().len()),
            Page::LiveSongParts => (
                self.live_song_part_index,
                self.selected_live_song().map_or(0, |song| song.parts.len()),
            ),
            Page::LiveSetlists => (self.live_setlist_index, self.live_setlists().len()),
            Page::LiveSetlistEntries => (
                self.live_setlist_entry_index,
                self.selected_setlist_parts().len(),
            ),
            _ => return false,
        };
        ListNavigation::Bounded.neighbors(index, count)[direction].is_none()
    }

    fn project_live<T>(
        &self,
        project: impl FnOnce(&str, usize, usize, &dyn Fn(usize) -> Row) -> Option<T>,
    ) -> Option<T> {
        let active = self.live_performance.active.as_ref();
        match self.page {
            Page::LiveRacks => {
                let racks = self.live_racks();
                project("RACKS", self.live_rack_index, racks.len(), &|i| {
                    Row::new(&racks[i].name)
                        .value(layers(&racks[i].slots))
                        .active(self.live_performance.active_rack_id.as_ref() == Some(&racks[i].id))
                })
            }
            Page::LiveSongs => {
                let songs = self.live_songs();
                project("SONGS", self.live_song_index, songs.len(), &|i| {
                    Row::new(&songs[i].name).value(count_label(songs[i].parts.len(),"PART"))
                    .active(matches!(active, Some(LiveLocation::Song{song_id,..}) if song_id==&songs[i].id))
                })
            }
            Page::LiveSetlists => {
                let lists = self.live_setlists();
                project("SETLISTS", self.live_setlist_index, lists.len(), &|i| {
                    Row::new(&lists[i].name).value(count_label(lists[i].entries.len(),"SONG"))
                    .active(matches!(active, Some(LiveLocation::Setlist{setlist_id,..}) if setlist_id==&lists[i].id))
                })
            }

            Page::LiveSongParts => {
                let song = self.selected_live_song()?;
                project(
                    &song.name,
                    self.live_song_part_index,
                    song.parts.len(),
                    &|i| {
                        let part = &song.parts[i];
                        let rack = self
                            .performance_library
                            .rack(&part.rack_id)
                            .map_or("MISSING RACK", |rack| rack.name.as_str());
                        let playing = matches!(active, Some(LiveLocation::Song {song_id, part_id})
                        if song_id == &song.id && part_id == &part.id);
                        let detail = part
                            .content
                            .as_ref()
                            .map_or_else(|| rack.to_owned(), |graph| layers(&graph.slots));
                        Row::new(&part.name).value(detail).active(playing)
                    },
                )
            }
            Page::LiveSetlistEntries => {
                let setlist = self.live_setlists().get(self.live_setlist_index).copied()?;
                let parts = self.selected_setlist_parts();
                project(
                    &setlist.name,
                    self.live_setlist_entry_index,
                    parts.len(),
                    &|i| {
                        let (entry, song, part) = parts[i];
                        let playing = matches!(active, Some(LiveLocation::Setlist {setlist_id,entry_id,part_id})
                        if setlist_id == &setlist.id && entry_id == &entry.id && part_id == &part.id);
                        Row::new(&song.name).value(&part.name).active(playing)
                    },
                )
            }
            _ => None,
        }
    }

    pub(super) fn small_live(&self, viewport: Viewport) -> Option<SmallScreen> {
        let screen =
            self.project_live(|title, index, total, row| viewport.list(title, index, total, row));
        let mut screen = screen.unwrap_or_else(|| {
            let (title, empty) = match self.page {
                Page::LiveRacks => ("RACKS", "NO RACKS"),
                Page::LiveSongs => ("SONGS", "NO SONGS"),
                Page::LiveSetlists => ("SETLISTS", "NO SETLISTS"),
                _ => ("LIVE", "NO PARTS"),
            };
            SmallScreen {
                viewport,
                section: super::Section::Live,
                stage: None,
                feedback: None,
                title: title.into(),
                body: Body::Message {
                    first: empty.into(),
                    second: "".into(),
                },
                keys: [
                    SoftKey::Unavailable,
                    SoftKey::DisabledUp,
                    SoftKey::DisabledDown,
                    SoftKey::Back,
                ],
            }
        });
        if let Body::List {
            selected, total, ..
        } = &screen.body
        {
            screen.keys = SoftKey::list(ListNavigation::Bounded.neighbors(*selected, *total));
        }
        if matches!(
            self.page,
            Page::LiveRacks | Page::LiveSongParts | Page::LiveSetlistEntries
        ) && screen.keys[0].enabled()
        {
            screen.keys[0] = SoftKey::Launch;
        }
        Some(screen)
    }
}
