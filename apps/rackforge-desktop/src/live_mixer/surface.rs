//! Temporary surface edits share the meter and mute/solo state of the LIVE mixer.
use super::LiveMixer;
use rackforge_controller_api::small::LiveLayout;
use rackforge_midi_api::MidiSourceKey;
use rackforge_surface_runtime::small::ControlFeedback;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MixTarget {
    Level(usize),
    Pan(usize),
}
impl MixTarget {
    pub(crate) fn resolve(layout: &LiveLayout, cc: u8, alternate: bool) -> Option<Self> {
        let position = |group: &[u8]| {
            group
                .iter()
                .position(|&v| v == cc)
                .map(|i| i + usize::from(alternate) * group.len())
        };
        position(&layout.levels)
            .map(Self::Level)
            .or_else(|| position(&layout.pans).map(Self::Pan))
    }
    fn index(self) -> usize {
        match self {
            Self::Level(i) | Self::Pan(i) => i,
        }
    }
}

#[derive(Default)]
pub(super) struct Pickup(BTreeMap<(MidiSourceKey, usize), u16>);

fn caught(previous: Option<u16>, current: u16, target: u16) -> bool {
    current.abs_diff(target) <= 4
        || previous.is_some_and(|last| (last.min(current)..=last.max(current)).contains(&target))
}

impl LiveMixer {
    pub(crate) fn release_faders(&mut self, key: MidiSourceKey) {
        self.pickup.0.retain(|(id, _), _| *id != key);
    }

    pub(crate) fn binding(&self, target: MixTarget) -> Option<(String, String)> {
        let channel = self.mixer.channels().get(target.index())?;
        let label = if matches!(target, MixTarget::Pan(_)) {
            "Pan"
        } else {
            "Vol"
        };
        Some((
            format!("{} {}", label, target.index() + 1),
            channel.name().to_owned(),
        ))
    }

    pub(crate) fn adjust(
        &mut self,
        key: MidiSourceKey,
        target: MixTarget,
        value: u8,
        delta: i32,
    ) -> Option<(String, ControlFeedback)> {
        let i = target.index();
        let channel = self.mixer.channels_mut().get_mut(i)?;
        let mut waiting = None;
        match target {
            MixTarget::Level(_) => {
                let physical = ((u32::from(value) * 1000 + 63) / 127) as u16;
                let last = self.pickup.0.insert((key, i), physical);
                if caught(last, physical, channel.level()) {
                    channel.set_level(physical);
                } else {
                    waiting = Some(physical);
                }
            }
            MixTarget::Pan(_) => channel.move_pan(delta * 20),
        }
        if waiting.is_none() {
            let (level, pan) = channel.output();
            self.sends[i].set_mix(level, pan);
        }
        Some((
            channel.name().to_owned(),
            channel.mix_feedback(matches!(target, MixTarget::Pan(_)), waiting),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_move_waits_for_crossing_and_tracks_in_both_directions() {
        assert!(!caught(None, 800, 500));
        assert!(!caught(Some(800), 650, 500));
        assert!(caught(Some(650), 430, 500));
        assert!(caught(Some(430), 800, 430));
        assert!(caught(Some(430), 800, 700));
        assert!(caught(None, 504, 500));
    }
}
