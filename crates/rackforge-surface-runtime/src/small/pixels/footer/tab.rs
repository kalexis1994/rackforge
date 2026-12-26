use super::{Area, Canvas, Role};
use crate::small::output::SymbolEdge;

impl Canvas {
    /// The rim ends at the bezel. Resolve the upper arcs in physical pixels.
    pub(super) fn open_tab(&mut self, area: Area, edge: Role, face: Role) {
        let scale = self.grid.scale;
        let width = area.width * scale;
        let height = area.height * scale;
        let radius = (height / 4).max(3);
        let stride = self.viewport.width();
        let dashed = edge == Role::Disabled;
        for row in 0..height {
            let start = (area.y * scale + row) * stride + area.x * scale;
            let dy = radius.saturating_sub(row) as f32 - 0.5;
            for col in 0..width {
                let side = col.min(width - 1 - col);
                if row >= radius && side >= scale {
                    self.roles[start + col] = face;
                    continue;
                }
                let depth = if row < radius && side < radius {
                    let dx = (radius - side) as f32 - 0.5;
                    radius as f32 - (dx * dx + dy * dy).sqrt()
                } else {
                    row.min(side) as f32 + 0.5
                };
                if depth <= -0.5 {
                    continue;
                }
                let rim = if dashed && (row + col) / (2 * scale) % 2 == 1 {
                    face
                } else {
                    edge
                };
                let (background, ink, coverage) = if depth < 0.5 {
                    (Role::Background, rim, depth + 0.5)
                } else {
                    (face, rim, (scale as f32 + 0.5 - depth).clamp(0., 1.))
                };
                let index = start + col;
                if background != ink && coverage > 0. && coverage < 1. {
                    self.edges.push(SymbolEdge {
                        index,
                        background,
                        ink,
                        alpha: (coverage * 255.).round() as u8,
                    });
                }
                self.roles[index] = if coverage >= 0.5 { ink } else { background };
            }
        }
    }
}
