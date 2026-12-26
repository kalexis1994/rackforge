//! Built-in SMALL drawings are parsed once and shared by all controller sessions.
use rackforge_ui::symbols::{SymbolSources, VectorSymbol};
use std::sync::LazyLock;

mod actions;

#[cfg(test)]
mod tests;

macro_rules! symbol {
    ($name:literal) => {
        LazyLock::new(|| {
            VectorSymbol::from_svg(SymbolSources {
                small: Some(include_str!(concat!("symbols/", $name, "/small.svg"))),
                medium: Some(include_str!(concat!("symbols/", $name, "/medium.svg"))),
                large: Some(include_str!(concat!("symbols/", $name, "/large.svg"))),
            })
            .expect(concat!("invalid built-in symbol: ", $name))
        })
    };
}

// Keep the layers separate so the host palette controls the signal path.
pub(super) static LEG: LazyLock<VectorSymbol> = symbol!("mark/leg");
pub(super) static BOWL: LazyLock<VectorSymbol> = symbol!("mark/bowl");
pub(super) static ARM: LazyLock<VectorSymbol> = symbol!("mark/arm");

pub(super) static RACK: LazyLock<VectorSymbol> = symbol!("rack");
pub(super) static SONG: LazyLock<VectorSymbol> = symbol!("song");
pub(super) static SETLIST: LazyLock<VectorSymbol> = symbol!("setlist");
pub(super) static LIVE: LazyLock<VectorSymbol> = symbol!("live");
pub(super) static PLAY: LazyLock<VectorSymbol> = symbol!("play");
pub(super) static SETTINGS: LazyLock<VectorSymbol> = symbol!("settings");
