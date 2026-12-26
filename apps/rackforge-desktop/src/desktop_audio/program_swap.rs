//! A single-use block-boundary decision. Dropping the control ticket at any
//! point before commit cancels the candidate, even after a delayed callback.
use super::*;
use std::sync::atomic::AtomicU8;

const PREPARED: u8 = 0;
const CANCELLED: u8 = 1;
const COMMITTED: u8 = 2;

pub(crate) struct ProgramTicket {
    decision: Arc<AtomicU8>,
    applied: Receiver<()>,
    errors: Arc<Mutex<Option<String>>>,
}

impl ProgramTicket {
    /// The files are durable at this point. A dead stream must restart from
    /// them; reporting the edit as rejected would invite a duplicate save.
    pub(crate) fn commit(self) {
        self.decision.store(COMMITTED, Ordering::Release);
        if self.applied.recv_timeout(CONTROL_RESPONSE_TIMEOUT).is_err() {
            if let Ok(mut error) = self.errors.lock() {
                error.get_or_insert_with(|| "Saved program needs an audio restart".into());
            }
        }
    }
}

impl Drop for ProgramTicket {
    fn drop(&mut self) {
        let _ = self.decision.compare_exchange(
            PREPARED,
            CANCELLED,
            Ordering::Release,
            Ordering::Relaxed,
        );
    }
}

pub(super) struct Pending<T> {
    candidate: T,
    decision: Arc<AtomicU8>,
    applied: SyncSender<()>,
}

fn reserve<T>(candidate: T, errors: Arc<Mutex<Option<String>>>) -> (Pending<T>, ProgramTicket) {
    let decision = Arc::new(AtomicU8::new(PREPARED));
    let (sender, applied) = mpsc::sync_channel(1);
    (
        Pending {
            candidate,
            decision: decision.clone(),
            applied: sender,
        },
        ProgramTicket {
            decision,
            applied,
            errors,
        },
    )
}

// Return the retired voice for destruction by the existing reclaimer.
fn resolve<T>(slot: &mut Option<Pending<T>>, current: &mut T) -> Option<T> {
    let decision = slot.as_ref()?.decision.load(Ordering::Acquire);
    if decision == PREPARED {
        return None;
    }
    let pending = slot.take()?;
    if decision == COMMITTED {
        let old = std::mem::replace(current, pending.candidate);
        let _ = pending.applied.try_send(());
        Some(old)
    } else {
        Some(pending.candidate)
    }
}

pub(crate) struct StagedProgram(AudioVoice, PresetCatalog);

impl DesktopAudio {
    pub(crate) fn prepare_program_voice(
        &self,
        spec: VoiceSpec,
        prepared: &PreparedProgram,
        previous: Option<&str>,
    ) -> Result<StagedProgram> {
        // The processor assigns the current target on receipt. Registering
        // another one per save would leak a parameter schema per edit.
        let mut voice = prepare_audio_voice(
            spec,
            self.sample_rate,
            0,
            &LiveParameterStateStore::open(None)?,
        )?;
        voice.mirror_control(|instance| {
            instance.install_program(prepared)?;
            instance.reset()?;
            if let Some(id) = previous {
                instance.load_preset(id)?;
            }
            Ok::<_, anyhow::Error>(())
        })?;
        let catalog = voice.instance.0.preset_catalog()?;
        Ok(StagedProgram(voice, catalog))
    }

    pub(crate) fn stage_program(
        &self,
        StagedProgram(voice, catalog): StagedProgram,
    ) -> Result<(PresetCatalog, ProgramTicket)> {
        let (pending, ticket) = reserve(voice, self.errors.clone());
        let (reply, receiver) = mpsc::sync_channel(1);
        self.send_command(AudioCommand::StageProgram { pending, reply })?;
        receive_control_response(receiver, "stage the program voice")?;
        Ok((catalog, ticket))
    }
}

impl AudioProcessor {
    pub(super) fn stage_program(
        &mut self,
        mut pending: Pending<AudioVoice>,
        reply: SyncSender<Result<(), String>>,
    ) {
        let active = &self.voices[self.active_voice];
        if active.instance_id != pending.candidate.instance_id || self.pending_program.is_some() {
            self.deferred_retire.push(pending.candidate);
            let _ = reply.try_send(Err("the active audition changed during save".into()));
            return;
        }
        pending.candidate.live_parameter_target = active.live_parameter_target;
        self.pending_program = Some(pending);
        let _ = reply.try_send(Ok(()));
    }

    pub(super) fn resolve_program(&mut self) {
        if let Some(retired) = resolve(
            &mut self.pending_program,
            &mut self.voices[self.active_voice],
        ) {
            self.deferred_retire.push(retired);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failure_and_late_delivery_leave_the_original_voice_intact() {
        for delayed in [false, true] {
            let mut current = vec![1, 2, 3];
            let original = current.as_ptr();
            let (candidate, ticket) = reserve(vec![9], Default::default());
            let mut slot = Some(candidate);
            if !delayed {
                assert!(resolve(&mut slot, &mut current).is_none());
            }
            drop(ticket);
            assert_eq!(resolve(&mut slot, &mut current), Some(vec![9]));
            assert_eq!(current.as_ptr(), original);
            assert_eq!(current, vec![1, 2, 3]);
            assert!(slot.is_none());
        }
    }

    #[test]
    fn failed_final_session_write_cancels_a_reserved_voice() -> Result<()> {
        use rackforge_core::{PluginStorage, session_checkpoint::SessionCheckpointStore};
        use rackforge_plugin_api::{
            PROGRAM_EDIT_SCHEMA_VERSION, PROGRAM_SCHEMA_VERSION, ProgramDocument,
        };
        use rackforge_session_api::{
            DEFAULT_LIVE_SESSION_ID, SessionId, SessionState, SurfaceMode,
        };
        let root = std::env::temp_dir().join(format!("rf-voice-rollback-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let storage = PluginStorage::new(&root);
        let program = PreparedProgram {
            schema_version: PROGRAM_EDIT_SCHEMA_VERSION,
            storage_path: "programs/warm.rackforge-program.json".into(),
            preview_sound_id: "custom.user.warm".into(),
            artifacts: vec![],
            document: ProgramDocument {
                schema_version: PROGRAM_SCHEMA_VERSION,
                id: "user.warm".into(),
                name: "Warm".into(),
                plugin_id: "org.test.synth".into(),
                plugin_version: "1.0.0".into(),
                plugin_state_version: 1,
                payload_version: 1,
                category: None,
                tags: vec![],
                payload: serde_json::json!({"volume":7}),
            },
        };
        let mut session = SessionState::new(SessionId::new(DEFAULT_LIVE_SESSION_ID).unwrap());
        session.active_mode = SurfaceMode::Play;
        SessionCheckpointStore::live(&root).save(&session)?;
        std::fs::create_dir(root.join("sessions/live.main.json.tmp"))?;
        let mut slot = None;
        let mut current = 1;
        let result = storage.commit_program(&program, &mut session, |candidate| {
            candidate.active_mode = SurfaceMode::Live;
            let (pending, ticket) = reserve(2, Default::default());
            slot = Some(pending);
            assert!(resolve(&mut slot, &mut current).is_none());
            Ok(ticket)
        });
        assert!(result.is_err());
        assert_eq!(resolve(&mut slot, &mut current), Some(2));
        assert_eq!(current, 1);
        assert_eq!(session.active_mode, SurfaceMode::Play);
        assert!(storage.list_programs("org.test.synth")?.is_empty());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn publication_swaps_once_and_returns_the_old_voice() {
        let errors = Arc::new(Mutex::new(None));
        let (candidate, ticket) = reserve(2, errors.clone());
        let mut slot = Some(candidate);
        let mut current = 1;
        let worker = thread::spawn(move || ticket.commit());
        let start = Instant::now();
        while slot.as_ref().unwrap().decision.load(Ordering::Acquire) == PREPARED {
            assert!(start.elapsed() < CONTROL_RESPONSE_TIMEOUT);
            thread::yield_now();
        }
        assert_eq!(resolve(&mut slot, &mut current), Some(1));
        assert_eq!(current, 2);
        assert_eq!(resolve(&mut slot, &mut current), None);
        worker.join().unwrap();
        assert!(errors.lock().unwrap().is_none());
    }
}
