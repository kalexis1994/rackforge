//! The runtime catalog owns names, order and selection. The plugin only supplies art.
use super::{PlaySymbol, PluginInterface, illustrations::Catalog, valid};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ProgramSpec {
    Vertical {
        #[serde(default)]
        items: Vec<ProgramArt>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProgramArt {
    program: String,
    illustration: String,
    address: Option<String>,
}

#[derive(Debug)]
pub(super) struct ProgramBrowser(BTreeMap<String, ProgramStyle>);

#[derive(Debug)]
struct ProgramStyle {
    symbol: PlaySymbol,
    address: Option<ProgramAddress>,
}

/// Two seven-segment digits with an optional bank marker after either digit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramAddress {
    pub digits: [u8; 2],
    pub point_after: Option<usize>,
}

impl ProgramAddress {
    fn parse(value: &str) -> Result<Self, String> {
        let (digits, point_after) = match *value.as_bytes() {
            [a, b] => ([a, b], None),
            [a, b'.', b] => ([a, b], Some(0)),
            [a, b, b'.'] => ([a, b], Some(1)),
            _ => return Err("Expected two program digits and at most one decimal point".into()),
        };
        if !digits.iter().all(u8::is_ascii_digit) {
            return Err("Invalid program address".into());
        }
        Ok(Self {
            digits: digits.map(|d| d - b'0'),
            point_after,
        })
    }
}

impl ProgramSpec {
    pub fn compile(self, artwork: &mut Catalog) -> Result<ProgramBrowser, String> {
        let Self::Vertical { items } = self;
        let mut drawings = BTreeMap::new();
        for item in items {
            if !valid(&item.program) || drawings.contains_key(&item.program) {
                return Err("Invalid or duplicate SMALL program ID".into());
            }
            let style = ProgramStyle {
                symbol: artwork.resolve(&item.illustration)?,
                address: item
                    .address
                    .as_deref()
                    .map(ProgramAddress::parse)
                    .transpose()?,
            };
            drawings.insert(item.program, style);
        }
        Ok(ProgramBrowser(drawings))
    }
}

impl PluginInterface {
    pub(crate) fn has_program_cards(&self) -> bool {
        self.programs.is_some()
    }

    pub(crate) fn program_address(&self, id: &str) -> Option<ProgramAddress> {
        self.programs.as_ref()?.0.get(id)?.address
    }

    pub(crate) fn program_symbol(&self, id: &str) -> PlaySymbol {
        self.programs
            .as_ref()
            .and_then(|browser| browser.0.get(id))
            .map_or(&self.symbol, |style| &style.symbol)
            .clone()
    }
}
