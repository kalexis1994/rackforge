//! Browser transport for the bundled Arturia `.rfcontroller`.
//!
//! The browser owns Web MIDI handles, but the controller state machine stays
//! here beside the browser host.  This reuses the same LITTLE menu and SysEx
//! renderer as the native hosts; JavaScript only forwards bytes and executes
//! the returned output plans.

use keylab_essential_mk3::protocol as keylab_protocol;
use rackforge_plugin_api::ParameterSchema;
use rackforge_session_api::{
    RackForgeParameterMapper, RackForgeParameterValue, SessionState, SurfaceMode,
    rackforge_parameter_input, semantic_control_input, semantic_control_little_header,
};
use rackforge_surface_runtime::{
    ActiveMode, Input, Menu, MenuCommand, PlayPlugin, PlayPreset, PlaySound, Screen,
};
use serde::Serialize;
use std::time::{Duration, Instant};

const LONG_PRESS: Duration = Duration::from_millis(650);
const PART_LONG_PRESS: Duration = Duration::from_millis(1_500);
const HOME_CHORD_WINDOW: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Serialize)]
pub struct BrowserControllerOutput {
    pub bytes: Vec<u8>,
    pub settle_after_ms: u16,
}

pub fn restore_plan() -> Vec<BrowserControllerOutput> {
    keylab_protocol::restore_messages()
        .unwrap_or_default()
        .into_iter()
        .map(|message| BrowserControllerOutput {
            bytes: message.bytes,
            settle_after_ms: message.settle_after_ms,
        })
        .collect()
}

#[derive(Debug)]
pub enum BrowserControllerAction {
    Menu(MenuCommand),
    RackForgeParameter(RackForgeParameterValue),
}

#[derive(Debug, Default)]
pub struct BrowserControllerOutcome {
    pub consumed: bool,
    pub actions: Vec<BrowserControllerAction>,
}

#[derive(Clone, Copy, Debug)]
struct HeldButton {
    pressed_at: Instant,
    long_emitted: bool,
}

#[derive(Debug, Default)]
struct GestureTracker {
    held: [Option<HeldButton>; 5],
    home_chord_emitted: bool,
}

impl GestureTracker {
    fn press(&mut self, input: Input, now: Instant) -> bool {
        let Some(index) = gesture_index(input) else {
            return false;
        };
        self.held[index].get_or_insert(HeldButton {
            pressed_at: now,
            long_emitted: false,
        });
        true
    }

    fn release(&mut self, input: Input, now: Instant) -> Option<Input> {
        let index = gesture_index(input)?;
        let held = self.held[index].take()?;
        let result = if held.long_emitted {
            None
        } else if now.saturating_duration_since(held.pressed_at) >= threshold(input) {
            input.long_press()
        } else {
            Some(input)
        };
        if self.held.iter().all(Option::is_none) {
            self.home_chord_emitted = false;
        }
        result
    }

    fn poll(&mut self, now: Instant) -> Vec<Input> {
        let mut result = Vec::new();
        if !self.home_chord_emitted
            && let (Some(ok), Some(back)) = (self.held[0], self.held[3])
        {
            let separation = if ok.pressed_at >= back.pressed_at {
                ok.pressed_at.duration_since(back.pressed_at)
            } else {
                back.pressed_at.duration_since(ok.pressed_at)
            };
            let started = ok.pressed_at.max(back.pressed_at);
            if separation <= HOME_CHORD_WINDOW
                && now.saturating_duration_since(started) >= LONG_PRESS
            {
                self.home_chord_emitted = true;
                self.held[0].as_mut().expect("OK is held").long_emitted = true;
                self.held[3].as_mut().expect("BACK is held").long_emitted = true;
                result.push(Input::HomeChord);
            }
        }
        for (index, held) in self.held.iter_mut().enumerate() {
            let Some(held) = held else { continue };
            let input = [
                Input::Button1,
                Input::Button2,
                Input::Button3,
                Input::Button4,
                Input::KeyboardParts,
            ][index];
            if !held.long_emitted
                && now.saturating_duration_since(held.pressed_at) >= threshold(input)
            {
                held.long_emitted = true;
                result.push(
                    input
                        .long_press()
                        .expect("tracked button has a long gesture"),
                );
            }
        }
        result
    }
}

fn threshold(input: Input) -> Duration {
    if input == Input::KeyboardParts {
        PART_LONG_PRESS
    } else {
        LONG_PRESS
    }
}

fn gesture_index(input: Input) -> Option<usize> {
    match input {
        Input::Button1 => Some(0),
        Input::Button2 => Some(1),
        Input::Button3 => Some(2),
        Input::Button4 => Some(3),
        Input::KeyboardParts => Some(4),
        _ => None,
    }
}

#[derive(Debug, Default)]
pub struct BrowserKeyLabController {
    menu: Menu,
    connected: bool,
    small: bool,
    last_screen: Option<Screen>,
    output: Vec<BrowserControllerOutput>,
    gestures: GestureTracker,
    parameter_mapper: RackForgeParameterMapper,
    /// Which plugins the menu was last given, and which of them was sounding.
    ///
    /// Handing the menu its list again resets the browsing cursor to whatever
    /// is active, which is right when the catalog changes and wrong the rest
    /// of the time. This host syncs from the audio callback, so without this
    /// the list was re-seeded every block: the player turned the encoder and
    /// the selection snapped back before the screen could show it.
    plugin_list_signature: Option<String>,
}

impl BrowserKeyLabController {
    pub fn sync(&mut self, session: &SessionState) {
        self.menu.sync_active_mode(match session.active_mode {
            SurfaceMode::Idle => ActiveMode::Idle,
            SurfaceMode::Live => ActiveMode::Live,
            SurfaceMode::Play => ActiveMode::Play,
        });
        self.parameter_mapper
            .sync_master_level(session.master_level);
        self.parameter_mapper.sync_master_pan(session.master_pan);
        let signature = session
            .instances
            .iter()
            .map(|instance| instance.instance_id.as_str())
            .chain(session.active_instance_id.as_ref().map(|id| id.as_str()))
            .collect::<Vec<_>>()
            .join("\u{1f}");
        if self.plugin_list_signature.as_deref() != Some(signature.as_str()) {
            self.plugin_list_signature = Some(signature);
            self.set_play_plugins(session);
        }
        if let Some(active) = session.active_instance() {
            let sounds = active
                .sounds
                .iter()
                .map(|sound| {
                    PlaySound::new(
                        &sound.id,
                        &sound.name,
                        sound.bank.as_deref().unwrap_or("factory"),
                        sound.detail.as_deref().unwrap_or(" "),
                    )
                    .editable(sound.editable)
                })
                .collect();
            self.menu.sync_active_plugin(
                active.instance_id.as_str(),
                &active.plugin_id,
                &active.plugin_name,
                sounds,
                active.selected_sound_id.as_deref(),
            );
        }
        self.queue_current_screen(false);
    }

    fn set_play_plugins(&mut self, session: &SessionState) {
        self.menu.set_play_plugins(
            session
                .instances
                .iter()
                .map(|instance| {
                    PlayPlugin::new(
                        instance.instance_id.as_str(),
                        &instance.plugin_id,
                        &instance.plugin_name,
                    )
                    .short_name(if instance.plugin_short_name.is_empty() {
                        &instance.plugin_name
                    } else {
                        &instance.plugin_short_name
                    })
                    .config_available(instance.config_available)
                })
                .collect(),
            session.active_instance_id.as_ref().map(|id| id.as_str()),
        );
    }

    pub fn set_plugin_presets(&mut self, presets: Vec<PlayPreset>) {
        self.menu.set_plugin_presets(presets, None);
        self.queue_current_screen(false);
    }

    pub fn complete_plugin_preset_load(&mut self, preset_id: &str) {
        self.menu.complete_plugin_preset_load(preset_id);
    }

    pub fn complete_plugin_preset_save(
        &mut self,
        result: Result<(PlayPreset, Vec<PlayPreset>), String>,
    ) {
        self.menu.complete_plugin_preset_save(result);
        self.queue_current_screen(false);
    }

    pub fn set_plugin_parameters(
        &mut self,
        schema: ParameterSchema,
        values: impl IntoIterator<Item = (u32, f64)>,
    ) {
        self.menu.sync_plugin_parameters(schema, values);
        self.queue_current_screen(false);
    }

    pub fn complete_plugin_parameter_set(&mut self, parameter_index: u32, value: f64) {
        self.menu
            .complete_plugin_parameter_set(parameter_index, value);
        self.queue_current_screen(false);
    }

    pub fn is_small(&self) -> bool {
        self.small
    }

    pub fn small_input(&mut self, code: u8) -> Option<BrowserControllerAction> {
        use Input::*;
        if !self.small {
            self.small = true;
            self.menu.show_small_active_mode();
        }
        let inputs = [
            Button1,
            Button2,
            Button3,
            Button4,
            Button1Long,
            Button2Long,
            Button3Long,
            Button4Long,
            EncoderPress,
            EncoderLeft,
            EncoderRight,
        ];
        if code == 12 {
            self.menu.open_small_programs();
        } else if let Some(&input) = inputs.get(usize::from(code).wrapping_sub(1)) {
            self.menu.apply_small_input(input, |_| None);
        }
        self.menu.take_command().map(BrowserControllerAction::Menu)
    }

    pub fn small_frame(&self, frame: &mut [u8; 1036]) {
        use rackforge_surface_runtime::small::{PixelFormat, RetainedSurface, SoftKey};
        let screen = self.menu.render_small();
        let lights = screen.keys.map(SoftKey::light);
        frame[1024..].copy_from_slice(lights.as_flattened());
        // The worklet has one surface. Rasterize only when its contents change.
        thread_local! {
            static LCD: std::cell::RefCell<Option<RetainedSurface>> = const { std::cell::RefCell::new(None) };
        }
        LCD.with(|lcd| {
            let mut lcd = lcd.borrow_mut();
            let surface = if let Some(surface) = lcd.as_mut() {
                surface.update(screen, PixelFormat::MonoPages);
                surface
            } else {
                lcd.insert(RetainedSurface::new(screen, PixelFormat::MonoPages))
            };
            frame[..1024].copy_from_slice(surface.pixels());
        });
    }

    pub fn connect(&mut self) {
        self.small = false;
        if self.connected {
            return;
        }
        self.connected = true;
        self.last_screen = None;
        self.queue_messages(keylab_protocol::acquire_messages());
        self.queue_current_screen(true);
    }

    pub fn disconnect(&mut self) {
        if self.small {
            self.parameter_mapper.reset_physical_anchors();
        }
        self.small = false;
        if !self.connected {
            return;
        }
        self.queue_messages(keylab_protocol::restore_messages());
        self.connected = false;
        self.last_screen = None;
        self.gestures = GestureTracker::default();
        self.parameter_mapper.reset_physical_anchors();
    }

    pub fn set_ambient_color(&mut self, rgb: [u8; 3]) {
        keylab_protocol::set_ambient_led_rgb([rgb[0] >> 1, rgb[1] >> 1, rgb[2] >> 1]);
        if self.connected {
            self.queue_messages(keylab_protocol::ambient_repaint_messages());
            self.last_screen = None;
            self.queue_current_screen(true);
        }
    }

    pub fn handle_midi(&mut self, message: &[u8]) -> BrowserControllerOutcome {
        let profile = keylab_essential_mk3::controller::package_profile();
        if let Some(input) = profile
            .semantic_profile
            .as_ref()
            .and_then(|profile| rackforge_parameter_input(profile, message))
        {
            let mut outcome = BrowserControllerOutcome {
                consumed: true,
                actions: Vec::new(),
            };
            let parameter = self
                .parameter_mapper
                .apply(input, rackforge_session_api::MasterPan::CENTER);
            if let Some(value) = parameter {
                self.queue_messages(keylab_protocol::transient_header_messages(
                    &value.little_header(),
                ));
                outcome
                    .actions
                    .push(BrowserControllerAction::RackForgeParameter(value));
            }
            return outcome;
        }
        if let Some(input) = profile
            .semantic_profile
            .as_ref()
            .and_then(|profile| semantic_control_input(profile, message))
        {
            self.queue_messages(keylab_protocol::transient_header_messages(
                &semantic_control_little_header(&input),
            ));
            return BrowserControllerOutcome {
                consumed: false,
                actions: Vec::new(),
            };
        }
        let Some(event) = keylab_protocol::parse_input(message) else {
            return BrowserControllerOutcome::default();
        };
        let mut outcome = BrowserControllerOutcome {
            consumed: true,
            actions: Vec::new(),
        };
        match event {
            keylab_protocol::ControllerEvent::Surface { input, phase } => {
                use keylab_protocol::InputPhase;
                let now = Instant::now();
                let navigation = match phase {
                    InputPhase::Press if self.gestures.press(input, now) => {
                        if self.menu.set_button_pressed(input, true) {
                            self.queue_current_screen(true);
                        }
                        None
                    }
                    InputPhase::Release => {
                        let navigation = self.gestures.release(input, now);
                        if self.menu.set_button_pressed(input, false) {
                            self.queue_current_screen(true);
                        }
                        navigation
                    }
                    InputPhase::Turn => Some(input),
                    InputPhase::Press => Some(input),
                };
                if let Some(input) = navigation {
                    self.apply_input(input, &mut outcome.actions);
                }
            }
        }
        outcome
    }

    pub fn poll(&mut self) -> Vec<BrowserControllerAction> {
        let mut actions = Vec::new();
        for input in self.gestures.poll(Instant::now()) {
            self.apply_input(input, &mut actions);
        }
        actions
    }

    /// Finishes the navigation requested by a long BACK gesture.
    ///
    /// The menu deliberately waits for the host to confirm the activation so
    /// it can focus the canonical program returned by the runtime. Native
    /// hosts already perform this acknowledgement; without it the browser
    /// changed the session while LITTLE remained on its previous screen.
    pub fn complete_return_to_active_mode(
        &mut self,
        mode: ActiveMode,
        selected_sound_id: Option<&str>,
    ) {
        self.menu
            .complete_return_to_active_mode(mode, selected_sound_id);
        self.queue_current_screen(true);
    }

    pub fn has_output(&self) -> bool {
        !self.output.is_empty()
    }

    pub fn drain_output(&mut self) -> Vec<BrowserControllerOutput> {
        std::mem::take(&mut self.output)
    }

    fn apply_input(&mut self, input: Input, actions: &mut Vec<BrowserControllerAction>) {
        let screen = self.menu.apply_input_and_render(input);
        self.queue_screen(screen, true);
        if let Some(command) = self.menu.take_command() {
            actions.push(BrowserControllerAction::Menu(command));
        }
    }

    fn queue_current_screen(&mut self, force: bool) {
        self.queue_screen(self.menu.render(), force);
    }

    fn queue_screen(&mut self, screen: Screen, force: bool) {
        if !self.connected || (!force && self.last_screen.as_ref() == Some(&screen)) {
            return;
        }
        self.last_screen = Some(screen.clone());
        self.queue_messages(keylab_protocol::render_messages(&screen));
    }

    fn queue_messages(&mut self, messages: Result<Vec<keylab_protocol::OutboundMessage>, String>) {
        if self.small {
            return;
        }
        let Ok(messages) = messages else { return };
        self.output
            .extend(messages.into_iter().map(|message| BrowserControllerOutput {
                bytes: message.bytes,
                settle_after_ms: message.settle_after_ms,
            }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_back_is_emitted_only_on_release() {
        let mut gestures = GestureTracker::default();
        let now = Instant::now();
        assert!(gestures.press(Input::Button4, now));
        assert!(gestures.poll(now + Duration::from_millis(200)).is_empty());
        assert_eq!(
            gestures.release(Input::Button4, now + Duration::from_millis(200)),
            Some(Input::Button4)
        );
    }

    #[test]
    fn the_emergency_chord_wins_over_individual_long_presses() {
        let mut gestures = GestureTracker::default();
        let now = Instant::now();
        gestures.press(Input::Button1, now);
        gestures.press(Input::Button4, now + Duration::from_millis(20));
        assert_eq!(
            gestures.poll(now + LONG_PRESS + Duration::from_millis(20)),
            vec![Input::HomeChord]
        );
    }

    #[test]
    fn long_back_is_emitted_once_while_the_button_is_still_held() {
        let mut gestures = GestureTracker::default();
        let now = Instant::now();
        assert!(gestures.press(Input::Button4, now));
        assert_eq!(gestures.poll(now + LONG_PRESS), vec![Input::Button4Long]);
        assert!(
            gestures
                .poll(now + LONG_PRESS + Duration::from_secs(1))
                .is_empty()
        );
        assert_eq!(
            gestures.release(Input::Button4, now + LONG_PRESS + Duration::from_secs(2)),
            None
        );
    }

    #[test]
    fn fader_nine_reaches_instrument_maps() {
        let mut controller = BrowserKeyLabController::default();
        let outcome = controller.handle_midi(&[0xb0, 113, 127]);
        assert!(!outcome.consumed);
        assert!(outcome.actions.is_empty());
    }

    #[test]
    fn small_surface_renders_without_little_messages() {
        let mut controller = BrowserKeyLabController::default();
        controller.small_input(0);
        let mut frame = [0; 1036];
        controller.small_frame(&mut frame);
        assert!(frame[..1024].iter().any(|&pixel| pixel != 0));
        controller.small_input(11);
        controller.small_frame(&mut frame);
        assert!(!controller.has_output());
        controller.disconnect();
        assert!(!controller.is_small());
    }

    #[test]
    fn encoder_nine_anchors_before_changing_volume() {
        let mut controller = BrowserKeyLabController::default();
        controller
            .parameter_mapper
            .sync_master_level(rackforge_session_api::MasterLevel::new(500).unwrap());
        assert!(controller.handle_midi(&[0xb0, 104, 90]).actions.is_empty());
        assert!(matches!(
            controller.handle_midi(&[0xb0, 104, 100]).actions.as_slice(),
            [BrowserControllerAction::RackForgeParameter(
                RackForgeParameterValue::MasterLevel(level)
            )] if level.get() == 578
        ));
    }

    #[test]
    fn plugin_semantic_feedback_does_not_consume_the_midi_message() {
        let mut controller = BrowserKeyLabController::default();
        let outcome = controller.handle_midi(&[0xb0, 109, 96]);
        assert!(!outcome.consumed);
        assert!(outcome.actions.is_empty());
        assert!(controller.has_output());
    }

    fn instance(id: &str, name: &str) -> rackforge_session_api::PluginInstanceState {
        rackforge_session_api::PluginInstanceState {
            instance_id: rackforge_session_api::InstanceId::new(id).unwrap(),
            plugin_id: id.to_owned(),
            plugin_name: name.to_owned(),
            plugin_short_name: name.to_owned(),
            ui_layouts: vec!["little@1".into()],
            config_available: false,
            effect: false,
            banks: Vec::new(),
            sounds: Vec::new(),
            selected_sound_id: None,
        }
    }

    fn session_with_two_plugins() -> SessionState {
        let mut session =
            SessionState::new(rackforge_session_api::SessionId::new("session.test").unwrap());
        session.active_mode = SurfaceMode::Play;
        session.instances = vec![
            instance("org.rackforge.one", "One"),
            instance("org.rackforge.two", "Two"),
        ];
        session.active_instance_id =
            Some(rackforge_session_api::InstanceId::new("org.rackforge.one").unwrap());
        session
    }

    /// This host syncs the controller from the audio callback, so `sync` runs
    /// hundreds of times a second. Handing the menu its plugin list again
    /// resets the browsing cursor to whatever is sounding, which turned every
    /// attempt to browse into the selection snapping straight back. The list
    /// is re-seeded when it changes and left alone when it does not.
    #[test]
    fn an_unchanged_session_does_not_reseed_the_plugin_list() {
        let mut controller = BrowserKeyLabController::default();
        controller.connect();
        let session = session_with_two_plugins();

        controller.sync(&session);
        // Walk to the plugin list the way a player does: PLAY, then in.
        controller.menu.apply_input(Input::EncoderRight);
        controller.menu.apply_input(Input::Button1);
        assert_eq!(controller.menu.render().line_1.trim(), "One");

        // Browse to the other one, and let the audio callback sync again with
        // a session nothing has touched.
        controller.menu.apply_input(Input::EncoderRight);
        assert_eq!(controller.menu.render().line_1.trim(), "Two");
        controller.sync(&session);
        assert_eq!(
            controller.menu.render().line_1.trim(),
            "Two",
            "a sync that changed nothing pulled the selection back to what was sounding"
        );

        // What is sounding changing is exactly when the cursor should follow.
        let seeded = controller.plugin_list_signature.clone();
        let mut moved = session.clone();
        moved.active_instance_id =
            Some(rackforge_session_api::InstanceId::new("org.rackforge.two").unwrap());
        controller.sync(&moved);
        assert_ne!(
            controller.plugin_list_signature, seeded,
            "the menu was not told the sounding instrument had changed"
        );
    }

    #[test]
    fn browser_release_plan_clears_little_before_returning_to_arturia() {
        let plan = restore_plan();
        assert!(plan.len() > 3);
        assert_eq!(plan[plan.len() - 3].bytes, keylab_protocol::CLEAR_SCREEN);
        assert_eq!(plan[plan.len() - 2].bytes, keylab_protocol::DISCONNECT);
        assert_eq!(
            plan.last().unwrap().bytes,
            keylab_protocol::select_preset(0).unwrap()
        );
    }
}
