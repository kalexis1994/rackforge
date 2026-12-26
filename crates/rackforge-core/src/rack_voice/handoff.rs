//! Single-flight exchange between Desktop and the block boundary.
//! The queue carries only a generation and a wake-up. Both possible
//! outcomes leave the unused rack in the slot for the control thread.
use anyhow::{Context, Result, ensure};
use std::sync::{
    Mutex,
    mpsc::{self, SyncSender},
};
use std::time::Duration;

pub struct Request {
    generation: u64,
    wake: SyncSender<()>,
}

pub struct Handoff<T>(Mutex<Slot<T>>);

struct Slot<T> {
    issued: u64,
    applied: u64,
    exchange: Option<T>,
}

impl<T> Default for Handoff<T> {
    fn default() -> Self {
        Self(Mutex::new(Slot {
            issued: 0,
            applied: 0,
            exchange: None,
        }))
    }
}

pub struct Confirmation {
    pub generation: u64,
    pub reconciled: bool,
}

impl<T> Handoff<T> {
    /// Wait on the control thread. The callback may consume the request
    /// until this method takes the offered rack back. After that, a stale
    /// command cannot consume a newer rack.
    pub fn submit(
        &self,
        candidate: T,
        timeout: Duration,
        send: impl FnOnce(Request) -> Result<()>,
    ) -> Result<Confirmation> {
        let (wake, receiver) = mpsc::sync_channel(1);
        let generation = {
            let mut slot = self.0.lock().expect("rack handoff poisoned");
            ensure!(slot.exchange.is_none(), "another rack change is pending");
            slot.issued = slot
                .issued
                .checked_add(1)
                .context("rack generation exhausted")?;
            slot.exchange = Some(candidate);
            slot.issued
        };
        let sent = send(Request { generation, wake });
        let notified = sent.is_ok() && receiver.recv_timeout(timeout).is_ok();
        // Taking the slot cancels a change the callback hasn't applied.
        // Even a lost notification is conclusive once we own this slot.
        let (unused, applied) = {
            let mut slot = self.0.lock().expect("rack handoff poisoned");
            (slot.exchange.take(), slot.applied)
        };
        drop(unused);
        sent?;
        ensure!(
            applied == generation,
            "LIVE change {generation} cancelled before activation (active generation {applied})"
        );
        Ok(Confirmation {
            generation,
            reconciled: !notified,
        })
    }

    // Never wait in the callback. The control thread only reacquires the
    // slot to retire/cancel. No plugin calls, allocation or I/O inside.
    fn apply(&self, generation: u64, swap: impl FnOnce(&mut T)) -> bool {
        let Ok(mut slot) = self.0.try_lock() else {
            return false;
        };
        if generation != slot.issued || generation <= slot.applied {
            return false;
        }
        let Some(exchange) = slot.exchange.as_mut() else {
            return false;
        };
        swap(exchange);
        slot.applied = generation;
        true
    }

    /// Called at a block boundary. Only exchange pre-built data in the
    /// closure. Leave displaced values in the slot for off-thread disposal.
    pub fn process(&self, request: Request, swap: impl FnOnce(&mut T)) {
        if self.apply(request.generation, swap) {
            let _ = request.wake.try_send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{mem::swap, thread};

    #[test]
    fn late_b_cannot_replace_a_or_consume_c() -> Result<()> {
        let exchange = Handoff::default();
        let mut audible = 'A';
        let mut late = None;
        assert!(
            exchange
                .submit('B', Duration::ZERO, |request| {
                    late = Some(request);
                    Ok(())
                })
                .is_err()
        );
        let confirmation = exchange.submit('C', Duration::ZERO, |current| {
            exchange.process(late.unwrap(), |_| panic!("stale activation"));
            assert_eq!(audible, 'A');
            exchange.process(current, |candidate| swap(&mut audible, candidate));
            Ok(())
        })?;
        assert_eq!(audible, 'C');
        assert_eq!(confirmation.generation, 2);
        assert!(!confirmation.reconciled);
        Ok(())
    }

    #[test]
    fn lost_reply_recovers_applied_generation_without_replaying() -> Result<()> {
        let exchange = Handoff::default();
        let mut audible = Some(1);
        let result = exchange.submit(None, Duration::ZERO, |request| {
            assert!(exchange.apply(request.generation, |candidate| swap(
                &mut audible,
                candidate
            )));
            assert!(!exchange.apply(request.generation, |_| panic!("duplicate activation")));
            Ok(())
        })?;
        assert!(result.reconciled);
        assert_eq!(audible, None);
        Ok(())
    }

    #[test]
    fn queue_rejection_and_timeout_retire_on_control_thread() -> Result<()> {
        struct Rack(thread::ThreadId);
        impl Drop for Rack {
            fn drop(&mut self) {
                assert_eq!(self.0, thread::current().id());
            }
        }
        let control = thread::current().id();
        let exchange = Handoff::default();
        let mut active = Rack(control);
        assert!(
            exchange
                .submit(Rack(control), Duration::ZERO, |_| anyhow::bail!(
                    "queue full"
                ))
                .is_err()
        );
        let mut pending = None;
        assert!(
            exchange
                .submit(Rack(control), Duration::ZERO, |request| {
                    pending = Some(request);
                    Ok(())
                })
                .is_err()
        );
        thread::scope(|scope| {
            scope.spawn(|| exchange.process(pending.unwrap(), |_| panic!("late callback")));
        });
        exchange.submit(Rack(control), Duration::from_secs(1), |request| {
            thread::scope(|scope| {
                scope.spawn(|| exchange.process(request, |candidate| swap(candidate, &mut active)));
            });
            Ok(())
        })?;
        Ok(())
    }
}
