use super::{Row, SmallScreen, Viewport};
use crate::{LiveLocation, Menu, Page};

impl Menu {
    pub(super) fn small_live(&self, viewport: Viewport) -> Option<SmallScreen> {
        let active = self.live_performance.active.as_ref();
        match self.page {
            Page::LiveRacks => {
                let racks = self.live_racks();
                viewport.list("RACKS", self.live_rack_index, racks.len(), |i| {
                    Row::new(&racks[i].name)
                        .active(self.live_performance.active_rack_id.as_ref() == Some(&racks[i].id))
                })
            }
            Page::LiveSongs => {
                let songs = self.live_songs();
                viewport.list("SONGS", self.live_song_index, songs.len(), |i| {
                    Row::new(&songs[i].name).value(songs[i].parts.len().to_string())
                })
            }
            Page::LiveSetlists => {
                let lists = self.live_setlists();
                viewport.list("SETLISTS", self.live_setlist_index, lists.len(), |i| {
                    Row::new(&lists[i].name).value(lists[i].entries.len().to_string())
                })
            }

            Page::LiveSongParts => {
                let song = self.selected_live_song()?;
                viewport.list(
                    &song.name,
                    self.live_song_part_index,
                    song.parts.len(),
                    |i| {
                        let part = &song.parts[i];
                        let rack = self
                            .performance_library
                            .rack(&part.rack_id)
                            .map_or("MISSING RACK", |rack| rack.name.as_str());
                        let playing = matches!(active, Some(LiveLocation::Song {song_id, part_id})
                        if song_id == &song.id && part_id == &part.id);
                        Row::new(&part.name).value(rack).active(playing)
                    },
                )
            }
            Page::LiveSetlistEntries => {
                let setlist = self.live_setlists().get(self.live_setlist_index).copied()?;
                let parts = self.selected_setlist_parts();
                viewport.list(&setlist.name, self.live_setlist_entry_index, parts.len(), |i| {
                    let (entry, song, part) = parts[i];
                    let playing = matches!(active, Some(LiveLocation::Setlist {setlist_id,entry_id,part_id})
                        if setlist_id == &setlist.id && entry_id == &entry.id && part_id == &part.id);
                    Row::new(&song.name).value(&part.name).active(playing)
                })
            }
            _ => None,
        }
    }
}
