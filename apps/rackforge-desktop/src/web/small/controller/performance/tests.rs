use super::*;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};

#[tokio::test]
async fn notes_reach_audio_before_a_frame_and_disconnect_releases_only_this_source() -> Result<()> {
    let (control, _) = crate::web::control_channel();
    let state = crate::web::tests::driver_panel_state(control, true);
    let (audio, packets) = std::sync::mpsc::sync_channel(64);
    *state.injected_midi.lock().unwrap() = Some(audio);
    let surface = Arc::new(crate::small_controls::tests::example_surface(
        "test.performance",
        None,
    ));
    let key = surface.key;
    let (input, mut output) = tokio::io::duplex(2048);
    let mut driver = PerformanceReader::start(BufReader::new(input), state, surface);
    output.write_all(b"{\"performance\":[[144,60,12],[144,64,81],[153,36,112],[176,64,127],[224,1,65],[176,1,90],[128,64,0]]}\n").await?;
    tokio::time::timeout(Duration::from_secs(1), async {
        for expected in [
            [144, 60, 12],
            [144, 64, 81],
            [153, 36, 112],
            [176, 64, 127],
            [224, 1, 65],
            [176, 1, 90],
            [128, 64, 0],
        ] {
            let packet = loop {
                if let Ok(packet) = packets.try_recv() {
                    break packet;
                }
                tokio::task::yield_now().await;
            };
            assert_eq!(packet.data, expected);
            assert_eq!(packet.source, key);
            assert!(!packet.link_only);
        }
    })
    .await?;
    output
        .write_all(b"{\"sequence\":1,\"gestures\":[],\"controls\":[]}\n")
        .await?;
    assert_eq!(driver.next_frame().await?.sequence, 1);
    drop(output);
    assert!(driver.next_frame().await.is_err());
    assert_eq!(
        packets
            .try_iter()
            .map(|packet| packet.data)
            .collect::<Vec<_>>(),
        [
            [176, 64, 0],
            [128, 60, 0],
            [137, 36, 0],
            [224, 0, 64],
            [176, 1, 0]
        ]
    );
    Ok(())
}

#[test]
fn scanner_gap_releases_held_notes_before_new_edges_and_bad_batches_are_atomic() -> Result<()> {
    let (control, _) = crate::web::control_channel();
    let state = crate::web::tests::driver_panel_state(control, true);
    let (audio, packets) = std::sync::mpsc::sync_channel(32);
    *state.injected_midi.lock().unwrap() = Some(audio);
    let profile = Arc::new(crate::small_controls::tests::example_surface(
        "test.gap", None,
    ));
    let mut player = Player {
        state,
        profile,
        held: Default::default(),
    };
    let send = |performance, discontinuity| PerformanceBatch {
        performance,
        discontinuity,
    };
    player.play(send(vec![[144, 48, 63]], false))?;
    assert!(
        player
            .play(send(vec![[144, 50, 10], [240, 0, 0]], true))
            .is_err()
    );
    player.play(send(vec![[144, 52, 96], [144, 52, 0]], true))?;
    drop(player);
    assert_eq!(
        packets.try_iter().map(|p| p.data).collect::<Vec<_>>(),
        [[144, 48, 63], [128, 48, 0], [144, 52, 96], [144, 52, 0]]
    );
    Ok(())
}
