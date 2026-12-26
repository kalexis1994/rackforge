//! Controller banks are windows onto the same ordered cues as the display.
use super::*;

pub struct LivePads {
    pub first: usize,
    pub selected: usize,
    pub total: usize,
    pub rows: Vec<Row>,
}

impl Menu {
    pub fn live_pads(&self, width: usize) -> Option<LivePads> {
        self.project_live(|_, index, total, row| {
            if width == 0 || index >= total {
                return None;
            }
            let first = index / width * width;
            Some(LivePads {
                first,
                selected: index - first,
                total,
                rows: (first..total.min(first.saturating_add(width)))
                    .map(row)
                    .collect(),
            })
        })
    }

    /// Pad indices start at zero. Bank advances to the first cue of the next group.
    pub fn preview_live_pad(&mut self, width: usize, pad: Option<usize>) {
        let Some(bank) = self.live_pads(width) else {
            return;
        };
        let index = match pad {
            Some(p) if p < bank.rows.len() => bank.first + p,
            Some(_) => return,
            None if bank.first + bank.rows.len() == bank.total => 0,
            None => bank.first + width,
        };
        match self.page {
            Page::LiveRacks => self.live_rack_index = index,
            Page::LiveSongs => self.live_song_index = index,
            Page::LiveSetlists => self.live_setlist_index = index,
            Page::LiveSongParts => self.live_song_part_index = index,
            Page::LiveSetlistEntries => self.live_setlist_entry_index = index,
            _ => {}
        }
    }
}

impl LivePads {
    pub fn help(&self, viewport: Viewport, cursor: usize) -> Option<SmallScreen> {
        let title = format!("PADS {}-{}", self.first + 1, self.first + self.rows.len());
        let mut screen = viewport.list(title, cursor, self.rows.len(), |i| {
            let row = &self.rows[i];
            Row::new(format!("{} {}", i + 1, row.label))
                .value(&row.value)
                .active(row.active)
        })?;
        screen.keys[0] = SoftKey::Unavailable;
        screen.keys[3] = SoftKey::Unavailable;
        Some(screen)
    }
}
