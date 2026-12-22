//! A display request samples only the live parameters declared by this instrument.
//! The audio thread publishes after rendering, without queueing work or waiting.
use rackforge_plugin_api::ParameterSchema;
use rackforge_surface_runtime::small::PluginInterface;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Clone, Default)]
pub(crate) struct ParameterReadback(Option<Arc<ReadbackSlots>>);

struct ReadbackSlots {
    requested: AtomicBool,
    values: Vec<(u32, AtomicU64)>,
}

const EMPTY: u64 = f64::NAN.to_bits();

impl ParameterReadback {
    pub fn new(interface: Option<&PluginInterface>, schema: &ParameterSchema) -> Self {
        let indices = interface
            .into_iter()
            .flat_map(PluginInterface::live_parameters)
            .filter_map(|id| {
                schema
                    .parameters
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.index)
            });
        Self::from_indices(indices)
    }

    fn from_indices(indices: impl Iterator<Item = u32>) -> Self {
        let values: Vec<_> = indices
            .map(|index| (index, AtomicU64::new(EMPTY)))
            .collect();
        Self((!values.is_empty()).then(|| {
            Arc::new(ReadbackSlots {
                requested: AtomicBool::new(false),
                values,
            })
        }))
    }

    pub fn publish_requested(&self, mut read: impl FnMut(u32) -> Option<f64>) {
        let Some(slots) = &self.0 else { return };
        if slots.requested.swap(false, Ordering::Acquire) {
            for (index, slot) in &slots.values {
                if let Some(value) = read(*index).filter(|v| v.is_finite()) {
                    slot.store(value.to_bits(), Ordering::Release);
                }
            }
        }
    }

    fn take_and_request(&self, mut accept: impl FnMut(u32, f64)) {
        let Some(slots) = &self.0 else { return };
        for (index, slot) in &slots.values {
            let value = f64::from_bits(slot.swap(EMPTY, Ordering::Acquire));
            if value.is_finite() {
                accept(*index, value);
            }
        }
        slots.requested.store(true, Ordering::Release);
    }
}

impl super::DesktopApp {
    pub(super) fn refresh_small_readback(&mut self) {
        let Ok(session) = self.session.read() else {
            return;
        };
        let Some(id) = &session.active_instance_id else {
            return;
        };
        let Some(plugin) = self.plugins.iter().find(|p| p.instance_id == id.as_str()) else {
            return;
        };
        plugin.small_readback.take_and_request(|index, value| {
            self.menu.sync_instance_parameter(id.as_str(), index, value);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readback_is_demand_driven_and_never_replays_a_consumed_value() {
        let display = ParameterReadback::from_indices([16].into_iter());
        let audio = display.clone();
        audio.publish_requested(|_| panic!("no display yet"));
        display.take_and_request(|_, _| panic!("no sample yet"));
        display.take_and_request(|_, _| panic!("coalesced request"));
        audio.publish_requested(|index| {
            assert_eq!(index, 16);
            Some(3.0)
        });
        audio.publish_requested(|_| panic!("already sampled"));
        let mut changes = Vec::new();
        display.take_and_request(|i, v| changes.push((i, v)));
        audio.publish_requested(|_| Some(f64::NAN));
        display.take_and_request(|_, _| panic!("stale or invalid sample"));
        assert_eq!(changes, [(16, 3.0)]);
    }
}
