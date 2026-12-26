//! A process-exit journal for continuous controls. Each plugin has one
//! baseline generation and one (value, generation) pair per persistent ID.
use super::{LiveParameterStateStore, LiveParameterTarget, persistent_parameter};
use anyhow::{Context, Result, ensure};
use memmap2::MmapRaw;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering::*},
};

const MAGIC: &[u8; 8] = b"RFCTRL01";
const HEADER_LIMIT: usize = 8 * 1024 * 1024;
const DIRECTORY: &str = ".gestures";

#[derive(Serialize, Deserialize, PartialEq)]
struct Layout {
    plugin: String,
    version: String,
    ids: Vec<String>,
}
impl Layout {
    fn words(&self) -> usize {
        1 + self.ids.len() * 2
    }
    fn filename(&self) -> String {
        format!("{:x}.pending", Sha256::digest(self.plugin.as_bytes()))
    }
    fn apply(&self, store: &mut LiveParameterStateStore, words: &[AtomicU64]) {
        let epoch = words[0].load(Acquire);
        if epoch > 1 {
            store.clear_plugin(&self.plugin);
        }
        for (id, pair) in self.ids.iter().zip(words[1..].as_chunks::<2>().0) {
            if pair[1].load(Acquire) != epoch {
                continue;
            }
            let value = f64::from_bits(pair[0].load(Acquire));
            if !value.is_finite() {
                continue;
            }
            let state = store
                .document
                .plugins
                .entry(self.plugin.clone())
                .or_default();
            state.plugin_version.clone_from(&self.version);
            store.dirty |= state.values.insert(id.clone(), value) != Some(value);
        }
    }
}

enum Storage {
    Volatile(Vec<AtomicU64>),
    Shared {
        view: MmapRaw,
        offset: usize,
        _lease: File,
        path: PathBuf,
    },
}

pub(super) struct Journal {
    layout: Layout,
    storage: Storage,
}

impl Journal {
    pub fn create(store: &LiveParameterStateStore, target: &LiveParameterTarget) -> Result<Self> {
        let layout = Layout {
            plugin: target.plugin_id.clone(),
            version: target.plugin_version.clone(),
            ids: target
                .schema
                .parameters
                .iter()
                .filter(|p| persistent_parameter(p))
                .map(|p| p.id.clone())
                .collect(),
        };
        let storage = if let Some(path) = &store.path {
            let directory = path.with_file_name(DIRECTORY);
            fs::create_dir_all(&directory)?;
            let path = directory.join(layout.filename());
            let header = serde_json::to_vec(&layout)?;
            ensure!(header.len() <= HEADER_LIMIT, "control journal too large");
            let mut bytes = MAGIC.to_vec();
            bytes.extend((header.len() as u64).to_le_bytes());
            bytes.extend(Sha256::digest(&header));
            bytes.extend(header);
            let offset = bytes.len().next_multiple_of(8);
            bytes.resize(offset + layout.words() * 8, 0);
            bytes[offset..offset + 8].copy_from_slice(&1u64.to_ne_bytes());
            // Publish the complete layout without ever replacing an active file.
            let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
            let mut file = File::options()
                .create_new(true)
                .read(true)
                .write(true)
                .open(&temporary)?;
            let result = (|| -> Result<_> {
                file.try_lock()?;
                file.write_all(&bytes)?;
                file.sync_all()?;
                let view = MmapRaw::map_raw(&file)?;
                fs::hard_link(&temporary, &path).context("publishing exclusive control journal")?;
                Ok(view)
            })();
            let _ = fs::remove_file(temporary);
            Storage::Shared {
                view: result?,
                offset,
                _lease: file,
                path,
            }
        } else {
            let words: Vec<_> = (0..layout.words()).map(|_| AtomicU64::new(0)).collect();
            words[0].store(1, Relaxed);
            Storage::Volatile(words)
        };
        let journal = Self { layout, storage };
        // Pre-touch the writable pages before the audio thread sees the bank.
        for word in journal.words() {
            word.store(word.load(Relaxed), Relaxed);
        }
        Ok(journal)
    }

    fn words(&self) -> &[AtomicU64] {
        match &self.storage {
            Storage::Volatile(words) => words,
            Storage::Shared { view, offset, .. } => {
                // SAFETY: the raw mapping owns exactly this initialized, aligned
                // tail. The exclusive file lease prevents cooperating readers
                // or truncation. All runtime accesses use atomic words only.
                unsafe {
                    std::slice::from_raw_parts(
                        view.as_mut_ptr().add(*offset).cast(),
                        self.layout.words(),
                    )
                }
            }
        }
    }

    pub fn record(&self, index: usize, value: f64) {
        let words = self.words();
        let epoch = words[0].load(Acquire);
        words[1 + index * 2].store(value.to_bits(), Release);
        words[2 + index * 2].store(epoch, Release);
    }
    pub fn clear(&self) {
        self.words()[0].fetch_add(1, AcqRel);
    }
    pub fn apply(&self, store: &mut LiveParameterStateStore) {
        self.layout.apply(store, self.words())
    }
    pub fn finish(&self) {
        if let Storage::Shared { path, .. } = &self.storage {
            // A failed unlink is harmless. Replaying on the next boot is idempotent.
            let _ = fs::remove_file(path);
        }
    }
}

fn replay(path: &Path, file: &mut File, store: &mut LiveParameterStateStore) -> Result<()> {
    let mut prefix = [0u8; 48];
    file.read_exact(&mut prefix)?;
    ensure!(&prefix[..8] == MAGIC, "unknown control journal");
    let size = usize::try_from(u64::from_le_bytes(prefix[8..16].try_into()?))?;
    ensure!(size <= HEADER_LIMIT, "invalid journal header length");
    let mut header = vec![0u8; size.next_multiple_of(8)];
    file.read_exact(&mut header)?;
    let json = &header[..size];
    ensure!(
        Sha256::digest(json)[..] == prefix[16..],
        "damaged control journal"
    );
    let layout: Layout = serde_json::from_slice(json)?;
    ensure!(
        path.ends_with(layout.filename()),
        "control journal identity mismatch"
    );
    let len = layout.words() * 8;
    ensure!(
        file.metadata()?.len() == (48 + header.len() + len) as u64,
        "incomplete control journal"
    );
    let mut bytes = vec![0u8; len];
    file.read_exact(&mut bytes)?;
    let words: Vec<_> = bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|word| AtomicU64::new(u64::from_ne_bytes(*word)))
        .collect();
    ensure!(words[0].load(Relaxed) > 0, "invalid baseline generation");
    layout.apply(store, &words);
    Ok(())
}

pub(super) fn recover(mut store: LiveParameterStateStore) -> Result<LiveParameterStateStore> {
    let Some(path) = &store.path else {
        return Ok(store);
    };
    let directory = path.with_file_name(DIRECTORY);
    if !directory.try_exists()? {
        return Ok(store);
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "pending") {
            continue;
        }
        ensure!(
            entry.file_type()?.is_file(),
            "unexpected control journal entry"
        );
        let mut file = File::options().read(true).write(true).open(&path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => continue,
            Err(e) => return Err(e.into()),
        }
        replay(&path, &mut file, &mut store)
            .with_context(|| format!("recovering {}", path.display()))?;
        store.flush()?;
        fs::remove_file(path)?;
    }
    Ok(store)
}
