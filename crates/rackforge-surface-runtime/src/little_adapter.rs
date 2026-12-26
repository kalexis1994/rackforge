//! Optional in-process LITTLE fallback for hosts without a packaged driver.
use super::{Input, ScreenUpdate};
use rackforge_controller_api::ControllerProfile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputPhase {
    Press,
    Release,
    Turn,
}

pub trait LittleAdapter: Sync {
    fn profile(&self) -> &'static ControllerProfile;
    fn owns_endpoint(&self, name: &str) -> bool;
    fn is_display_port(&self, name: &str) -> bool;
    fn decode(&self, message: &[u8]) -> Option<(Input, InputPhase)>;
    fn open(&self, port: &str) -> Result<Box<dyn TextDisplay>, String>;
}

/// A host discards the connection after a failed render.
pub trait TextDisplay {
    fn render(&mut self, update: &ScreenUpdate) -> Result<(), String>;
    fn restore_best_effort(&mut self);
}
