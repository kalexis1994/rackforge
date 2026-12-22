use super::*;
use std::future::pending;

fn display(version: &str) -> Display {
    Display {
        version: version.to_owned(),
        port: Some("Example MIDI".to_owned()),
    }
}

#[tokio::test]
async fn each_package_gets_one_worker_and_unchanged_links_stay_live() {
    let mut workers = Workers::new();
    let mut launches = vec![];
    let mut start = |id, port| {
        launches.push((id, port));
        tokio::spawn(pending())
    };
    let devices = BTreeMap::from([
        ("one".into(), display("1")),
        (
            "two".into(),
            Display {
                port: None,
                ..display("1")
            },
        ),
    ]);
    reconcile(&mut workers, devices.clone(), &mut start);
    let original = workers["one"].task.abort_handle();
    let second = workers["two"].task.abort_handle();
    reconcile(&mut workers, devices.clone(), &mut start);
    assert_eq!(workers["one"].task.id(), original.id());
    let mut updated = devices;
    updated.insert("one".into(), display("2"));
    reconcile(&mut workers, updated, &mut start);
    tokio::task::yield_now().await;
    assert!(original.is_finished());
    assert!(!second.is_finished());
    assert_eq!(workers["two"].task.id(), second.id());
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[0].1.as_deref(), Some("Example MIDI"));
    assert_eq!(launches[1].1, None);
    reconcile(&mut workers, BTreeMap::new(), |_, _| unreachable!());
    tokio::task::yield_now().await;
    assert!(second.is_finished());
    assert!(workers.is_empty());
}

#[tokio::test]
async fn idle_supervisor_stops_without_waiting_for_a_controller_or_a_browser() {
    let root = tempfile::tempdir().unwrap();
    let (control, _receiver) = crate::web::control_channel();
    let mut state = crate::web::tests::driver_panel_state(control, true);
    state.controllers_root = root.path().join("controllers");
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(supervise(state, stopped));
    tokio::task::yield_now().await;
    stop.send(()).unwrap();
    timeout(Duration::from_millis(500), task)
        .await
        .unwrap()
        .unwrap();
}
