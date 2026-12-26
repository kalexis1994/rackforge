//! Local-only project history. The frame loop polls barriers, never copies files.
use crate::DesktopApp;
use anyhow::{Result, bail, ensure};
use rackforge_core::persistence::project::recovery::{History, Status};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Command {
    Status,
    Backup,
    Verify { id: String },
    Restore { id: String },
    Cancel,
    Schedule { minutes: u32 },
}

type Outcome = Result<(Status, String)>;
type WriterBarrier = (Receiver<Result<()>>, Box<dyn FnOnce() -> Result<()> + Send>);
pub(crate) struct Recovery {
    history: Arc<History>,
    status: Status,
    next: Option<Instant>,
    waiting: Option<bool>,
    barrier: Option<WriterBarrier>,
    worker: Option<JoinHandle<Outcome>>,
    message: String,
    failed: bool,
}

impl Recovery {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        let history = Arc::new(History::open(root)?);
        let message = history.activate()?.unwrap_or_default();
        let status = history.status()?;
        let mut current = Self {
            history,
            status,
            next: None,
            waiting: None,
            barrier: None,
            worker: None,
            message,
            failed: false,
        };
        current.reset_clock();
        Ok(current)
    }
    fn reset_clock(&mut self) {
        self.next = (self.status.minutes != 0 && self.status.pending.is_none())
            .then(|| Instant::now() + Duration::from_secs(60 * u64::from(self.status.minutes)));
    }
    fn busy(&self) -> bool {
        self.waiting.is_some() || self.worker.is_some()
    }
    fn start(&mut self, cmd: Command) -> Result<()> {
        let history = self.history.clone();
        self.worker = Some(
            thread::Builder::new()
                .name("project-history".into())
                .spawn(move || {
                    let message = match cmd {
                        Command::Verify { id } => {
                            history.verify(&id)?;
                            "Backup verified."
                        }
                        Command::Restore { id } => {
                            history.queue(&id)?;
                            "Restore scheduled for the next launch."
                        }
                        Command::Cancel => {
                            history.cancel()?;
                            "Restore cancelled."
                        }
                        Command::Schedule { minutes } => {
                            history.schedule(minutes)?;
                            "Backup schedule updated."
                        }
                        _ => unreachable!(),
                    };
                    Ok((history.status()?, message.into()))
                })?,
        );
        Ok(())
    }

    pub(super) fn request(&mut self, command: Command) -> Result<Value> {
        if !matches!(command, Command::Status) {
            ensure!(!self.busy(), "another recovery operation is running");
            match command {
                Command::Backup => {
                    ensure!(self.status.pending.is_none(), "restore already queued");
                    self.waiting = Some(false)
                }
                other => self.start(other)?,
            }
            self.message.clear();
            self.failed = false;
        }
        Ok(
            json!({"history":self.status,"busy":self.busy(),"error":self.failed,"message":self.message}),
        )
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl DesktopApp {
    pub(crate) fn poll_recovery(&mut self) {
        if let Some(error) = self.session_checkpoint.take_error() {
            self.status = format!("Session save failed: {error}");
        }
        if self
            .live_state_dirty
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(1500))
        {
            self.flush_live_state();
        }
        if let Err(e) = self.advance_recovery() {
            let r = &mut self.recovery;
            r.waiting = None;
            r.barrier = None;
            r.failed = true;
            r.message = format!("{e:#}");
            eprintln!("PROJECT_HISTORY_FAILED {e:#}");
            r.reset_clock();
            if r.next.is_some() {
                r.next = Some(Instant::now() + Duration::from_secs(60));
            }
        }
    }

    fn advance_recovery(&mut self) -> Result<()> {
        let r = &mut self.recovery;
        if let Some(worker) = &r.worker {
            if worker.is_finished() {
                let (status, message) = r
                    .worker
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| anyhow::anyhow!("backup worker stopped"))??;
                let restart = status.minutes != r.status.minutes
                    || status.pending != r.status.pending
                    || r.next.is_some_and(|t| Instant::now() >= t);
                r.status = status;
                if restart {
                    r.reset_clock();
                }
                r.message = message;
                r.failed = false;
            }
            return Ok(());
        }
        if r.waiting.is_none() && r.next.is_some_and(|t| Instant::now() >= t) {
            r.waiting = Some(true);
        }
        let Some(automatic) = r.waiting else {
            return Ok(());
        };
        if let Some((barrier, _)) = &r.barrier {
            match barrier.try_recv() {
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => bail!("session writer stopped"),
                Ok(result) => result?,
            }
            let (_, session_stable) = r.barrier.take().unwrap();
            r.waiting = None;
            ensure!(
                self.live_state_dirty.is_none(),
                "instrument changed during save"
            );

            #[cfg(desktop_host)]
            let writer = self.audio.as_ref().map(|audio| audio.parameter_writer());
            #[cfg(not(desktop_host))]
            let writer: Option<
                rackforge_core::live_parameter_state::LiveParameterWriterHandle,
            > = None;
            let revision = writer.as_ref().map(|w| w.generation());
            let history = r.history.clone();
            r.worker = Some(thread::Builder::new().name("project-backup".into()).spawn(
                move || {
                    if let Some(w) = &writer {
                        w.flush_checked()?;
                    }
                    let saved = history.save(automatic, || {
                        session_stable()?;
                        ensure!(
                            writer.as_ref().map(|w| w.generation()) == revision,
                            "parameters changed during backup"
                        );
                        Ok(())
                    })?;
                    let message = if saved.is_some() {
                        "Project backup saved and verified."
                    } else {
                        "No changes since the last backup."
                    };
                    Ok((history.status()?, message.into()))
                },
            )?);
            return Ok(());
        }
        {
            let session = self.session.read().unwrap();
            ensure!(
                session.audition.is_none() && session.program_draft.is_none(),
                "finish the current program preview before backing up"
            );
        }
        if self.live_state_dirty.is_some() {
            self.flush_live_state();
            ensure!(
                self.live_state_dirty.is_none(),
                "instrument save is pending"
            );
        }
        let session_stable = self.session_checkpoint.stability_check();
        let project_stable = self.recovery.history.stability_check()?;
        let stable = move || {
            session_stable()?;
            project_stable()
        };
        if let Some(barrier) = self.session_checkpoint.try_begin_flush()? {
            self.recovery.barrier = Some((barrier, Box::new(stable)));
        }
        Ok(())
    }
}

/// Available even if the host could not initialize the web UI or the audio graph.
pub(crate) struct StartupRecovery {
    history: Arc<History>,
    status: Status,
    selected: String,
    worker: Option<JoinHandle<Outcome>>,
    message: String,
}

impl StartupRecovery {
    pub(crate) fn available(root: &Path) -> Option<Box<Self>> {
        let history = Arc::new(History::open(root).ok()?);
        let status = history.status().ok()?;
        if status.entries.is_empty() && status.pending.is_none() {
            return None;
        }
        Some(Box::new(Self {
            history,
            status,
            selected: String::new(),
            worker: None,
            message: String::new(),
        }))
    }

    pub(crate) fn render(&mut self, ui: &mut eframe::egui::Ui) {
        if let Some(worker) = &self.worker {
            if !worker.is_finished() {
                ui.spinner();
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return;
            }
            match self.worker.take().unwrap().join() {
                Ok(Ok((status, message))) => {
                    self.status = status;
                    self.message = message;
                }
                Ok(Err(e)) => self.message = format!("{e:#}"),
                Err(_) => self.message = "Recovery worker stopped".into(),
            }
        }
        ui.heading("Project recovery");
        let cancel = self.status.pending.is_some();
        let submit = if let Some(id) = &self.status.pending {
            ui.label(format!("Scheduled for next launch: {id}"));
            ui.button("Cancel restore").clicked()
        } else {
            ui.label("Choose a verified copy to replace the project on next launch. Current files will be retained.");
            eframe::egui::ComboBox::from_label("Backup (newest first)")
                .selected_text(if self.selected.is_empty() {
                    "Choose a backup"
                } else {
                    &self.selected
                })
                .show_ui(ui, |ui| {
                    for id in &self.status.entries {
                        ui.selectable_value(&mut self.selected, id.clone(), id);
                    }
                });
            !self.selected.is_empty() && ui.button("Verify and restore on next launch").clicked()
        };
        if submit {
            let history = self.history.clone();
            let id = self.selected.clone();
            self.worker = Some(thread::spawn(move || {
                if cancel {
                    history.cancel()?
                } else {
                    history.queue(&id)?
                }
                Ok((history.status()?, "Close and reopen RackForge.".into()))
            }));
            ui.ctx().request_repaint();
        }
        ui.label(&self.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_commands_never_accept_a_destination() {
        assert!(
            serde_json::from_str::<Command>(
                r#"{"action":"restore","id":"manual-123","destination":"outside"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<Command>(r#"{"action":"restore","id":"manual-123"}"#).is_ok()
        );
    }
}
