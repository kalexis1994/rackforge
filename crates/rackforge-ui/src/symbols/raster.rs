use super::{Geometry, OpticalSize};
use std::{collections::VecDeque, sync::Arc};
use tiny_skia::{Mask, Transform};

/// Row-major coverage. 0 is transparent and 255 is solid host ink.
#[derive(Clone)]
pub struct SymbolMask {
    pub variant: OpticalSize,
    pub width: usize,
    pub height: usize,
    coverage: Arc<[u8]>,
}

impl SymbolMask {
    pub fn coverage(&self) -> &[u8] {
        &self.coverage
    }

    pub(super) fn draw(geometry: &Geometry, variant: OpticalSize, edge: usize) -> Option<Self> {
        let scale = edge as f32 / geometry.width.max(geometry.height);
        let width = (geometry.width * scale).round().max(1.0) as usize;
        let height = (geometry.height * scale).round().max(1.0) as usize;
        let mut mask = Mask::new(width as u32, height as u32)?;
        let transform = Transform::from_scale(scale, scale);
        for (path, rule) in &geometry.paths {
            // At very small sizes two half-covered neighboring pixels
            // can merge into a single stroke on a one-bit display.
            mask.fill_path(path, *rule, width.min(height) >= 16, transform);
        }
        Some(Self {
            variant,
            width,
            height,
            coverage: mask.take().into(),
        })
    }
}

/// A per-symbol LRU. Retain the current tile, neighboring previews and a
/// second viewport without keeping every size visited during a resize.
#[derive(Default)]
pub(super) struct MaskCache(VecDeque<SymbolMask>);

impl MaskCache {
    pub fn get(&mut self, edge: usize) -> Option<SymbolMask> {
        let index = self
            .0
            .iter()
            .position(|mask| mask.width.max(mask.height) == edge)?;
        let mask = self.0.remove(index)?;
        self.0.push_front(mask.clone());
        Some(mask)
    }

    pub fn insert(&mut self, mask: SymbolMask) {
        self.0.push_front(mask);
        self.0.truncate(4);
    }
}
