use super::{Area, Canvas, Role};
use crate::small::{Position, Widget};

mod envelope;
mod fader;
pub(super) mod keyboard;
mod knob;
mod pan;
mod switches;
mod trace;
mod velocity;
mod waveform;

impl Canvas {
    pub(super) fn widget(&mut self, area: Area, widget: Widget) {
        debug_assert!(area.width >= 24 && area.height >= 15);
        match widget {
            Widget::Waveform(shape) => self.waveform(area, shape),
            Widget::Envelope(envelope) => self.envelope(area, envelope),
            Widget::Velocity { curve, handle } => self.velocity_curve(area, curve, handle),
            Widget::KeyRange {
                low,
                high,
                cursor,
                split,
            } => self.keyboard(area, low, high, cursor, split),
            Widget::Pan { position } => self.pan(area, position),
            Widget::Knob { position, origin } => self.knob(area, position, origin),
            Widget::Fader { position, origin } => self.fader(area, position, origin),
            Widget::Toggle { on } => self.toggle(area, on),
            Widget::Selector { selected, count } => self.selector(area, selected, count),
            Widget::Trigger => self.trigger(area),
            Widget::Meter { level } => self.meter(area, level),
        }
    }

    fn meter(&mut self, area: Area, level: Position) {
        let width = area.width.min(80);
        let height = (area.height / 2).clamp(7, 18);
        let left = area.x + (area.width - width) / 2;
        let top = area.y + (area.height - height) / 2;
        let count = width / 4;
        let lit = level.at(count);
        for segment in 0..count {
            let x = left + segment * width / count;
            let next = left + (segment + 1) * width / count;
            self.ink = if segment >= lit {
                Role::Track
            } else if segment * 10 >= count * 9 {
                Role::Peak
            } else if segment * 10 >= count * 7 {
                Role::Value
            } else {
                Role::Meter
            };
            self.fill(x, top, next - x - 1, height);
            self.ink = Role::Secondary;
            self.fill(x, top + height + 1, 1, if segment % 4 == 0 { 2 } else { 1 });
        }
    }
}
