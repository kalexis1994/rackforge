//! One retained frame per controller. The visible model includes geometry and
//! focus. Neither hidden host state nor a change of wire format forces a repaint.
use super::{Artwork, PixelFormat, SmallScreen};

pub struct RetainedSurface {
    screen: SmallScreen,
    artwork: Artwork,
    pixels: Vec<u8>,
    format: PixelFormat,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Unchanged,
    Reencoded,
    Repainted,
}

impl RetainedSurface {
    pub fn new(screen: SmallScreen, format: PixelFormat) -> Self {
        let artwork = screen.artwork();
        let pixels = artwork.encode(format);
        Self {
            screen,
            artwork,
            pixels,
            format,
            revision: 1,
        }
    }

    pub fn update(&mut self, screen: SmallScreen, format: PixelFormat) -> Change {
        let change = if screen != self.screen {
            self.artwork = screen.artwork();
            self.screen = screen;
            Change::Repainted
        } else if format != self.format {
            Change::Reencoded
        } else {
            return Change::Unchanged;
        };
        self.format = format;
        self.pixels = self.artwork.encode(format);
        self.revision = self.revision.wrapping_add(1);
        change
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn screen(&self) -> &SmallScreen {
        &self.screen
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}
