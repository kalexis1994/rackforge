//! The renderer lays out visual roles once. A display chooses how to encode
//! them, independently of its dimensions or the menu currently being edited.
use super::Viewport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgb888,
    Rgb565Be,
    MonoPages,
}

impl PixelFormat {
    pub fn frame_bytes(self, size: Viewport) -> usize {
        match self {
            Self::Rgb888 => size.width() * size.height() * 3,
            Self::Rgb565Be => size.width() * size.height() * 2,
            Self::MonoPages => size.width() * size.height().div_ceil(8),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Background,
    Strip,
    Rule,
    Label,
    Secondary,
    Brand,
    Focus,
    OnFocus,
    Active,
    Value,
    Edit,
    Cancel,
    Meter,
    Tick,
    Track,
    Face,
    Peak,
    Disabled,
}

pub type Rgb = [u8; 3];

pub fn rackforge_color(role: Role) -> Rgb {
    match role {
        Role::Background => [10, 17, 28],
        Role::Strip => [24, 37, 55],
        Role::Rule => [74, 104, 131],
        Role::Label => [227, 241, 250],
        Role::Secondary => [156, 185, 207],
        Role::Brand => [85, 224, 230],
        Role::Focus => [74, 212, 218],
        Role::OnFocus => [5, 26, 38],
        Role::Active => [141, 244, 131],
        Role::Value => [255, 203, 103],
        Role::Edit => [219, 169, 255],
        Role::Cancel => [255, 146, 128],
        Role::Meter => [96, 232, 167],
        Role::Tick => [84, 107, 131],
        Role::Track => [45, 64, 87],
        Role::Face => [26, 43, 64],
        Role::Peak => [255, 97, 118],
        Role::Disabled => [128, 134, 140],
    }
}

impl Role {
    /// Ink is semantic. A brightness threshold would erase muted tick marks
    /// and could reverse the contrast of a selected label after a theme change.
    fn mono_ink(self) -> bool {
        !matches!(
            self,
            Self::Background | Self::Strip | Self::OnFocus | Self::Track | Self::Face
        )
    }
}

/// Keep fractional coverage at contour pixels only. Monochrome already
/// has the thresholded role, while color can use the final display palette.
pub(super) struct SymbolEdge {
    pub index: usize,
    pub background: Role,
    pub ink: Role,
    pub alpha: u8,
}

impl SymbolEdge {
    fn blend(&self, palette: &impl Fn(Role) -> Rgb) -> Rgb {
        let background = palette(self.background);
        let ink = palette(self.ink);
        let alpha = self.alpha as u16;
        std::array::from_fn(|channel| {
            ((background[channel] as u16 * (255 - alpha) + ink[channel] as u16 * alpha + 127) / 255)
                as u8
        })
    }
}

fn rgb565(color: Rgb) -> [u8; 2] {
    let [r, g, b] = color.map(u16::from);
    ((r >> 3) << 11 | (g >> 2) << 5 | (b >> 3)).to_be_bytes()
}

pub struct Artwork {
    pub(super) edges: Vec<SymbolEdge>,
    pub(super) viewport: Viewport,
    pub(super) roles: Vec<Role>,
}

impl Artwork {
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn encode(&self, format: PixelFormat) -> Vec<u8> {
        self.encode_with(format, rackforge_color)
    }

    pub fn encode_with(&self, format: PixelFormat, palette: impl Fn(Role) -> Rgb) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(format.frame_bytes(self.viewport));
        match format {
            PixelFormat::Rgb888 => {
                for &role in &self.roles {
                    bytes.extend(palette(role));
                }
                for edge in &self.edges {
                    let offset = edge.index * 3;
                    bytes[offset..offset + 3].copy_from_slice(&edge.blend(&palette));
                }
            }
            PixelFormat::Rgb565Be => {
                for &role in &self.roles {
                    bytes.extend(rgb565(palette(role)));
                }
                for edge in &self.edges {
                    let offset = edge.index * 2;
                    bytes[offset..offset + 2].copy_from_slice(&rgb565(edge.blend(&palette)));
                }
            }
            PixelFormat::MonoPages => {
                let width = self.viewport.width();
                bytes.resize(format.frame_bytes(self.viewport), 0);
                for (y, row) in self.roles.chunks_exact(width).enumerate() {
                    for (x, role) in row.iter().enumerate() {
                        if role.mono_ink() {
                            bytes[y / 8 * width + x] |= 1 << (y % 8);
                        }
                    }
                }
            }
        }
        bytes
    }
}
