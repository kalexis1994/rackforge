//! Index collections at the host boundary. Never extract an archive path
//! onto disk: the active member alone becomes a private temporary resource.
use super::{
    ConsumedResourceFile, GrantRecord, NativeResourceBrowser, backend, poisoned, random_handle,
};
use rackforge_resource_api::{
    GrantedResourceEntry, LoadGrantedResourceRequest, ResourceBundleKind, ResourceEntryKind,
    ResourceError,
};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_FILES: usize = 65_536;
const MAX_BANKS: usize = 1024;
pub(super) const MAX_ACTIVE_BYTES: u64 = 16 * 1024 * 1_048_576;
const MAX_SF2_BYTES: u64 = 224 * 1_048_576;
fn bank_limit(name: &str) -> u64 {
    if extension(name) == "sf2" {
        MAX_SF2_BYTES
    } else {
        MAX_ACTIVE_BYTES
    }
}
const MAX_MAP_BYTES: u64 = 2 * 1_048_576;
type Result<T> = std::result::Result<T, ResourceError>;

fn invalid(message: impl ToString) -> ResourceError {
    ResourceError::InvalidRequest(message.to_string())
}
fn extension(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, ext)| ext)
}
fn is_bank(path: &str) -> bool {
    matches!(
        extension(path),
        "sf2" | "rfbank" | "nki" | "sfz" | "rfinstrument"
    )
}

struct Entry {
    index: usize,
    path: String,
    key: String,
    size: u64,
    id: String,
}

fn index(grant: &GrantRecord) -> Result<(ZipArchive<File>, Vec<Entry>)> {
    if grant.kind != ResourceEntryKind::File
        || !grant.display_name.to_ascii_lowercase().ends_with(".zip")
    {
        return Err(invalid("Select a ZIP collection"));
    }
    let mut archive =
        ZipArchive::new(File::open(&grant.path).map_err(backend)?).map_err(invalid)?;
    if archive.len() > MAX_FILES {
        return Err(invalid("Too many ZIP entries"));
    }
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    let mut banks = 0;
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(invalid)?;
        let path = file.name().replace('\\', "/");
        if file.is_symlink()
            || file.enclosed_name().is_none()
            || path.len() > 1024
            || path.starts_with('/')
            || path.contains([':', '\0'])
            || path.split('/').any(|part| part == ".." || part == ".")
        {
            return Err(invalid("Unsafe ZIP entry"));
        }
        if !file.is_file()
            || path.starts_with("__MACOSX/")
            || path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.starts_with("._"))
        {
            continue;
        }
        let key = path.to_lowercase();
        if !seen.insert(key.clone()) {
            return Err(invalid("Duplicate ZIP entry"));
        }
        if is_bank(&key) {
            banks += 1;
        }
        if banks > MAX_BANKS {
            return Err(invalid("Too many banks in ZIP"));
        }
        entries.push(Entry {
            index,
            path,
            key,
            size: file.size(),
            id: format!("zip-bank-{index}-{:08x}", file.crc32()),
        });
    }
    Ok((archive, entries))
}

pub(super) fn list(grant: &GrantRecord) -> Result<Vec<GrantedResourceEntry>> {
    let (_, entries) = index(grant)?;
    let mut banks = entries
        .into_iter()
        .filter(|entry| is_bank(&entry.key))
        .map(|entry| GrantedResourceEntry {
            id: entry.id,
            parent_id: Some("zip-banks".into()),
            name: entry.path,
            kind: ResourceEntryKind::File,
            size: Some(entry.size),
            modified_unix_ms: None,
            lazy: false,
            can_read: entry.size > 0 && entry.size <= bank_limit(&entry.key),
        })
        .collect::<Vec<_>>();
    banks.sort_by_cached_key(|entry| entry.name.to_lowercase());
    Ok(banks)
}

fn copy(archive: &mut ZipArchive<File>, entry: &Entry, writer: &mut impl Write) -> Result<()> {
    let mut input = archive
        .by_index(entry.index)
        .map_err(invalid)?
        .take(entry.size + 1);
    let count = io::copy(&mut input, writer).map_err(backend)?;
    if count != entry.size {
        return Err(invalid("ZIP length mismatch"));
    }
    Ok(())
}

fn stage(grant: &GrantRecord, id: &str) -> Result<ConsumedResourceFile> {
    let (mut archive, entries) = index(grant)?;
    let member = entries
        .iter()
        .find(|entry| entry.id == id && is_bank(&entry.key))
        .ok_or(ResourceError::UnknownHandle)?;
    if member.size == 0 || member.size > bank_limit(&member.key) {
        return Err(invalid(
            "Selected bank exceeds the active resource budget or is empty",
        ));
    }
    let kind = extension(&member.key);
    let suffix = if kind == "sf2" { "sf2" } else { "rfbank" };
    let path = std::env::temp_dir().join(format!("rackforge-bank-{}.{suffix}", random_handle()?));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(backend)?;
    let guard = ConsumedResourceFile { path, owned: true };
    let mut file = file;
    if matches!(kind, "sf2" | "rfbank") {
        copy(&mut archive, member, &mut file)?;
    } else {
        if member.size > MAX_MAP_BYTES {
            return Err(invalid("Instrument map exceeds 2 MiB"));
        }
        let mut output = ZipWriter::new(&mut file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let parent = member.key.rfind('/').map_or("", |pos| &member.key[..=pos]);
        let siblings = format!("{} samples/", member.key.rsplit_once('.').unwrap().0);
        let root = if kind == "nki" && entries.iter().any(|entry| entry.key.starts_with(&siblings))
        {
            &siblings
        } else {
            parent
        };
        let mut remaining = MAX_ACTIVE_BYTES;
        let mut count = 0;
        for entry in &entries {
            let sample = entry.key.starts_with(root)
                && matches!(
                    extension(&entry.key),
                    "ncw" | "wav" | "wave" | "flac" | "tga" | "jpg" | "jpeg" | "png"
                );
            let include = kind == "sfz"
                && entry.key.starts_with(parent)
                && matches!(extension(&entry.key), "txt" | "inc" | "sfzh");
            if entry.index != member.index && !sample && !include {
                continue;
            }
            count += 1;
            if count > 8192 || entry.size > remaining {
                return Err(invalid(
                    "The selected instrument and its samples exceed the active bank budget",
                ));
            }
            remaining -= entry.size;
            output.start_file(&entry.path, options).map_err(invalid)?;
            copy(&mut archive, entry, &mut output)?;
        }
        output.finish().map_err(invalid)?;
    }
    if file.metadata().map_err(backend)?.len() > MAX_ACTIVE_BYTES {
        return Err(invalid("Active bank exceeds memory budget"));
    }
    Ok(guard)
}

impl NativeResourceBrowser {
    pub fn prepare_resource(
        &self,
        request: &LoadGrantedResourceRequest,
    ) -> Result<ConsumedResourceFile> {
        let plugin = &request.plugin_id;
        let grant_id = &request.grant_id;
        let entry = request.entry_id.as_deref();
        if let Some(id) = entry.filter(|id| id.starts_with("zip-bank-")) {
            if request.bundle.is_some() {
                return Err(invalid("Archive banks already include dependencies"));
            }
            let grant = self
                .state
                .lock()
                .map_err(|_| poisoned())?
                .grants
                .iter()
                .find(|grant| {
                    grant.grant_id == *grant_id
                        && grant.plugin_id == *plugin
                        && grant.resource_id == request.target_resource_id
                })
                .cloned()
                .ok_or(ResourceError::UnknownHandle)?;
            return stage(&grant, id);
        }
        match request.bundle {
            Some(ResourceBundleKind::NkiDependencies) => {
                self.bundle_granted_nki(plugin, grant_id, entry)
            }
            Some(ResourceBundleKind::SfzDependencies) => {
                self.bundle_granted_sfz(plugin, grant_id, entry)
            }
            None => Ok(ConsumedResourceFile {
                path: self.resolve_granted_file(plugin, grant_id, entry)?,
                owned: false,
            }),
        }
    }
}

#[cfg(test)]
mod tests;
