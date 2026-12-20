//! Keep drafts outside the session menu. Saving uses the same revision check
//! and library notifications as the Desktop performance editor.
#[cfg(test)]
mod tests;

use super::{ControlRequest, ControlResponse, DesktopApp};
use rackforge_performance_api::PerformanceEdit;
use rackforge_surface_runtime::{
    Input,
    small::{SmallScreen, Viewport},
};

impl DesktopApp {
    pub(super) fn pattern_screen(
        &mut self,
        viewport: Viewport,
        input: Option<Input>,
    ) -> SmallScreen {
        if let Some(input) = input {
            let schema = if self.small_patterns.opening(input) {
                let active = self
                    .session
                    .read()
                    .expect("session lock poisoned")
                    .active_instance_id
                    .clone();
                active.and_then(|instance| match self.plugin_parameters(&instance) {
                    ControlResponse::PluginParameters { schema, .. } => Some(schema),
                    _ => None,
                })
            } else {
                None
            };
            let patterns = &self.performance_repository.library().patterns;
            if let Some(pattern) =
                self.small_patterns
                    .apply_input(input, patterns, schema.as_deref())
            {
                let request = ControlRequest::EditPerformance {
                    expected_revision: self.performance_repository.revision(),
                    edit: PerformanceEdit::PutPattern { pattern },
                };
                match self.handle_performance_control(request) {
                    ControlResponse::PerformanceEdited { snapshot } => {
                        self.menu.sync_performance_snapshot(*snapshot);
                        self.small_patterns.complete_save(true);
                    }
                    _ => self.small_patterns.complete_save(false),
                }
            }
        }
        self.small_patterns
            .screen(viewport, &self.performance_repository.library().patterns)
    }
}
