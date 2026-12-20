//! Local rehearsal of takeover. The live header always follows the engine.
use super::{Control, ControlFeedback, Position, SmallScreen, SoftKey, Viewport, Widget};
use crate::Action;

pub(super) struct PickupExample {
    physical: u8,
    parameter: u8,
}

impl Default for PickupExample {
    fn default() -> Self {
        Self {
            physical: 20,
            parameter: 65,
        }
    }
}

impl PickupExample {
    pub(super) fn navigate(&mut self, action: Action) -> bool {
        let engaged = self.physical == self.parameter;
        match action {
            Action::Back => return true,
            Action::Previous => self.physical = self.physical.saturating_sub(5),
            Action::Next => self.physical = (self.physical + 5).min(100),
            Action::Select => {
                self.physical = if self.parameter >= 50 { 10 } else { 90 };
                return false;
            }
        }
        if engaged {
            self.parameter = self.physical;
        }
        false
    }

    pub(super) fn screen(&self, viewport: Viewport) -> SmallScreen {
        let position = |value: u8| Position::from_fraction(f64::from(value) / 100.0);
        let engaged = self.parameter == self.physical;
        let control = Control {
            name: if engaged { "Engaged" } else { "Pickup" }.into(),
            value: format!("{}%", self.parameter),
            widget: Widget::Fader {
                position: position(self.parameter),
                origin: position(0),
            },
            action: SoftKey::Reset,
        };
        let mut screen = viewport.spotlight("Pickup", control, 0, 1, false);
        screen.keys = [
            SoftKey::Reset,
            SoftKey::Decrease,
            SoftKey::Increase,
            SoftKey::Back,
        ];
        screen.feedback = Some(ControlFeedback {
            name: "Mix".into(),
            value: format!("{}%", self.physical),
            position: position(self.physical),
            pickup: (!engaged).then(|| (position(self.parameter), format!("{}%", self.parameter))),
            fn_layer: false,
        });
        screen
    }
}
