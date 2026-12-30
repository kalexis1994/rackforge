//! Build a compact instrument bank and a seekable tail file on the control
//! thread. Codec parsing stays inside the sandboxed instrument.
use super::{
    HostState, WasmInstance, optional_typed,
    sample_pages::{PAGE_BYTES, PageService},
    typed,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{Cursor, Read, Seek, Write},
};
use wasmtime::{Instance, Store, TypedFunc};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MIB: u64 = 1 << 20;
const STREAM_THRESHOLD: u64 = 96 * MIB;
const MAX_ENTRY: u64 = 64 * MIB;
const MAX_DIRECTORY: u64 = 160 * MIB;
const MAX_CACHE: u64 = 16 * 1024 * MIB;

#[derive(Clone)]
pub(super) struct Decoder {
    #[cfg(test)]
    misses: TypedFunc<(), i32>,
    reserve: TypedFunc<i32, i32>,
    decode: TypedFunc<i32, i32>,
    pages: TypedFunc<(), i32>,
}

impl Decoder {
    pub fn discover(instance: &Instance, store: &mut Store<HostState>) -> Result<Option<Self>> {
        let Some(pages) = optional_typed(instance, store, "rackforge_sample_pages_v1")? else {
            return Ok(None);
        };
        Ok(Some(Self {
            #[cfg(test)]
            misses: typed(instance, store, "rackforge_sample_misses_v1")?,
            pages,
            reserve: typed(instance, store, "rackforge_sample_reserve_v1")?,
            decode: typed(instance, store, "rackforge_sample_decode_v1")?,
        }))
    }

    pub fn prepare(
        &self,
        guest: &mut WasmInstance,
        mut file: &File,
        size: u64,
    ) -> Result<Option<PageService>> {
        let mut magic = [0; 4];
        if size < 4 {
            return Ok(None);
        }
        file.read_exact(&mut magic)?;
        file.rewind()?;
        if magic != *b"PK\x03\x04" {
            return Ok(None);
        }
        let mut source = ZipArchive::new(file)?;
        ensure!(source.len() <= 8192, "too many instrument files");
        let mut expanded = 0u64;
        for index in 0..source.len() {
            expanded = expanded
                .checked_add(source.by_index_raw(index)?.size())
                .context("archive size overflow")?;
        }
        ensure!(
            expanded <= MAX_CACHE,
            "instrument archive expands beyond 16 GiB"
        );
        if size <= STREAM_THRESHOLD && expanded <= STREAM_THRESHOLD {
            file.rewind()?;
            return Ok(None);
        }
        let mut names = BTreeSet::new();
        let mut cache = tempfile::tempfile().context("creating private sample cache")?;
        let mut pages = 0u32;
        let mut bank = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut compact_size = 0u64;
        for index in 0..source.len() {
            let mut entry = source.by_index(index)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().replace('\\', "/");
            ensure!(
                entry.enclosed_name().is_some()
                    && !entry.is_symlink()
                    && name.len() <= 1024
                    && !name.contains([':', '\0'])
                    && !name.starts_with('/')
                    && !name.split('/').any(|part| part == "..")
                    && names.insert(name.to_lowercase()),
                "unsafe or duplicate bank entry"
            );
            let size = entry.size();
            let codec = match name
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "wav" | "wave" => 1,
                "flac" => 2,
                "ncw" => 3,
                _ => 0,
            };
            ensure!(size <= MAX_ENTRY, "{name} exceeds 64 MiB per source sample");
            compact_size += if codec == 0 {
                size
            } else {
                PAGE_BYTES as u64 + 32
            };
            ensure!(
                compact_size <= MAX_DIRECTORY,
                "sample heads and metadata exceed the resident budget"
            );
            bank.start_file(&name, options)?;
            if codec == 0 {
                let copied = std::io::copy(&mut entry.take(size + 1), &mut bank)?;
                ensure!(copied == size, "invalid size for {name}");
                continue;
            }
            guest.reset_control_fuel()?;
            let offset = self.reserve.call(&mut guest.store, size as i32)? as usize;
            ensure!(offset != 0 && size > 0, "could not reserve sample {name}");
            let buffer = guest
                .memory
                .data_mut(&mut guest.store)
                .get_mut(offset..offset + size as usize)
                .context("invalid decoder input")?;
            entry.read_exact(buffer)?;
            ensure!(
                entry.read(&mut [0])? == 0,
                "invalid sample length for {name}"
            );
            guest.reset_control_fuel()?;
            let header = self.decode.call(&mut guest.store, codec)? as usize;
            ensure!(header != 0, "could not decode sample {name}");
            let memory = guest.memory.data(&guest.store);
            let metadata = memory
                .get(header..header + 28)
                .context("invalid decoder result")?;
            let word =
                |i: usize| u32::from_le_bytes(metadata[i..i + 4].try_into().unwrap()) as usize;
            let (ptr, frames, channels) = (word(0), word(4), word(8));
            ensure!(
                (1..=2).contains(&channels) && (1..=16 * 1024 * 1024).contains(&frames),
                "invalid decoded format"
            );
            let pcm = memory
                .get(ptr..ptr + frames * channels * 4)
                .context("invalid decoded samples")?;
            let (head, tail) = pcm.split_at(pcm.len().min(PAGE_BYTES));
            bank.write_all(b"RFPG")?;
            bank.write_all(&(pages + 1).to_le_bytes())?;
            bank.write_all(&metadata[4..])?;
            bank.write_all(head)?;
            let blocks = tail.len().div_ceil(PAGE_BYTES);
            pages += blocks as u32;
            ensure!(
                u64::from(pages) * PAGE_BYTES as u64 <= MAX_CACHE,
                "sample cache exceeds 16 GiB"
            );
            cache.write_all(tail)?;
            cache.write_all(&[0; PAGE_BYTES][..blocks * PAGE_BYTES - tail.len()])?;
        }
        let compact = bank.finish()?.into_inner();
        guest.reset_control_fuel()?;
        let offset = self.pages.call(&mut guest.store, ())? as usize;
        let service =
            PageService::start(cache, pages, offset, guest.memory.data_size(&guest.store))?;
        guest.load_resource("user-soundfont", &compact)?;
        Ok(Some(service))
    }
}

#[cfg(test)]
impl Decoder {
    fn misses(&self, guest: &mut WasmInstance) -> Result<i32> {
        guest.reset_control_fuel()?;
        Ok(self.misses.call(&mut guest.store, ())?)
    }
}

#[cfg(test)]
mod tests;
