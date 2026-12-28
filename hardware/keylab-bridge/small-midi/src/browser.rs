//! Web MIDI supplies one asynchronous request/reply at a time via JSPI.
use super::*;
use rackforge_controller_api::small::FrameHeader;
use std::cell::RefCell;

#[link(wasm_import_module = "rf_web_midi")]
unsafe extern "C" {
    fn exchange(send: *const u8, len: usize, reply: *mut u8, capacity: usize) -> i32;
    fn wait_ms(ms: u32);
}
pub(crate) fn delay(ms: u64) {
    unsafe { wait_ms(ms as u32) }
}

impl Device {
    pub(super) fn exchange_raw(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let mut tx = [0; wire::MAX_SYSEX];
        let n = wire::encode(packet, &mut tx).context("Invalid SMALL request")?;
        let mut rx = [0; 64];
        let len = unsafe { exchange(tx.as_ptr(), n, rx.as_mut_ptr(), rx.len()) };
        ensure!(
            len > 0 && len as usize <= rx.len(),
            "SMALL MIDI timeout or disconnect"
        );
        let mut decoded = [0; 42];
        let n = wire::decode(&rx[..len as usize], &mut decoded).context("Invalid SMALL reply")?;
        Ok(decoded[..n].to_vec())
    }
}

thread_local! {
    static STATE:RefCell<Option<(session::Session,panel::Panel)>>=const{RefCell::new(None)};
    static FRAME:RefCell<[u8;1036]>=const{RefCell::new([0;1036])};
    static RESULT:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
}
#[unsafe(no_mangle)]
pub extern "C" fn rf_small_frame_ptr() -> *mut u8 {
    FRAME.with(|f| f.as_ptr().cast())
}
#[unsafe(no_mangle)]
pub extern "C" fn rf_small_response_ptr() -> *const u8 {
    RESULT.with(|r| r.borrow().as_ptr())
}

fn step(op: u32) -> Result<serde_json::Value> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        if op == 0 {
            let mut session = session::Session::open()?;
            let caps = session.exchange(HELLO)?;
            *state = Some((session, Default::default()));
            return Ok(serde_json::json!({"fps":caps[11]}));
        }
        let (session, panel) = state.as_mut().context("SMALL not connected")?;
        let mut gestures = Vec::new();
        let mut controls = Vec::new();
        ensure!(matches!(op, 1 | 2), "Unknown SMALL operation");
        if op == 1 {
            let packet = FRAME.with(|f| {
                let f = f.borrow();
                let header = FrameHeader {
                    sequence: panel.sequence + 1,
                    poll_controls: true,
                    program_light: Default::default(),
                    lights: std::array::from_fn(|i| {
                        f[1024 + i * 3..1027 + i * 3].try_into().unwrap()
                    }),
                };
                panel.present(&header, f[..1024].try_into().unwrap())
            })?;
            let reply = session.exchange(&packet)?;
            ensure!(
                reply.get(6..10) == Some(panel.sequence.to_le_bytes().as_slice()),
                "Stale LCD acknowledgement"
            );
            gestures.extend_from_slice(&reply[10..]);
            let changes = session.exchange(b"RF\x01\x40\0\0")?;
            controls = decode_changes(&changes[6..])?;
        }
        let batch = session.notes()?;
        let actions = &mut session.surface.actions;
        actions.finish(&mut controls);
        if std::mem::take(&mut actions.open_programs) {
            gestures.push(12)
        }
        Ok(serde_json::json!({
            "gestures": gestures,
            "controls": controls,
            "performance": batch.performance,
            "discontinuity": batch.discontinuity,
        }))
    })
}

// Positive length for JSON, negative for a UTF-8 diagnostic.
#[unsafe(no_mangle)]
pub extern "C" fn rf_small_step(op: u32) -> i32 {
    let (bytes, sign) = match step(op) {
        Ok(value) => (value.to_string().into_bytes(), 1),
        Err(error) => (format!("{error:#}").into_bytes(), -1),
    };
    let len = bytes.len() as i32;
    RESULT.with(|r| *r.borrow_mut() = bytes);
    sign * len
}
