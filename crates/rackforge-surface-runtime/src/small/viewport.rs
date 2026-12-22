//! Pixel geometry is independent of the character-cell LITTLE viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    width: usize,
    height: usize,
}

impl Viewport {
    /// Default preview geometry when no display has been negotiated.
    pub const LCD_128X64: Self = Self {
        width: 128,
        height: 64,
    };

    /// Compatibility alias for callers of the original preview API.
    pub const KEYLAB: Self = Self::LCD_128X64;

    pub fn new(width: usize, height: usize) -> Option<Self> {
        ((64..=1024).contains(&width) && (32..=512).contains(&height))
            .then_some(Self { width, height })
    }
    pub fn width(self) -> usize {
        self.width
    }
    pub fn height(self) -> usize {
        self.height
    }
    pub(super) fn spacious(self) -> bool {
        self.width >= 192 && self.height >= 104
    }
    pub(super) fn layout(self) -> Layout {
        // Increase type size only when the larger display can keep at least
        // 24 columns and five rows. Odd pixel margins stay outside the grid.
        let scale = (self.width / 144).min(self.height / 88).clamp(1, 4);
        let width = self.width / scale;
        let height = self.height / scale;
        let (header, footer, row_height) = match height {
            _ if self.spacious() => {
                let bar = (height / 7).clamp(14, 22);
                (bar, bar, (height / 10 + 1).clamp(12, 21))
            }
            32..=39 => (9, 9, 10),
            40..=55 => (10, 10, 10),
            56..=61 => (11, 12, 11),
            _ => (14, 12, 12),
        };
        let body = height - header - footer;
        Layout {
            width,
            height,
            scale,
            top: header,
            body,
            row_height,
            rows: body / row_height,
        }
    }

    pub fn visible_rows(self) -> usize {
        self.layout().rows
    }
}

pub(super) struct Layout {
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pub top: usize,
    pub body: usize,
    pub row_height: usize,
    pub rows: usize,
}
