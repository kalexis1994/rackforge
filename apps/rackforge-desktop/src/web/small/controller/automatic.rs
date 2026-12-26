//! Follow enabled controller packages for the lifetime of the local host.
use super::{Cache, Source, Transport, WebState, drive, package};
use rackforge_controller_package::{InstallRecord, PackageStore};
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::{oneshot, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Display {
    version: String,
    port: Option<String>,
}

struct Worker {
    display: Display,
    task: JoinHandle<()>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type Workers = BTreeMap<String, Worker>;

/// Reconcile only when the active records change. Checking the directory
/// must not hash driver binaries on every tick or interrupt other displays.
pub(in crate::web) async fn supervise(state: WebState, stop: oneshot::Receiver<()>) {
    let mut workers = Workers::new();
    let (shutdown, stopping) = watch::channel(());
    tokio::select! {
        _ = stop => {}
        _ = follow_packages(state, &mut workers, stopping) => {}
    }
    // Let connected drivers see EOF and restore their idle display while
    // the runtime can still service their pipes. The host bounds this wait.
    drop(shutdown);
    futures_util::future::join_all(workers.values_mut().map(|worker| &mut worker.task)).await;
}

async fn follow_packages(state: WebState, workers: &mut Workers, stopping: watch::Receiver<()>) {
    let mut inventory: Option<Vec<InstallRecord>> = None;
    loop {
        let root = state.controllers_root.clone();
        let records =
            tokio::task::spawn_blocking(move || PackageStore::new(root).active_records()).await;
        if let Ok(Ok(records)) = records
            && (inventory.as_ref() != Some(&records)
                || workers.values().any(|w| w.task.is_finished()))
            && let Ok(packages) = package::available(state.controllers_root.clone()).await
        {
            #[cfg(desktop_host)]
            crate::small_controls::ports::update(&packages);
            let displays: BTreeMap<_, _> = packages
                .iter()
                .filter_map(|package| {
                    let display = package::display(package)?;
                    Some((
                        package.record.id.clone(),
                        Display {
                            version: package.record.version.clone(),
                            port: display.dedicated_midi_port.clone(),
                        },
                    ))
                })
                .collect();
            state.display_sources.synchronize(displays.keys());
            reconcile(workers, displays, |id, port| {
                tokio::spawn(maintain_session(state.clone(), id, port, stopping.clone()))
            });
            inventory = Some(records);
        }
        sleep(Duration::from_secs(2)).await;
    }
}

fn reconcile(
    workers: &mut Workers,
    displays: BTreeMap<String, Display>,
    mut start: impl FnMut(String, Option<String>) -> JoinHandle<()>,
) {
    workers.retain(|id, worker| {
        displays.get(id) == Some(&worker.display) && !worker.task.is_finished()
    });
    for (id, display) in displays {
        workers.entry(id.clone()).or_insert_with(|| Worker {
            task: start(id, display.port.clone()),
            display,
        });
    }
}

/// A dedicated input is a discovery hint. Never open it here, and leave
/// device discovery to the driver when the platform cannot enumerate it.
async fn port_present(port: Option<&str>) -> bool {
    #[cfg(desktop_host)]
    if let Some(name) = port.map(str::to_owned) {
        return tokio::task::spawn_blocking(move || {
            let Ok(input) = midir::MidiInput::new("RackForge display discovery") else {
                return true;
            };
            input
                .ports()
                .iter()
                .any(|p| input.port_name(p).is_ok_and(|s| s == name))
        })
        .await
        .unwrap_or(true);
    }
    true
}

async fn connect_when_present(state: &WebState, id: &str, port: Option<&str>) -> package::Driver {
    let mut retry_ms = 700;
    loop {
        if !port_present(port).await {
            sleep(Duration::from_secs(1)).await;
            continue;
        }
        let open = package::Driver::open(state.controllers_root.clone(), Some(id), Transport::Usb);
        if let Ok(Ok(driver)) = timeout(Duration::from_secs(5), open).await {
            return driver;
        }
        sleep(Duration::from_millis(retry_ms)).await;
        retry_ms = (retry_ms * 2).min(5000);
    }
}

async fn maintain_session(
    state: WebState,
    id: String,
    port: Option<String>,
    mut stopping: watch::Receiver<()>,
) {
    loop {
        let mut driver = tokio::select! {
            _ = stopping.changed() => return,
            device = connect_when_present(&state, &id, port.as_deref()) => device,
        };
        let cache = Cache::default();
        tokio::select! {
            _ = stopping.changed() => {
                let _ = driver.close().await;
                return;
            }
            _ = drive(&mut driver, &state, &cache, Source::Session) => {}
        }
        drop(driver);
        tokio::select! {
            _ = stopping.changed() => return,
            _ = sleep(Duration::from_millis(700)) => {}
        }
    }
}

#[cfg(test)]
mod tests;
