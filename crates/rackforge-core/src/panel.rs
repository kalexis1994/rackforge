//! Per-instance latest frame. Audio commands pass only a reference to the
//! mailbox. Neither the encoder nor the display producer runs on audio.
use base64::{Engine, engine::general_purpose::STANDARD};
#[cfg(not(target_arch = "wasm32"))]
use rackforge_plugin_api::abi::MAX_PANEL_BYTES;
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::c_void;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// A snapshot returned to the control thread without encoding frames on audio.
pub type ParameterSnapshot = (
    rackforge_plugin_api::ParameterSchema,
    Vec<rackforge_control_api::PluginParameterValue>,
    Option<PanelReader>,
);

#[derive(Default, Clone, Debug)]
pub struct PanelReader(Arc<Mailbox>);

#[derive(Default, Debug)]
struct Mailbox {
    wanted: AtomicBool,
    latest: Mutex<Vec<u8>>,
}

impl PanelReader {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn context(&self) -> *mut c_void {
        Arc::as_ptr(&self.0).cast_mut().cast()
    }

    /// Called by control, after receiving the reply from audio.
    pub fn read(&self) -> Option<String> {
        self.0.wanted.store(true, Ordering::Release);
        let bytes = self.0.latest.lock().ok()?;
        (!bytes.is_empty()).then(|| STANDARD.encode(&*bytes))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) unsafe extern "C" fn publish(ctx: *mut c_void, data: *const u8, len: usize) -> bool {
    // SAFETY: the instance retains an Arc until the plugin joins its worker.
    let Some(channel) = (unsafe { ctx.cast::<Mailbox>().as_ref() }) else {
        return false;
    };
    if data.is_null() {
        return channel.wanted.load(Ordering::Acquire);
    }
    if len == 0 || len > MAX_PANEL_BYTES {
        return false;
    }
    let Ok(mut bytes) = channel.latest.try_lock() else {
        return false;
    };
    if !channel.wanted.swap(false, Ordering::AcqRel) {
        return false;
    }
    bytes.clear();
    // SAFETY: the plugin lends one complete frame for this call only.
    bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
    true
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn panel_is_bounded_demand_driven_and_instance_local() {
        let a = PanelReader::default();
        let b = PanelReader::default();
        let ctx = a.context();
        unsafe {
            assert!(!publish(ctx, std::ptr::null(), 0));
            assert_eq!(a.read(), None);
            assert!(publish(ctx, std::ptr::null(), 0));
            assert!(!publish(ctx, b"a".as_ptr(), MAX_PANEL_BYTES + 1));
            assert!(publish(ctx, b"abc".as_ptr(), 3));
            assert!(!publish(ctx, b"x".as_ptr(), 1));
            assert_eq!(a.read().as_deref(), Some("YWJj"));
            assert_eq!(b.read(), None);
        }
    }
}
