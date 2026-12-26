//! The parameter a control last moved, for the screen that names it.
//!
//! A controller's link runs on the audio thread, where nothing may lock or
//! allocate, and the screen that should say "ROOM SIZE 1462 m3" lives on
//! another thread -- on the appliance, in another process. So every link, as
//! it moves a parameter, leaves the fact in [`PARAMETER_TOUCHES`]: which
//! instance (by a key of its id), which parameter, the value, and whether the
//! control is still on its way to the parameter (pickup). Readers poll it;
//! headers need the latest touch, dashboards need every changed parameter.
//!
//! One writer -- the thread that applies links -- and any number of readers,
//! through a sequence lock: the sequence is odd while a touch is written, and
//! a reader that saw it change reads again.

use std::sync::atomic::{AtomicU64, Ordering, fence};

/// Where a control stands against the parameter it is linked to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TouchPickup {
    /// The control drives the parameter: `value` is what it set.
    Engaged,
    /// The control has not reached the parameter yet: `value` is where the
    /// parameter stands, and the control must be raised to it.
    MoveUp,
    /// As `MoveUp`, lowered.
    MoveDown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterTouch {
    /// [`instance_key`] of the instance or Rack Slot the link names.
    pub instance_key: u64,
    pub parameter_index: u32,
    pub value: f64,
    pub pickup: TouchPickup,
    /// The value the control stands at, in the parameter's units: `value`
    /// once engaged, and while it is on its way, where it has got to -- so
    /// a screen can show the fader closing in rather than a frozen number.
    pub control: f64,
    /// Normalized travel on the link, in physical order for inverted faders.
    /// The two positions coincide
    /// when engaged. Keep these separate from rounded parameter values.
    pub control_position: f32,
    pub parameter_position: f32,
    /// Made through the controller's Fn layer.
    pub fn_layer: bool,
}

/// The process's touches: every link records into it.
pub static PARAMETER_TOUCHES: ParameterTouchCell = ParameterTouchCell::new();

const HISTORY: usize = 1024;

/// One writer publishes into fixed storage. Each reader keeps its own cursor.
pub struct ParameterTouchCell {
    published: AtomicU64,
    slots: [TouchSlot; HISTORY],
}

struct TouchSlot {
    sequence: AtomicU64,
    instance: AtomicU64,
    index_and_pickup: AtomicU64,
    value: AtomicU64,
    control: AtomicU64,
    travel: AtomicU64,
}

impl Default for ParameterTouchCell {
    fn default() -> Self {
        Self::new()
    }
}

impl ParameterTouchCell {
    pub const fn new() -> Self {
        Self {
            published: AtomicU64::new(0),
            slots: [const { TouchSlot::new() }; HISTORY],
        }
    }

    fn slot(&self, sequence: u64) -> &TouchSlot {
        &self.slots[(sequence / 2) as usize % HISTORY]
    }

    /// Audio thread. No allocations, locks or work proportional to the burst.
    pub fn record(&self, touch: ParameterTouch) {
        let next = self.published.load(Ordering::Relaxed).wrapping_add(2);
        self.slot(next).write(next, touch);
        self.published.store(next, Ordering::Release);
    }

    pub fn current_sequence(&self) -> u64 {
        self.published.load(Ordering::Acquire)
    }

    pub fn latest(&self, seen: &mut u64) -> Option<ParameterTouch> {
        let next = self.current_sequence();
        if next == *seen || next == 0 {
            return None;
        }
        let touch = self.slot(next).read(next)?;
        *seen = next;
        Some(touch)
    }

    /// UI thread. Retain the final value for each target in last-touch order.
    /// On overflow the caller should refresh its snapshot before applying the tail.
    pub fn changes_since(&self, seen: &mut u64) -> TouchChanges {
        let end = self.current_sequence();
        let count = end.saturating_sub(*seen) / 2;
        let mut changes = TouchChanges {
            overflow: count > HISTORY as u64,
            touches: Vec::new(),
        };
        let mut targets = std::collections::BTreeSet::new();
        for offset in 0..count.min(HISTORY as u64) {
            let sequence = end - offset * 2;
            let Some(touch) = self.slot(sequence).read(sequence) else {
                changes.overflow = true;
                break;
            };
            if targets.insert((touch.instance_key, touch.parameter_index)) {
                changes.touches.push(touch);
            }
        }
        changes.touches.reverse();
        *seen = end;
        changes
    }
}

pub struct TouchChanges {
    pub overflow: bool,
    pub touches: Vec<ParameterTouch>,
}

impl TouchSlot {
    const fn new() -> Self {
        Self {
            sequence: AtomicU64::new(0),
            instance: AtomicU64::new(0),
            index_and_pickup: AtomicU64::new(0),
            value: AtomicU64::new(0),
            control: AtomicU64::new(0),
            travel: AtomicU64::new(0),
        }
    }

    /// Leaves a touch for the screen. Called by the thread that applies
    /// links; atomic stores and nothing else.
    fn write(&self, sequence: u64, touch: ParameterTouch) {
        let pickup = match touch.pickup {
            TouchPickup::Engaged => 0_u64,
            TouchPickup::MoveUp => 1,
            TouchPickup::MoveDown => 2,
        };
        self.sequence.swap(sequence - 1, Ordering::AcqRel);
        self.instance.store(touch.instance_key, Ordering::Relaxed);
        self.index_and_pickup.store(
            u64::from(touch.parameter_index) | (pickup << 32) | (u64::from(touch.fn_layer) << 34),
            Ordering::Relaxed,
        );
        self.value.store(touch.value.to_bits(), Ordering::Relaxed);
        self.control
            .store(touch.control.to_bits(), Ordering::Relaxed);
        let travel = u64::from(touch.control_position.to_bits())
            | (u64::from(touch.parameter_position.to_bits()) << 32);
        self.travel.store(travel, Ordering::Relaxed);
        self.sequence.store(sequence, Ordering::Release);
    }

    fn read(&self, expected: u64) -> Option<ParameterTouch> {
        if self.sequence.load(Ordering::Acquire) != expected {
            return None;
        }
        let instance_key = self.instance.load(Ordering::Relaxed);
        let packed = self.index_and_pickup.load(Ordering::Relaxed);
        let value = f64::from_bits(self.value.load(Ordering::Relaxed));
        let control = f64::from_bits(self.control.load(Ordering::Relaxed));
        let travel = self.travel.load(Ordering::Relaxed);
        fence(Ordering::Acquire);
        if self.sequence.load(Ordering::Relaxed) != expected {
            return None;
        }
        let pickup = match (packed >> 32) & 0b11 {
            1 => TouchPickup::MoveUp,
            2 => TouchPickup::MoveDown,
            _ => TouchPickup::Engaged,
        };
        Some(ParameterTouch {
            instance_key,
            parameter_index: packed as u32,
            value,
            pickup,
            control,
            control_position: f32::from_bits(travel as u32),
            parameter_position: f32::from_bits((travel >> 32) as u32),
            fn_layer: packed & (1 << 34) != 0,
        })
    }
}

/// A stable key for an instance or Slot id, so the audio thread records no
/// string: FNV-1a over its bytes.
pub fn instance_key(instance_id: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in instance_id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Whether a touch names this instance or Slot. A link made in a Rack
/// editor names the Slot (`piano`), and a Rack voice is `rack.main/piano`;
/// both are tried, as [`crate::rack_graph::voice_matches_link_target`] does.
pub fn touch_names(touch: &ParameterTouch, instance_id: &str) -> bool {
    touch.instance_key == instance_key(instance_id)
        || instance_id
            .rsplit_once('/')
            .is_some_and(|(_, slot)| touch.instance_key == instance_key(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fader(instance_key: u64, parameter_index: u32, value: f64) -> ParameterTouch {
        ParameterTouch {
            instance_key,
            parameter_index,
            value,
            control: value,
            pickup: TouchPickup::Engaged,
            control_position: 0.,
            parameter_position: 0.,
            fn_layer: false,
        }
    }

    #[test]
    fn rapid_drawbars_keep_every_final_position_and_one_header() {
        let cell = ParameterTouchCell::new();
        let mut dashboard = 0;
        let mut header = 0;
        cell.record(fader(2, 0, 2.));
        for step in 0..100 {
            for index in 0..9 {
                cell.record(fader(1, index, f64::from((step + index) % 9)));
            }
        }
        cell.record(fader(1, 0, 8.));
        let changes = cell.changes_since(&mut dashboard);
        assert!(!changes.overflow);
        assert_eq!(changes.touches.len(), 10);
        assert_eq!(changes.touches[0], fader(2, 0, 2.));
        for index in 1..9 {
            assert_eq!(changes.touches[index], fader(1, index as u32, index as f64));
        }
        assert_eq!(changes.touches.last(), Some(&fader(1, 0, 8.)));
        assert_eq!(cell.latest(&mut header), Some(fader(1, 0, 8.)));
        assert!(cell.changes_since(&mut dashboard).touches.is_empty());
        for step in 0..=HISTORY {
            cell.record(fader(1, 3, step as f64));
        }
        let tail = cell.changes_since(&mut dashboard);
        assert!(tail.overflow);
        assert_eq!(tail.touches, vec![fader(1, 3, HISTORY as f64)]);
    }

    #[test]
    fn a_reader_sees_the_latest_touch_once() {
        let cell = ParameterTouchCell::new();
        let mut seen = cell.current_sequence();
        assert_eq!(cell.latest(&mut seen), None);
        let key = instance_key("slot.piano");
        cell.record(ParameterTouch {
            instance_key: key,
            parameter_index: 23,
            value: 1462.5,
            pickup: TouchPickup::Engaged,
            control: 1462.5,
            control_position: 0.8,
            parameter_position: 0.8,
            fn_layer: false,
        });
        cell.record(ParameterTouch {
            instance_key: key,
            parameter_index: 23,
            value: 45.0,
            pickup: TouchPickup::MoveDown,
            control: 900.0,
            control_position: 0.6,
            parameter_position: 0.25,
            fn_layer: true,
        });
        let touch = cell.latest(&mut seen).unwrap();
        assert_eq!(touch.instance_key, key);
        assert_eq!(touch.parameter_index, 23);
        assert_eq!(touch.value, 45.0);
        assert_eq!(touch.pickup, TouchPickup::MoveDown);
        assert_eq!(touch.control, 900.0);
        assert_eq!(
            (touch.control_position, touch.parameter_position),
            (0.6, 0.25)
        );
        assert!(touch.fn_layer);
        assert_eq!(cell.latest(&mut seen), None);
        assert!(touch_names(&touch, "slot.piano"));
        assert!(touch_names(&touch, "rack.main/slot.piano"));
        assert!(!touch_names(&touch, "slot.organ"));
    }
}
