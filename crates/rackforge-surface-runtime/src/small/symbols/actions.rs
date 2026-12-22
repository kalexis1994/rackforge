//! One cached silhouette per action. Disabled keys share the same geometry.
use crate::small::SoftKey;
use rackforge_ui::symbols::{SymbolSources, VectorSymbol};
use std::sync::LazyLock;

macro_rules! path {
    ($drawing:literal) => {{
        static SYMBOL: LazyLock<VectorSymbol> = LazyLock::new(|| {
            VectorSymbol::from_svg(SymbolSources {
                small: Some(concat!(
                    "<svg viewBox='0 0 24 24'><path fill-rule='evenodd' d='",
                    $drawing,
                    "'/></svg>"
                )),
                ..Default::default()
            })
            .expect("valid soft key drawing")
        });
        &*SYMBOL
    }};
}

impl SoftKey {
    pub(in crate::small) fn vector_icon(self) -> &'static VectorSymbol {
        match self {
            Self::Menu => path!("M2 4H22V7H2ZM2 10.5H22V13.5H2ZM2 17H22V20H2Z"),
            Self::Previous | Self::DisabledPrevious => path!("M16 1L5 12L16 23L19 20L11 12L19 4Z"),
            Self::Next | Self::DisabledNext => path!("M8 1L19 12L8 23L5 20L13 12L5 4Z"),
            Self::Up | Self::DisabledUp => path!("M1 16L12 5L23 16L20 19L12 11L4 19Z"),
            Self::Down | Self::DisabledDown => path!("M1 8L12 19L23 8L20 5L12 13L4 5Z"),
            Self::Back => path!("M1 13L10 4V11H17Q19 11 19 9V4H23V9Q23 15 17 15H10V22Z"),
            Self::Confirm | Self::Apply | Self::Done => path!("M1 12L4 9L10 15L20 4L23 7L10 21Z"),
            Self::Edit => {
                path!("M2 17L15 4L20 9L7 22L1 23ZM17 2Q19 0 21 2L22 3Q24 5 22 7L21 8L16 3Z")
            }
            Self::Decrease | Self::DisabledDecrease | Self::Dry => path!("M2 10H22V14H2Z"),
            Self::Increase | Self::DisabledIncrease => {
                path!("M10 2H14V10H22V14H14V22H10V14H2V10H10Z")
            }
            Self::Undo => path!("M1 9L10 1V7H15A8 8 0 0 1 15 23H6V19H15A4 4 0 0 0 15 11H10V17Z"),
            Self::Retry | Self::Reset | Self::ClearPeaks => {
                path!("M2 2L5 5A10 10 0 1 1 2 15L6 14A6 6 0 1 0 8 8L11 11H2Z")
            }
            Self::Cancel | Self::Discard => {
                path!("M2 5L5 2L12 9L19 2L22 5L15 12L22 19L19 22L12 15L5 22L2 19L9 12Z")
            }
            Self::Delete => {
                path!("M2 4H8V1H16V4H22V7H2ZM4 9H20L19 23H5ZM8 11V20H10V11ZM14 11V20H16V11Z")
            }
            Self::Save => path!("M2 2H17L22 7V22H2ZM6 2V9H16V2H13V7H10V2ZM6 13V20H18V13Z"),
            Self::Install => path!("M10 1H14V10H20L12 18L4 10H10ZM2 15H5V20H19V15H22V23H2Z"),
            Self::Unavailable => path!(
                "M5 10V8A7 7 0 0 1 19 8V10H22V23H2V10ZM8 10H16V8A4 4 0 0 0 8 8ZM10 14H14V19H10Z"
            ),
            Self::Play | Self::Launch | Self::Freeze(true) => path!("M5 1L23 12L5 23Z"),
            Self::Pause | Self::Freeze(false) => path!("M4 2H10V22H4ZM14 2H20V22H14Z"),
            Self::Stop => path!("M3 3H21V21H3Z"),
            Self::Trigger => path!("M12 1H21L14 10H22L5 24L10 14H2Z"),
            Self::AddNote => path!("M11 2L21 5V11L15 8V17C15 24 2 25 2 19Q2 13 11 14Z"),
            Self::RemoveNote => path!(
                "M12 10L21 1L23 3L14 12L23 21L21 23L12 14L9 17A5 5 0 1 1 7 15L10 12L7 9A5 5 0 1 1 9 7ZM3 5A2 2 0 1 0 7 5A2 2 0 1 0 3 5ZM3 19A2 2 0 1 0 7 19A2 2 0 1 0 3 19Z"
            ),
            Self::Tools => {
                path!("M1 5H6V2H10V5H23V9H10V12H6V9H1ZM1 15H14V12H18V15H23V19H18V22H14V19H1Z")
            }
            Self::View => path!("M1 3H11V21H1ZM4 6V18H8V6ZM13 3H23V21H13ZM16 6V18H20V6Z"),
            Self::Point => path!("M1 21L8 14A5 5 0 0 1 14 8L21 1L23 3L16 10A5 5 0 0 1 10 16L3 23Z"),
            Self::Slots => path!("M2 2H10V10H2ZM14 2H22V10H14ZM2 14H10V22H2ZM14 14H22V22H14Z"),
            Self::Quantize(_) => path!(
                "M6 1H9V6H15V1H18V6H23V9H18V15H23V18H18V23H15V18H9V23H6V18H1V15H6V9H1V6H6ZM9 9V15H15V9Z"
            ),
            Self::Tempo => path!(
                "M9 1H14L16 8L13 10L12 5H11L7 19H16L15 15L18 12L21 22H2ZM10 16L20 3L23 5L13 18Z"
            ),
            Self::Mute(_) => path!(
                "M1 8H5L11 3V21L5 16H1ZM13 9L15 7L18 10L21 7L23 9L20 12L23 15L21 17L18 14L15 17L13 15L16 12Z"
            ),
            Self::Solo(_) => path!(
                "M1 12A11 11 0 0 1 23 12V18Q23 22 19 22H15V12H20A8 8 0 0 0 4 12H9V22H5Q1 22 1 18Z"
            ),
            Self::Power(_) => path!("M10 1H14V13H10ZM7 4L8 8A6 6 0 1 0 16 8L17 4A10 10 0 1 1 7 4Z"),
            Self::Pan => {
                path!("M0 12L7 5V10H10V14H7V19ZM11 2H13V22H11ZM24 12L17 5V10H14V14H17V19Z")
            }
            Self::Mode => path!("M1 4H8L18 16H23V20H16L6 8H1Z"),
            Self::Band => path!(
                "M1 15Q5 15 7 7C9 0 15 0 17 7Q19 15 23 15V18Q17 18 14 9Q12 2 10 9Q7 18 1 18ZM1 20H23V23H1Z"
            ),
        }
    }
}
