//! The session confirms what is on stage. A menu cursor can be somewhere else.
use super::Viewport;
use rackforge_performance_api::{LiveLocation, PerformanceLibrary};
use rackforge_session_api::{InstanceId, SessionState, SurfaceMode};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageHeader {
    Idle,
    Live {
        name: Option<String>,
    },
    Play {
        plugin: String,
        short_name: String,
        sound: Option<String>,
    },
}

impl StageHeader {
    pub fn from_session<'a>(
        session: &SessionState,
        library: &PerformanceLibrary,
        preset_for: impl FnOnce(&InstanceId) -> Option<&'a str>,
    ) -> Self {
        match session.active_mode {
            SurfaceMode::Idle => Self::Idle,
            SurfaceMode::Live => {
                let name = session
                    .live
                    .active
                    .as_ref()
                    .and_then(|location| live_name(library, location))
                    .or_else(|| {
                        session
                            .live
                            .active_rack_id
                            .as_ref()
                            .and_then(|id| library.rack(id))
                            .map(|rack| rack.name.clone())
                    });
                Self::Live { name }
            }
            SurfaceMode::Play => {
                let Some(instance) = session.active_instance() else {
                    return Self::Play {
                        plugin: "NO PLUGIN".into(),
                        short_name: String::new(),
                        sound: None,
                    };
                };
                let selected = instance.selected_sound_id.as_deref();
                let preview = session.program_draft.as_ref().filter(|draft| {
                    draft.instance_id == instance.instance_id
                        && session.audition.as_ref().is_some_and(|lease| {
                            lease.instance_id == instance.instance_id
                                && (selected == lease.previous_sound_id.as_deref()
                                    || selected == Some(draft.preview_sound_id.as_str()))
                        })
                });
                let sound = preview
                    .map(|draft| draft.name.as_str())
                    .or_else(|| preset_for(&instance.instance_id))
                    .or_else(|| {
                        instance
                            .sounds
                            .iter()
                            .find(|item| Some(item.id.as_str()) == selected)
                            .map(|item| item.name.as_str())
                    });
                Self::Play {
                    plugin: instance.plugin_name.clone(),
                    short_name: instance.plugin_short_name.clone(),
                    sound: sound.map(str::to_owned),
                }
            }
        }
    }

    pub(super) fn description(&self) -> String {
        match self {
            Self::Idle => "IDLE".into(),
            Self::Live { name } => format!("LIVE  {}", name.as_deref().unwrap_or("NO RACK")),
            Self::Play { plugin, sound, .. } => match sound {
                Some(sound) => format!("PLAY  {plugin}  {sound}"),
                None => format!("PLAY  {plugin}"),
            },
        }
    }

    pub fn sample(self, viewport: Viewport, elapsed: std::time::Duration) -> StageStrip {
        let grid = viewport.layout();
        let split = context_width(grid.width);
        let available = grid.width - split - STATUS_PADDING;
        let mut label = self.label(available);
        let travel = if viewport.spacious() {
            label = label.replace('|', " · ");
            super::pixels::status_travel(&grid, split, &label)
        } else {
            (label.chars().count() * 6).saturating_sub(available + 1)
        };
        StageStrip {
            source: self,
            label,
            travel,
            offset: bounce(travel, elapsed),
        }
    }

    pub(super) fn label(&self, available: usize) -> String {
        match self {
            Self::Idle => "IDLE".into(),
            Self::Live { name } => name.as_deref().unwrap_or("NO RACK").to_owned(),
            Self::Play {
                plugin,
                short_name,
                sound,
            } => {
                let name = if plugin.chars().count() * 6 > available + 1
                    && !short_name.trim().is_empty()
                    && short_name.chars().count() < plugin.chars().count()
                {
                    short_name
                } else {
                    plugin
                };
                match sound.as_deref().filter(|s| !s.is_empty()) {
                    Some(program) => format!("{name}|{program}"),
                    None => name.clone(),
                }
            }
        }
    }
}

/// Equality depends on the visible offset, not the display clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageStrip {
    pub source: StageHeader,
    pub(super) label: String,
    pub(super) travel: usize,
    pub(super) offset: usize,
}

pub(super) const STATUS_PADDING: usize = 16;

pub(super) fn context_width(width: usize) -> usize {
    width * 42 / 100
}

fn bounce(overflow: usize, elapsed: std::time::Duration) -> usize {
    if overflow == 0 {
        return 0;
    }
    // A pause at either edge and 20 logical pixels per second between them.
    const PAUSE: u128 = 1200;
    const PIXEL: u128 = 50;
    let half = PAUSE + overflow as u128 * PIXEL;
    let tick = elapsed.as_millis() % (2 * half);
    let offset = ((tick % half).saturating_sub(PAUSE) / PIXEL) as usize;
    if tick < half {
        offset
    } else {
        overflow - offset
    }
}

fn live_name(library: &PerformanceLibrary, location: &LiveLocation) -> Option<String> {
    let (song_id, part_id) = match location {
        LiveLocation::Rack { rack_id } => return Some(library.rack(rack_id)?.name.clone()),
        LiveLocation::Song { song_id, part_id } => (song_id, part_id),
        LiveLocation::Setlist {
            setlist_id,
            entry_id,
            part_id,
        } => {
            let entry = library
                .setlist(setlist_id)?
                .entries
                .iter()
                .find(|entry| &entry.id == entry_id)?;
            (&entry.song_id, part_id)
        }
    };
    let song = library.song(song_id)?;
    let part = song.parts.iter().find(|part| &part.id == part_id);
    Some(match part {
        Some(part) if part.name != song.name => format!("{} / {}", song.name, part.name),
        _ => song.name.clone(),
    })
}
