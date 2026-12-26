//! Publish the session and mixer only after the block boundary confirms the rack.
use super::*;
mod edits;
use rackforge_core::sequencer::PartActivation;
use rackforge_performance_api::{LiveLocation, PerformanceLibrary, RackDefinition};

struct PreparedRack {
    #[cfg(desktop_host)]
    engine: rackforge_core::rack_voice::RackEngine<'static>,
    #[cfg(desktop_host)]
    slots: Vec<(String, &'static LoadedPlugin)>,
    #[cfg(desktop_host)]
    mixer: Option<live_mixer::LiveMixer>,
}

impl DesktopApp {
    pub(super) fn activate_live_target(
        &mut self,
        location: LiveLocation,
        command: Option<CommandRef>,
    ) -> Result<Vec<EventEnvelope>, String> {
        let library = self.performance_repository.library();
        let rack = library
            .resolve_playable(&location)
            .map_err(|e| e.to_string())?;
        let (part, warnings) = library
            .resolve_part(&location)
            .map(|part| PartActivation::prepare(part, &library.patterns))
            .unwrap_or_default();
        let prepared = self.prepare_live_rack(library, &rack)?;
        // Build outside the session lock. Validate all fallible event work
        // before submitting the exchange to the audio callback.
        let events = {
            let mut current = self.session.write().expect("session lock poisoned");
            if current.active_mode != SurfaceMode::Live {
                return Err("LIVE targets can only be activated while LIVE is active".into());
            }
            let mut candidate = current.clone();
            let events = Self::apply_events_to(
                &mut candidate,
                vec![SessionEvent::LiveTargetActivated {
                    location,
                    rack_id: rack.id.clone(),
                }],
                command,
            )?;
            self.publish_live_rack(&rack, prepared, part)?;
            *current = candidate;
            events
        };
        self.previewed_rack_name = None;
        if !warnings.is_empty() {
            self.status = format!(
                "{} is active with skipped patterns. {}",
                rack.name,
                warnings.join(". ")
            );
            eprintln!("LIVE_PART_PARTIAL {}", self.status);
        }
        self.persist_session_checkpoint();
        Ok(events)
    }

    pub(super) fn put_rack_on_stage(
        &self,
        library: &PerformanceLibrary,
        rack: &RackDefinition,
    ) -> Result<(), String> {
        let prepared = self.prepare_live_rack(library, rack)?;
        self.publish_live_rack(rack, prepared, PartActivation::default())
    }

    fn prepare_live_rack(
        &self,
        library: &PerformanceLibrary,
        rack: &RackDefinition,
    ) -> Result<PreparedRack, String> {
        let links = self
            .session
            .read()
            .expect("session lock poisoned")
            .parameter_links
            .clone();
        self.prepare_with_links(library, rack, &links)
    }

    fn prepare_with_links(
        &self,
        library: &PerformanceLibrary,
        rack: &RackDefinition,
        links: &[ParameterLink],
    ) -> Result<PreparedRack, String> {
        #[cfg(desktop_host)]
        {
            let audio = self
                .audio
                .as_ref()
                .ok_or("The audio engine is not running; the Rack cannot be loaded")?;
            let specs =
                rackforge_core::rack_voice::rack_runtime_specs(library, rack, &self.state_store)
                    .map_err(|error| format!("{} cannot be built: {error:#}", rack.name))?;
            if let Some(missing) = specs.iter().find(|spec| {
                !self
                    .plugins
                    .iter()
                    .any(|plugin| plugin.plugin_id == spec.plugin_id)
            }) {
                return Err(format!(
                    "{} needs {}, which is not installed here",
                    rack.name, missing.plugin_id
                ));
            }
            let plugins = self
                .plugins
                .iter()
                .map(|plugin| (plugin.plugin_id.clone(), plugin.runtime))
                .collect();
            let mut engine = rackforge_core::rack_voice::RackEngine::build(
                &plugins,
                &specs,
                audio.sample_rate(),
                desktop_audio::MAX_RACK_BLOCK_FRAMES,
                2,
            )
            .map_err(|error| format!("{} cannot be built: {error:#}", rack.name))?;
            // Retain only slot identities and schemas. MIDI Learn can then
            // refresh links off the audio thread without reloading the Rack.
            let staged_slots: Vec<_> = specs
                .iter()
                .filter_map(|spec| {
                    Some((
                        spec.slot_id.clone(),
                        engine.link_target_plugin(&spec.slot_id)?,
                    ))
                })
                .collect();
            engine.set_parameter_links(self.rack_parameter_links(links, &staged_slots));
            let mixer = live_mixer::LiveMixer::attach(&mut engine, rack, audio.sample_rate());

            Ok(PreparedRack {
                engine,
                slots: staged_slots,
                mixer,
            })
        }
        #[cfg(not(desktop_host))]
        {
            let _ = (library, rack, links);
            Ok(PreparedRack {})
        }
    }

    fn publish_live_rack(
        &self,
        rack: &RackDefinition,
        prepared: PreparedRack,
        part: PartActivation,
    ) -> Result<(), String> {
        #[cfg(desktop_host)]
        {
            let audio = self
                .audio
                .as_ref()
                .ok_or("Audio engine stopped during activation")?;
            let slots = prepared.engine.slot_count();
            let generation = audio
                .set_rack(Some(prepared.engine), part)
                .map_err(|error| format!("{} cannot be put on stage: {error:#}", rack.name))?;
            self.staged_slots.replace(prepared.slots);
            self.live_mixer.replace(prepared.mixer);
            println!(
                "LIVE_RACK_ON_STAGE rack={} slots={slots} generation={generation}",
                rack.id
            );
        }
        #[cfg(not(desktop_host))]
        let _ = (rack, prepared, part);
        Ok(())
    }

    pub(super) fn take_rack_off_stage(&mut self) -> Result<(), String> {
        self.release_stage()?;
        self.previewed_rack_name = None;
        Ok(())
    }

    fn release_stage(&self) -> Result<(), String> {
        #[cfg(desktop_host)]
        {
            if let Some(audio) = &self.audio {
                audio
                    .set_rack(None, PartActivation::default())
                    .map_err(|e| format!("Could not release the LIVE rack: {e:#}"))?;
            }
            self.live_mixer.take();
            self.staged_slots.take();
        }
        Ok(())
    }
}
