use super::{
    Body, Change, PixelFormat, RetainedSurface, Role, Severity, SoftKey, Viewport,
    gallery::{example, example_rack},
};
use crate::{Input, Menu, MenuCommand, Page, PerformanceDraft, PerformanceEdit, UpdatePhase};
use std::time::Duration;

#[test]
fn performance_decisions_show_the_exact_host_action_without_running_it() {
    let mut menu = Menu {
        performance_draft: Some(PerformanceDraft::Rack(example_rack())),
        performance_dirty: true,
        ..Menu::default()
    };
    menu.leave_performance_editor();
    assert_eq!(menu.render_small().keys[0], SoftKey::Save);
    menu.apply_input(Input::EncoderRight);
    let discard = menu.render_small();
    assert_eq!(discard.keys[0], SoftKey::Discard);
    assert!(discard.description().contains("Studio"));
    assert!(menu.take_command().is_none());
    menu.apply_input(Input::Button4);
    assert_eq!(menu.page, Page::ConfigRackEditor);
    menu.page = Page::PerformanceDelete;
    menu.performance_confirm = crate::delete_confirmation();
    assert_eq!(menu.render_small().keys[0], SoftKey::Delete);
    menu.apply_input(Input::Button3);
    assert_eq!(menu.render_small().keys[0], SoftKey::Cancel);
    menu.apply_input(Input::Button1);
    assert!(menu.take_command().is_none());
    assert!(menu.performance_draft.is_some());
    menu.page = Page::PerformanceDelete;
    menu.apply_input(Input::Button2);
    menu.apply_input(Input::EncoderPress);
    assert!(matches!(
        menu.take_command(),
        Some(MenuCommand::EditPerformance {
            edit: PerformanceEdit::DeleteRack { .. },
            ..
        })
    ));
    assert!(menu.render_small().is_animated());
}

#[test]
fn update_selection_defaults_to_cancel_and_retry_runs_the_existing_command() {
    let mut menu = Menu {
        page: Page::SystemUpdate,
        ..Menu::default()
    };
    menu.software.phase = UpdatePhase::Available;
    menu.software.can_install = true;
    menu.software.available = Some(rackforge_platform_api::updates::ReleaseOffer {
        version: "2.1.0".into(),
        notes: String::new(),
        download_bytes: 100,
    });
    menu.apply_input(Input::EncoderPress);
    assert_eq!(menu.render_small().keys[0], SoftKey::Cancel);
    menu.apply_input(Input::EncoderRight);
    assert_eq!(menu.render_small().keys[0], SoftKey::Install);
    menu.apply_input(Input::Button4);
    assert!(menu.take_command().is_none());
    menu.software.phase = UpdatePhase::Failed;
    assert_eq!(menu.render_small().keys[0], SoftKey::Retry);
    menu.apply_input(Input::Button1);
    assert_eq!(menu.take_command(), Some(MenuCommand::CheckSoftwareUpdates));
    let loading = menu.render_small();
    assert!(loading.is_animated());
    assert_eq!(loading.keys[3], SoftKey::Back);
}

#[test]
fn busy_and_result_screens_expose_only_supported_shortcuts() {
    let mut menu = Menu::default();
    menu.begin_audio_busy();
    assert_eq!(menu.render_small().keys, [SoftKey::Unavailable; 4]);
    menu.begin_wifi_busy("SCANNING");
    let busy = menu.render_small();
    assert!(busy.description().contains("SCANNING"));
    assert_eq!(busy.keys, [SoftKey::Unavailable; 4]);
    menu.complete_wifi_result(false, "No network found");
    let screen = menu.render_small();
    let Body::Modal(ref modal) = screen.body else {
        panic!()
    };
    assert_eq!(modal.severity, Severity::Error);
    assert_eq!(
        screen.keys,
        [
            SoftKey::Confirm,
            SoftKey::Unavailable,
            SoftKey::Unavailable,
            SoftKey::Back
        ]
    );
    menu.apply_input(Input::EncoderPress);
    assert_eq!(menu.page, Page::SystemWifiNetworks);
}

#[test]
fn sampling_the_spinner_does_not_advance_the_menu_or_repaint_between_steps() {
    let mut menu = Menu::default();
    menu.begin_wifi_busy("CONNECTING");
    let original = menu.render();
    let mut screen = menu.render_small();
    let mut frame = RetainedSurface::new(screen.clone(), PixelFormat::MonoPages);
    screen.set_animation_time(Duration::from_millis(79));
    assert_eq!(
        frame.update(screen.clone(), PixelFormat::MonoPages),
        Change::Unchanged
    );
    screen.set_animation_time(Duration::from_millis(80));
    assert_eq!(
        frame.update(screen.clone(), PixelFormat::MonoPages),
        Change::Repainted
    );
    screen.set_animation_time(Duration::from_millis(960));
    assert_eq!(screen, menu.render_small());
    assert_eq!(original, menu.render());
    assert!(menu.take_command().is_none());
}

#[test]
fn twelve_spinner_steps_remain_distinct_without_color_at_every_size() {
    let gallery = example("Spinner");
    for (w, h) in [
        (64, 32),
        (96, 32),
        (96, 40),
        (128, 64),
        (160, 80),
        (240, 128),
        (320, 240),
    ] {
        let viewport = Viewport::new(w, h).unwrap();
        let mut screen = gallery.screen(viewport);
        let mut frames = std::collections::HashSet::new();
        for step in 0..12 {
            screen.set_animation_time(Duration::from_millis(step * 80));
            assert!(
                frames.insert(screen.artwork().encode(PixelFormat::MonoPages)),
                "{w} x {h} step {step}"
            );
        }
    }
}

#[test]
fn local_gallery_decisions_end_in_a_result_or_return_without_side_effects() {
    let mut demo = example("Unsaved");
    demo.apply_input(Input::Button1);
    let Body::Modal(modal) = demo.screen(Viewport::KEYLAB).body else {
        panic!()
    };
    assert_eq!(modal.severity, Severity::Success);
    demo.apply_input(Input::EncoderPress);
    assert_eq!(demo.screen(Viewport::KEYLAB).title, "COMPONENTS");
    let mut error = example("Error");
    error.apply_input(Input::EncoderPress);
    assert!(error.screen(Viewport::KEYLAB).is_animated());
    error.apply_input(Input::Button4);
    assert_eq!(error.screen(Viewport::KEYLAB).title, "COMPONENTS");
}

#[test]
fn dialog_selections_keep_visible_contrast_across_layout_breakpoints() {
    for label in ["Unsaved", "Delete"] {
        let mut gallery = example(label);
        for (w, h) in [
            (64, 32),
            (64, 62),
            (96, 47),
            (97, 48),
            (104, 55),
            (128, 64),
            (180, 91),
            (241, 128),
            (320, 240),
            (1024, 512),
        ] {
            let viewport = Viewport::new(w, h).unwrap();
            let grid = viewport.layout();
            let first = gallery.screen(viewport).artwork();
            gallery.apply_input(Input::EncoderRight);
            let second = gallery.screen(viewport).artwork();
            let body = grid.top * grid.scale * w..(grid.top + grid.body) * grid.scale * w;
            assert!(first.roles[body.clone()].contains(&Role::OnFocus));
            assert_ne!(first.roles[body.clone()], second.roles[body]);
            assert_ne!(
                first.encode(PixelFormat::MonoPages),
                second.encode(PixelFormat::MonoPages)
            );
        }
    }
}
