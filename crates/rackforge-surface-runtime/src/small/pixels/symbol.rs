use super::{Area, Canvas, Role};
use crate::small::output::SymbolEdge;
use rackforge_ui::symbols::VectorSymbol;

impl Canvas {
    /// Fit a drawing in the supplied logical bounds. Resolve the optical size
    /// only after accounting for the controller's physical pixel density.
    pub(super) fn symbol(&mut self, symbol: &VectorSymbol, area: Area, ink: Role) {
        let scale = self.grid.scale;
        let Some(mask) = symbol.rasterize_in(area.width * scale, area.height * scale) else {
            return;
        };
        let left = area.x * scale + (area.width * scale - mask.width) / 2;
        let top = area.y * scale + (area.height * scale - mask.height) / 2;
        let stride = self.viewport.width();
        // Color encoding applies fractional edges after the solid roles.
        // Discard hidden edges before painting an opaque layer over them.
        self.edges.retain(|edge| {
            let x = edge.index % stride;
            let y = edge.index / stride;
            if x < left || x >= left + mask.width || y < top || y >= top + mask.height {
                return true;
            }
            mask.coverage()[(y - top) * mask.width + x - left] != 255
        });
        for (row, coverage) in mask.coverage().chunks_exact(mask.width).enumerate() {
            if top + row >= self.viewport.height() {
                break;
            }
            let first = (top + row) * stride + left;
            for (col, &alpha) in coverage
                .iter()
                .take(stride.saturating_sub(left))
                .enumerate()
            {
                let index = first + col;
                let pixel = &mut self.roles[index];
                if alpha != 0 && alpha != 255 {
                    self.edges.push(SymbolEdge {
                        index,
                        background: *pixel,
                        ink,
                        alpha,
                    });
                }
                if alpha >= 128 {
                    *pixel = ink;
                }
            }
        }
    }
}
