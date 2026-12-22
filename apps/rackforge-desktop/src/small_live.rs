//! All connected SMALL sources share the confirmed session header.
use super::{DesktopApp, web::SmallTarget};
use rackforge_surface_runtime::{
    Input,
    small::{SmallScreen, StageHeader, Viewport},
};
use std::time::Instant;

impl DesktopApp {
    /// Screen edits report the accepted value, including any plugin rounding.
    #[cfg(desktop_host)]
    pub(super) fn show_small_parameter(&mut self, instance_id: &str, index: u32, value: f64) {
        let Some(plugin) = self.plugins.iter().find(|p| p.instance_id == instance_id) else {
            return;
        };
        let schema = plugin.runtime.parameters();
        let Some(parameter) = schema.parameters.iter().find(|p| p.index == index) else {
            return;
        };
        let position =
            rackforge_core::parameter_link::normalize_parameter_value(&parameter.kind, value);
        let feedback = super::ControlFeedback::parameter(
            parameter,
            schema.display_decimals,
            value,
            position,
            None,
            false,
        );
        let header = rackforge_surface_runtime::parameter_touch_header(
            parameter,
            value,
            schema.display_decimals,
            None,
            None,
        );
        self.show_controller_host_value(header, feedback);
    }

    fn apply_small_session_input(&mut self, input: Input) {
        let target = self.menu.parameter_target_instance_id().map(str::to_owned);
        self.menu.apply_small_input(input, |id| {
            self.plugins
                .iter()
                .find(|p| p.instance_id == id)
                .and_then(|p| p.small_interface.as_ref())
        });
        self.finish_menu_input(target);
    }

    pub(super) fn apply_small_gestures(
        &mut self,
        target: SmallTarget,
        viewport: Viewport,
        inputs: &[Input],
    ) -> SmallScreen {
        let Some((&last, previous)) = inputs.split_last() else {
            return self.small_live_screen(target, viewport, None);
        };
        for &input in previous {
            if target == SmallTarget::Session {
                self.apply_small_session_input(input);
            } else {
                self.small_live_screen(target, viewport, Some(input));
            }
        }
        self.small_live_screen(target, viewport, Some(last))
    }

    pub(super) fn small_live_screen(
        &mut self,
        target: SmallTarget,
        viewport: Viewport,
        input: Option<Input>,
    ) -> SmallScreen {
        let mut screen = self.small_content(target, viewport, input);
        screen.stage = Some(
            self.web_servers
                .controller_stage(self.small_stage(), viewport),
        );
        screen
    }

    pub(super) fn small_stage(&self) -> StageHeader {
        let session = self.session.read().expect("session lock poisoned");
        let mut stage =
            StageHeader::from_session(&session, self.performance_repository.library(), |id| {
                self.plugins
                    .iter()
                    .find(|plugin| plugin.instance_id == id.as_str())
                    .and_then(|plugin| plugin.selected_host_preset.as_deref())
            });
        if let StageHeader::Live { name } = &mut stage
            && let Some(preview) = &self.previewed_rack_name
        {
            *name = Some(preview.clone());
        }
        stage
    }

    fn small_content(
        &mut self,
        target: SmallTarget,
        viewport: Viewport,
        input: Option<Input>,
    ) -> SmallScreen {
        let mut screen = match target {
            SmallTarget::Session => {
                #[cfg(desktop_host)]
                self.refresh_small_readback();
                if let Some(input) = input {
                    self.apply_small_session_input(input);
                }
                let mut screen = self.menu.render_small_with_interface(viewport, |target| {
                    self.plugins
                        .iter()
                        .find(|plugin| plugin.instance_id == target)
                        .and_then(|plugin| plugin.small_interface.as_ref())
                });
                if self
                    .password_visible_until
                    .is_none_or(|end| Instant::now() >= end)
                {
                    screen.mask_password_cursor();
                }
                screen
            }
            SmallTarget::Patterns => self.pattern_screen(viewport, input),
            SmallTarget::Effects => self.small_effects(viewport, input),
            SmallTarget::Mixer => self.small_mixer(viewport, input),
            SmallTarget::Clips => {
                #[cfg(desktop_host)]
                {
                    super::live_clips::screen(
                        self.audio.as_ref(),
                        &mut self.clip_launcher,
                        viewport,
                        input,
                    )
                }
                #[cfg(not(desktop_host))]
                {
                    rackforge_surface_runtime::small::ClipLauncher::unavailable(
                        viewport, "NO AUDIO",
                    )
                }
            }
        };
        #[cfg(desktop_host)]
        if self
            .controller_header_restore_at
            .is_some_and(|end| Instant::now() < end)
        {
            screen.feedback.clone_from(&self.small_feedback);
        }
        screen
    }

    fn small_effects(&mut self, viewport: Viewport, input: Option<Input>) -> SmallScreen {
        #[cfg(desktop_host)]
        if let Some(audio) = self.audio.as_mut() {
            return audio.effects_screen(viewport, input);
        }
        rackforge_surface_runtime::small::EffectsPanel::offline(viewport)
    }

    fn small_mixer(&self, viewport: Viewport, input: Option<Input>) -> SmallScreen {
        #[cfg(desktop_host)]
        if let Some(mixer) = self.live_mixer.borrow_mut().as_mut() {
            return mixer.screen(viewport, input);
        }
        rackforge_surface_runtime::small::Mixer::offline(viewport)
    }
}
