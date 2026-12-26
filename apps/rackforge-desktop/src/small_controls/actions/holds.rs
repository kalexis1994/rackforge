//! Only a confirmed press can own a gate. A held snapshot can keep it open,
//! but cannot start it again after a layer, instance or connection change.
use super::{Arc, DesktopApp, InstanceId, SurfaceProfile};

struct HeldAction {
    source: Arc<SurfaceProfile>,
    instance: InstanceId,
    slot: u8,
    index: u32,
}

#[derive(Default)]
pub(crate) struct HeldActions(Vec<HeldAction>);

impl HeldActions {
    pub(super) fn press(
        &mut self,
        source: &Arc<SurfaceProfile>,
        instance: &InstanceId,
        slot: u8,
        index: u32,
    ) {
        if self
            .0
            .iter()
            .any(|held| held.instance == *instance && held.index == index)
        {
            return;
        }
        self.0.push(HeldAction {
            source: source.clone(),
            instance: instance.clone(),
            slot,
            index,
        });
    }

    fn released(
        &mut self,
        source: &Arc<SurfaceProfile>,
        down: u32,
    ) -> impl Iterator<Item = HeldAction> {
        self.0.extract_if(.., move |held| {
            Arc::ptr_eq(&held.source, source) && down & (1 << (held.slot - 1)) == 0
        })
    }
}

impl DesktopApp {
    pub(crate) fn release_action_holds(&mut self, source: &Arc<SurfaceProfile>, down: u32) {
        for held in self.small_surfaces.holds.released(source, down) {
            // Focus may already have moved. Release the original voice by ID.
            let Some(audio) = &self.audio else { continue };
            let instance = held.instance.as_str();
            match audio.set_plugin_parameter(instance, held.index, 0.) {
                Ok(value) => {
                    self.menu
                        .sync_instance_parameter(instance, held.index, value);
                    self.live_state_dirty = Some(std::time::Instant::now());
                }
                Err(error) => self.status = format!("Could not release held action: {error}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::small_controls::tests::example_surface;

    #[test]
    fn holds_belong_to_the_original_connection_and_release_once() {
        let mut holds = HeldActions::default();
        let first = Arc::new(example_surface("test.keys", None));
        let second = Arc::new((*first).clone());
        let id = InstanceId::new("desktop.voice").unwrap();
        holds.press(&first, &id, 7, 48);
        holds.press(&first, &id, 7, 48);
        assert_eq!(holds.released(&second, 0).count(), 0);
        assert_eq!(holds.released(&first, 1 << 6).count(), 0);
        let released: Vec<_> = holds.released(&first, 0).collect();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].instance, id);
        assert_eq!(released[0].index, 48);
        assert_eq!(holds.released(&first, 0).count(), 0);
    }
}
