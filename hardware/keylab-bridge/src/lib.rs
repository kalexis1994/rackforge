#[cfg(not(any(target_os = "android", target_family = "wasm")))]
pub use rackforge_small_midi::decode_changes;
pub mod controller;
pub mod protocol;
pub mod small_bindings;
