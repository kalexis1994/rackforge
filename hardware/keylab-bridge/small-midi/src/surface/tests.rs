use super::*;
use crate::panel_protocol::*;

#[test]
fn light_patterns_follow_device_time_and_keep_soft_keys_automatic() -> Result<()> {
    let shipped = Profile::parse(include_str!("../../surface.txt"))?;
    for down in [0, 1 << 20, 1 << 21, 1 << 22] {
        let colors = shipped.colors(0, down);
        assert_eq!(colors[20..23], [INHERIT; 3]);
        assert_eq!(colors[24], INHERIT);
    }
    let assigned = Profile::parse("light play = pressed 002A12 00FF66")?;
    assert_eq!(assigned.colors(0, 1 << 21)[21], [0, 63, 25]);
    let profile = Profile::parse(
        "light pad1 = blink FF0000 400\nlight pad2 = pulse 00FF00 1000\nlight pad3 = fade 0000FF FF0000 600",
    )?;
    assert_eq!(profile.colors(0, 0)[28], [63, 0, 0]);
    assert_eq!(profile.colors(200, 0)[28], [0; 3]);
    assert_eq!(profile.colors(500, 0)[29], [0, 63, 0]);
    assert_eq!(profile.colors(0, 0)[30], [0, 0, 63]);
    assert_eq!(profile.colors(300, 0)[30], [63, 0, 0]);
    assert!(valid_frame(profile.colors(u32::MAX, 0).as_flattened()));
    Ok(())
}

#[test]
fn ordered_chords_consume_the_modifier_and_holds_never_repeat_as_taps() -> Result<()> {
    let profile = Profile::parse(
        "tap bank = previous\ntap play = confirm\nhold play = back\ntap bank+play = push",
    )?;
    let mut bindings = Bindings::default();
    let mut run = |codes: &[u8]| {
        codes
            .iter()
            .filter_map(|&code| bindings.event(&profile, code))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(&[2, 22, RELEASE | 22, RELEASE | 2]), [9]);
    assert_eq!(run(&[22, HOLD | 22, RELEASE | 22]), [4]);
    assert_eq!(run(&[22, RELEASE | 22, 2, RELEASE | 2]), [1, 2]);
    assert!(run(&[25, 26, 27, 28, 29, RELEASE | 29]).is_empty());
    Ok(())
}

#[test]
fn invalid_live_profiles_are_rejected() {
    for text in [
        "light play = steady FFAA",
        "light pad1 = blink 123456 0",
        "light pad2 = pressed FFBB00 00AAFF",
        "light encoder = steady 123456",
        "tap soft1 = push",
        "tap bank+bank = push",
        "tap play = reboot",
        "tap play = back\ntap play = next",
    ] {
        assert!(Profile::parse(text).is_err(), "{text}");
    }
}

#[test]
fn malformed_or_lossy_reports_do_not_trigger_bindings() {
    let mut report = [0; 25];
    report[..6].copy_from_slice(b"RF\x01\x09\x13\0");
    report[24] = 1;
    assert!(Snapshot::parse(&report).is_ok());
    for code in [0, 30, 64, 128, 193] {
        report[24] = code;
        assert!(Snapshot::parse(&report).is_err());
    }
    report[24] = 1;
    report[22] = 1;
    assert!(Snapshot::parse(&report).is_err());
    assert!(Snapshot::parse(&[0; 6]).is_err());
}

#[test]
fn dark_keys_override_a_steady_light_without_changing_the_transport() {
    let mut colors = [[12, 34, 56]; LAMP_COUNT];
    respect_inactive_keys(&mut colors, &[1, 1, 1, 0, 0, 0, 1, 1, 1, 0, 0, 0]);
    assert_eq!(
        colors[24..28],
        [[12, 34, 56], INHERIT, [12, 34, 56], INHERIT]
    );
    assert_eq!(colors[23], [12, 34, 56]);
}
