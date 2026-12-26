use super::{LiveParameterStateStore, journal::Journal, persistent_parameter};
use crate::isolated_state::parameter_value_is_valid;
use anyhow::{Result, ensure};
use rackforge_plugin_api::ParameterSchema;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering::*},
    mpsc::{self, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct LiveParameterTarget {
    pub plugin_id: String,
    pub plugin_version: String,
    pub schema: ParameterSchema,
}

struct Bank {
    target: LiveParameterTarget,
    // (host parameter index, schema position, journal slot)
    lookup: Vec<(u32, usize, usize)>,
    journal: Journal,
}
struct Banks {
    slots: Box<[OnceLock<Arc<Bank>>]>,
    generation: AtomicUsize,
    baseline: AtomicUsize,
}

impl Banks {
    fn get(&self, index: usize) -> Option<&Arc<Bank>> {
        self.slots.get(index)?.get()
    }
    fn register(
        &self,
        store: &LiveParameterStateStore,
        target: LiveParameterTarget,
        initial: bool,
    ) -> Result<usize> {
        let mut shared = None;
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(bank) = slot.get() {
                if bank.target.plugin_id == target.plugin_id {
                    ensure!(
                        bank.target.plugin_version == target.plugin_version
                            && bank.target.schema == target.schema,
                        "conflicting live parameter schemas for {}",
                        target.plugin_id
                    );
                    if !initial {
                        return Ok(index);
                    }
                    shared = Some(bank.clone());
                }
                continue;
            }
            let bank = if let Some(bank) = shared {
                bank
            } else {
                let mut lookup: Vec<_> = target
                    .schema
                    .parameters
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| persistent_parameter(p))
                    .enumerate()
                    .map(|(slot, (position, p))| (p.index, position, slot))
                    .collect();
                lookup.sort_unstable();
                let journal = Journal::create(store, &target)?;
                Arc::new(Bank {
                    target,
                    lookup,
                    journal,
                })
            };
            ensure!(slot.set(bank).is_ok(), "concurrent target registration");
            return Ok(index);
        }
        anyhow::bail!("live parameter registry full")
    }

    fn unique(&self) -> impl Iterator<Item = &Bank> {
        let mut seen = std::collections::BTreeSet::new();
        self.slots
            .iter()
            .map_while(OnceLock::get)
            .map(Arc::as_ref)
            .filter(move |bank| seen.insert(&bank.target.plugin_id))
    }
}

enum Message {
    Register(LiveParameterTarget, SyncSender<Option<usize>>),
    Flush(SyncSender<Result<()>>),
    Shutdown,
}

#[derive(Clone)]
pub struct LiveParameterWriterHandle {
    banks: Arc<Banks>,
    sender: SyncSender<Message>,
}

impl LiveParameterWriterHandle {
    /// Only bounded lookup and preallocated atomic stores on the audio path.
    pub fn try_record(&self, target: usize, parameter_index: u32, value: f64) {
        let Some(bank) = self.banks.get(target) else {
            return;
        };
        let Ok(index) = bank
            .lookup
            .binary_search_by_key(&parameter_index, |entry| entry.0)
        else {
            return;
        };
        let (_, position, slot) = bank.lookup[index];
        if parameter_value_is_valid(&bank.target.schema.parameters[position].kind, value) {
            bank.journal.record(slot, value);
            self.banks.generation.fetch_add(1, Release);
        }
    }
    pub fn clear(&self, target: usize) {
        if let Some(bank) = self.banks.get(target) {
            bank.journal.clear();
            self.banks.baseline.fetch_add(1, Release);
            self.banks.generation.fetch_add(1, Release);
        }
    }
    pub fn generation(&self) -> usize {
        self.banks.generation.load(Acquire)
    }
    pub fn flush(&self) {
        if let Err(error) = self.flush_checked() {
            eprintln!("LIVE_PARAMETER_FLUSH_FAILED {error:#}");
        }
    }
    pub fn flush_checked(&self) -> Result<()> {
        let (sender, receiver) = mpsc::sync_channel(1);
        self.sender
            .send(Message::Flush(sender))
            .map_err(|_| anyhow::anyhow!("parameter writer stopped"))?;
        receiver.recv_timeout(Duration::from_secs(5))?
    }
    pub fn register(&self, target: LiveParameterTarget) -> Option<usize> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.sender.send(Message::Register(target, reply)).ok()?;
        receiver.recv().ok().flatten()
    }
}

pub struct LiveParameterWriter {
    handle: LiveParameterWriterHandle,
    join: Option<JoinHandle<()>>,
}
impl LiveParameterWriter {
    pub fn start(
        store: LiveParameterStateStore,
        targets: Vec<LiveParameterTarget>,
    ) -> Result<Self> {
        let banks = Arc::new(Banks {
            slots: (0..targets.len() + 4096).map(|_| OnceLock::new()).collect(),
            generation: Default::default(),
            baseline: Default::default(),
        });
        for target in targets {
            banks.register(&store, target, true)?;
        }
        let (sender, receiver) = mpsc::sync_channel(32);
        let handle = LiveParameterWriterHandle {
            banks: banks.clone(),
            sender,
        };
        let join = thread::Builder::new()
            .name("rackforge-live-state".to_owned())
            .spawn(move || run(store, banks, receiver))?;
        Ok(Self {
            handle,
            join: Some(join),
        })
    }
    pub fn handle(&self) -> LiveParameterWriterHandle {
        self.handle.clone()
    }
}
impl Drop for LiveParameterWriter {
    fn drop(&mut self) {
        let _ = self.handle.sender.send(Message::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn run(mut store: LiveParameterStateStore, banks: Arc<Banks>, receiver: mpsc::Receiver<Message>) {
    let mut seen = 0;
    let mut baseline = 0;
    let mut first = None;
    let mut last = Instant::now();
    loop {
        let mut shutdown = false;
        let mut barrier = None;
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(Message::Register(target, reply)) => {
                let index = banks
                    .register(&store, target, false)
                    .map_err(|error| eprintln!("LIVE_PARAMETER_REGISTRATION_FAILED {error:#}"))
                    .ok();
                let _ = reply.send(index);
            }
            Ok(Message::Flush(reply)) => barrier = Some(reply),
            Ok(Message::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => shutdown = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let current = banks.generation.load(Acquire);
        let reset = banks.baseline.load(Acquire);
        let now = Instant::now();
        if current != seen {
            first.get_or_insert(now);
            last = now;
            seen = current;
        }
        let due = first.is_some_and(|start| {
            now.duration_since(start) >= Duration::from_secs(5)
                || now.duration_since(last) >= Duration::from_millis(1500)
        });
        if shutdown || barrier.is_some() || reset != baseline || due {
            if first.is_some() || reset != baseline {
                for bank in banks.unique() {
                    bank.journal.apply(&mut store);
                }
            }
            let result = store.flush();
            match &result {
                Ok(()) => {
                    first = None;
                    baseline = reset;
                    if shutdown {
                        for bank in banks.unique() {
                            bank.journal.finish();
                        }
                    }
                }
                Err(error) => eprintln!("LIVE_PARAMETER_STATE_SAVE_FAILED reason={error:#}"),
            }
            if let Some(reply) = barrier {
                let _ = reply.send(result);
            }
            if shutdown {
                break;
            }
        }
    }
}
