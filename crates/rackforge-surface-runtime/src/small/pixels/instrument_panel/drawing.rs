//! Shared physical-pixel drawing for small instrument schematics.
use super::{Area, Canvas, Role};

impl Canvas {
    // A round-ended stroke on a centered 48 by 32 drawing surface.
    pub(super) fn mechanical_stroke(
        &mut self,
        area: Area,
        a: (f32, f32),
        b: (f32, f32),
        thickness: f32,
        ink: Role,
    ) {
        let scale = self.grid.scale;
        let unit = (area.width as f32 / 48.).min(area.height as f32 / 32.) * scale as f32;
        let point = |(x, y): (f32, f32)| {
            (
                (area.x as f32 + area.width as f32 / 2.) * scale as f32 + (x - 24.) * unit,
                (area.y as f32 + area.height as f32 / 2.) * scale as f32 + (y - 16.) * unit,
            )
        };
        let (x, y) = point(a);
        let (u, v) = point(b);
        let (dx, dy) = (u - x, v - y);
        let length = (dx * dx + dy * dy).max(0.001);
        let radius = (thickness * unit / 2.).max(0.55);
        let margin = radius + 1.;
        let left = ((x.min(u) - margin) as usize).max(area.x * scale);
        let top = ((y.min(v) - margin) as usize).max(area.y * scale);
        let right = ((x.max(u) + margin).ceil() as usize).min((area.x + area.width) * scale);
        let bottom = ((y.max(v) + margin).ceil() as usize).min((area.y + area.height) * scale);
        for row in top..bottom {
            for col in left..right {
                let (px, py) = (col as f32 + 0.5 - x, row as f32 + 0.5 - y);
                let t = ((px * dx + py * dy) / length).clamp(0., 1.);
                let distance = ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt();
                let index = row * self.viewport.width() + col;
                if self.viewport.spacious() {
                    self.paint_coverage(index, ink, (radius + 0.5 - distance).clamp(0., 1.));
                } else if distance <= radius {
                    self.roles[index] = ink;
                }
            }
        }
    }
}
