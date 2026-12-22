#[cfg(not(any(target_os = "android", target_family = "wasm")))]
pub use rackforge_small_midi::decode_changes;
pub mod controller;
#[cfg(feature = "desktop-compat")]
pub mod emulator;
#[cfg(feature = "desktop-compat")]
pub mod little_display;
pub mod protocol;
