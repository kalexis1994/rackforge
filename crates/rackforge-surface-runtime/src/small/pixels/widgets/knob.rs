use super::{Area, Canvas, Position, Role};
use std::f64::consts::PI;

impl Canvas {
    /// The sweep runs clockwise over 270 degrees. The thin inactive ring
    /// uses tick marks in mono and the pointer remains visible at zero.
    pub(in crate::small::pixels) fn knob(
        &mut self,
        area: Area,
        position: Position,
        origin: Position,
    ) {
        // Sample round contours at physical resolution on high-density panels.
        let scale = self.grid.scale;
        let radius = ((area.width.min(area.height) * scale - 1) / 2).min(44 * scale) as i32;
        let center_x = (area.x * scale + area.width * scale / 2) as i32;
        let center_y = (area.y * scale + area.height * scale / 2) as i32;
        let thickness = (radius / 5).max(2);
        let inner = radius - thickness;
        let face = inner - (radius / 9).max(2);
        let extent = PI * 0.75;
        let angle = |position: Position| (position.at(1000) as f64 / 500.0 - 1.0) * extent;
        let start = angle(origin);
        let end = angle(position);
        let (sin, cos) = end.sin_cos();
        for y in -radius..=radius {
            for x in -radius..=radius {
                let distance = x * x + y * y;
                let ink = if distance <= face * (face + 1) {
                    let along = x as f64 * sin - y as f64 * cos;
                    let across = x as f64 * cos + y as f64 * sin;
                    if along >= 0.0 && across.abs() <= (radius as f64 / 18.0).max(0.65) {
                        Role::Label
                    } else if distance > (face - 1) * face {
                        Role::Rule
                    } else {
                        Role::Face
                    }
                } else if distance > inner * (inner + 1) && distance <= radius * (radius + 1) {
                    let bearing = (x as f64).atan2(-y as f64);
                    if bearing.abs() > extent + 0.005 {
                        continue;
                    }
                    if bearing >= start.min(end) && bearing <= start.max(end) {
                        Role::Brand
                    } else {
                        let division = bearing / (extent / 6.0);
                        if (division - division.round()).abs() * extent / 6.0 * radius as f64
                            <= 0.58
                        {
                            Role::Tick
                        } else {
                            Role::Track
                        }
                    }
                } else {
                    continue;
                };
                let row = (center_y + y) as usize;
                let col = (center_x + x) as usize;
                self.roles[row * self.viewport.width() + col] = ink;
            }
        }
    }
}
