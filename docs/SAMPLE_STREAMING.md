# Sample streaming for wasm-v1

## Loading banks

RackForge Desktop and the native server can load a ZIP collection from
RF-Soundfonts CONFIG. The plugin requests the file grant's `zip-banks`
entries and sends the selected member ID back to the host. Keep that source
available to select other members. A standalone `.rfbank` can also contain
many presets. A collection is indexed independently of the active instrument.

RF-Soundfonts 0.9 opts into paging for file-backed `user-soundfont` RF banks
above 96 MiB in stored or expanded size. A compatible host decodes individual
members in the guest during preparation. It writes sample tails as interleaved
little-endian float PCM to a private temporary file. Disk use varies with the
total decoded duration, channel count and number of instances. Closing the
instance releases the file. The original bank remains unchanged.

The archive and tail cache each have a 16 GiB limit. The compact bank budget
is 160 MiB. A single source entry may occupy up to 64 MiB. The guest codec
and WebAssembly memory budget also apply. Direct SF2, browser hosts and
in-memory previews use the existing resident resource API.

## Optional Wasmtime exports

All arguments and results are i32. Only the component's own linear memory is
accessible. No host filesystem functions are imported.

- `rackforge_sample_reserve_v1(len)` returns a writable input offset.
- `rackforge_sample_decode_v1(codec)` accepts 1 for WAV, 2 for FLAC or 3
  for NCW. Its result points at seven little-endian 32-bit fields containing
  PCM offset, frames, channels, rate, loop start, exclusive loop end and the
  floating-point peak bits. Results must survive until the next reserve call.
- `rackforge_sample_pages_v1()` releases the decoder scratch storage and
  returns the page cache offset. Zero offsets indicate failure.
- `rackforge_sample_misses_v1()` reports missing frame reads for tests.

The compact ZIP retains original paths and maps. Audio entries contain the
four bytes `RFPG`, a one-based first tail page, the six descriptor fields
after the PCM offset and up to 8,192 initial float samples. Each tail is
rounded up to a 32 KiB page boundary.

The instance owns 512 contiguous slots. A slot contains a requested page ID,
a ready page ID and 32 KiB of PCM. Both IDs are little-endian u32 and zero
means empty. The host exchanges at most 16 completed blocks before each
audio call. A bounded pair of queues recycles 64 buffers. The worker reads
only from this instance's file. The audio thread checks the requested ID
again before copying a completed block. The guest checks the ready ID before
reading. A late page yields silence for missing frames without stalling other
voices.

## Verification

The runtime tests exercise invalid offsets and slot reuse. The ignored
`paged_audio_matches_a_resident_reference` test uses private fixtures.
Set `RF_STREAM_COMPONENT` to the optimized WASM, `RF_STREAM_BANK` to the
large bank, `RF_STREAM_REFERENCE` to a single resident instrument and
`RF_STREAM_PRESET` to the common preset ID. The optional
`RF_STREAM_FACTORY` loads the default SF2 first. Set
`RF_STREAM_POLYPHONY_TEST` to play 24 notes. Use a release build for
wall-clock comparisons.

```sh
cargo test --release --locked -p rackforge-plugin-runtime --lib paged_audio_matches -- --ignored --nocapture
```
