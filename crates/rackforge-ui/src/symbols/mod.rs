//! Monochrome vector silhouettes. Size selects the drawing, the host supplies ink.
mod geometry;
mod raster;
#[cfg(test)]
mod tests;

use geometry::Geometry;
pub use geometry::SymbolError;
pub use raster::SymbolMask;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpticalSize {
    Small,
    Medium,
    Large,
}

impl OpticalSize {
    pub const fn for_pixels(edge: usize) -> Self {
        match edge {
            0..=23 => Self::Small,
            24..=47 => Self::Medium,
            _ => Self::Large,
        }
    }

    // At equal distance prefer the simpler drawing to preserve negative space.
    fn preference(self) -> [Self; 3] {
        use OpticalSize::*;
        match self {
            Small => [Small, Medium, Large],
            Medium => [Medium, Small, Large],
            Large => [Large, Medium, Small],
        }
    }
}

#[derive(Default)]
pub struct SymbolSources<'a> {
    pub small: Option<&'a str>,
    pub medium: Option<&'a str>,
    pub large: Option<&'a str>,
}

pub struct VectorSymbol {
    drawings: [Option<Geometry>; 3],
    cache: Mutex<raster::MaskCache>,
}

impl VectorSymbol {
    /// Compile once when loading the catalog. An empty set uses the generic plug.
    pub fn from_svg(sources: SymbolSources<'_>) -> Result<Self, SymbolError> {
        let mut drawings = [
            sources.small.map(Geometry::parse).transpose()?,
            sources.medium.map(Geometry::parse).transpose()?,
            sources.large.map(Geometry::parse).transpose()?,
        ];
        if drawings.iter().all(Option::is_none) {
            drawings[OpticalSize::Small as usize] =
                Some(Geometry::parse(include_str!("plug.svg"))?);
        }
        let mut supplied = drawings.iter().flatten();
        if let Some(first) = supplied.next()
            && supplied.any(|other| first.width * other.height != other.width * first.height)
        {
            return Err(SymbolError::InvalidViewBox);
        }
        Ok(Self {
            drawings,
            cache: Mutex::default(),
        })
    }

    pub fn rasterize(&self, edge: usize) -> Option<SymbolMask> {
        self.rasterize_in(edge, edge)
    }

    /// Preserve the aspect ratio. The longest side of the fitted artwork
    /// determines the optical variant, including for wide brand marks.
    pub fn rasterize_in(&self, width: usize, height: usize) -> Option<SymbolMask> {
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let reference = self.drawings.iter().flatten().next()?;
        let scale = (width as f32 / reference.width).min(height as f32 / reference.height);
        let edge = (scale * reference.width.max(reference.height)).round() as usize;
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(mask) = cache.get(edge) {
            return Some(mask);
        }
        let (variant, geometry) = OpticalSize::for_pixels(edge)
            .preference()
            .into_iter()
            .find_map(|size| {
                self.drawings[size as usize]
                    .as_ref()
                    .map(|drawing| (size, drawing))
            })?;
        let mask = SymbolMask::draw(geometry, variant, edge)?;
        cache.insert(mask.clone());
        Some(mask)
    }
}
