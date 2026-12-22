use super::{Control, Row, SmallScreen, SoftKey, Viewport, Widget};
use crate::{
    Menu, Page, SHARED_READING, VELOCITY_POINT_ITEMS, VelocityEntry, velocity_from_hundredths,
    velocity_hundredths, velocity_point, with_velocity_point,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VelocityHandle {
    Floor,
    BendInput,
    BendOutput,
    Ceiling,
}

impl VelocityHandle {
    /// Handle coordinates after the same constraints used by the host.
    pub fn coordinates(self, curve: crate::VelocityCurve) -> (u8, u8) {
        let curve = curve.sanitised();
        match self {
            Self::Floor => (0, curve.low),
            Self::BendInput | Self::BendOutput => (curve.mid_input, curve.mid_output),
            Self::Ceiling => (127, curve.high),
        }
    }
}

impl Menu {
    pub(super) fn small_velocity(&self, viewport: Viewport) -> Option<SmallScreen> {
        if self.page == Page::MidiVelocityTarget {
            return viewport.list(
                "VELOCITY",
                self.midi_velocity_target_index,
                self.midi_inputs.len() + 1,
                |index| {
                    if index == 0 {
                        return Row::new(SHARED_READING);
                    }
                    let device = &self.midi_inputs[index - 1];
                    Row::new(&device.name).value(if device.curve.is_some() {
                        "OWN"
                    } else {
                        "SHARED"
                    })
                },
            );
        }
        let entries = self.velocity_entries();
        let index = self.midi_velocity_point_index;
        let point = match entries.get(index)? {
            VelocityEntry::Point(point) => *point,
            VelocityEntry::Reset | VelocityEntry::UseShared => {
                // Keep the two destructive choices explicit and separate from editing.
                let mut screen =
                    viewport.list("VELOCITY", index, entries.len(), |i| match entries[i] {
                        VelocityEntry::Point(p) => Row::new(VELOCITY_POINT_ITEMS[p]).value(
                            velocity_hundredths(velocity_point(self.velocity_target_curve(), p)),
                        ),
                        VelocityEntry::Reset => Row::new("RESET"),
                        VelocityEntry::UseShared => Row::new("USE SHARED"),
                    })?;
                if matches!(entries[index], VelocityEntry::Reset) {
                    screen.keys[0] = SoftKey::Reset;
                }
                return Some(screen);
            }
        };
        let handle = [
            VelocityHandle::Floor,
            VelocityHandle::BendInput,
            VelocityHandle::BendOutput,
            VelocityHandle::Ceiling,
        ][point];
        let editing = self.page == Page::MidiVelocityValue;
        let current = self.velocity_target_curve();
        // Use the host's exact commit transform, without publishing the draft.
        let (curve, value) = if editing {
            (
                with_velocity_point(
                    current,
                    point,
                    velocity_from_hundredths(self.midi_velocity_value),
                ),
                format!("{:.2}", f32::from(self.midi_velocity_value) / 100.0),
            )
        } else {
            (
                current.sanitised(),
                velocity_hundredths(velocity_point(current, point)),
            )
        };
        let mut screen = viewport.spotlight(
            self.velocity_target()
                .map_or("VELOCITY", |device| device.name.as_str()),
            Control {
                name: VELOCITY_POINT_ITEMS[point].into(),
                value,
                widget: Widget::Velocity { curve, handle },
                action: SoftKey::Edit,
            },
            index,
            entries.len(),
            editing,
        );
        if editing {
            screen.keys =
                SoftKey::edit_limits(self.midi_velocity_value > 0, self.midi_velocity_value < 100);
        }
        Some(screen)
    }
}
