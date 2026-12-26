//! Use physical pixel coverage for curves without changing the one-bit palette.
use super::{Area, Canvas, Role};
use crate::small::output::SymbolEdge;

impl Canvas {
    pub(super) fn rounded_panel(&mut self, area: Area, radius: usize, ink: Role) {
        let scale = self.grid.scale;
        let width = area.width * scale;
        let height = area.height * scale;
        let radius = (radius * scale).min(width.min(height) / 2);
        let stride = self.viewport.width();
        debug_assert!(area.x + area.width <= self.grid.width);
        debug_assert!(area.y + area.height <= self.grid.height);
        for y in 0..height {
            let start = (area.y * scale + y) * stride + area.x * scale;
            let depth = y.min(height - 1 - y);
            if depth >= radius {
                self.roles[start..start + width].fill(ink);
                continue;
            }
            self.roles[start + radius..start + width - radius].fill(ink);
            let dy = (radius - depth) as f32 - 0.5;
            for x in 0..radius {
                let dx = (radius - x) as f32 - 0.5;
                let coverage = radius as f32 + 0.5 - (dx * dx + dy * dy).sqrt();
                self.paint_coverage(start + x, ink, coverage);
                self.paint_coverage(start + width - 1 - x, ink, coverage);
            }
        }
    }

    pub(super) fn paint_coverage(&mut self, index: usize, ink: Role, coverage: f32) {
        let alpha = (255. * coverage).round() as u8;
        if alpha > 0 && alpha < 255 {
            self.edges.push(SymbolEdge {
                index,
                background: self.roles[index],
                ink,
                alpha,
            });
        }
        if alpha >= 128 {
            self.roles[index] = ink;
        }
    }
}
