//! The runtime catalog owns names, order and selection. Plugins supply art and memory labels.
use super::{PlaySymbol, PluginInterface, illustrations::Catalog, valid};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ProgramSpec {
    Vertical {
        patch_buttons: Option<u8>,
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

/// Two seven-segment digits and the physical bank indication.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramAddress {
    pub digits: [u8; 2],
    pub marker: BankMarker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BankMarker {
    Numeric,
    PointAfter(usize),
    Group { letter: u8, buttons: u8 },
}

impl ProgramAddress {
    fn parse(value: &str, patch_buttons: Option<u8>) -> Result<Self, String> {
        let (digits, marker) = match (value.as_bytes(), patch_buttons) {
            ([a, b], None) => ([*a, *b], BankMarker::Numeric),
            ([a, b'.', b], None) => ([*a, *b], BankMarker::PointAfter(0)),
            ([a, b, b'.'], None) => ([*a, *b], BankMarker::PointAfter(1)),
            ([letter, bank, patch], Some(buttons))
                if letter.is_ascii_uppercase() && (b'1'..=b'0' + buttons).contains(patch) =>
            {
                (
                    [*bank, *patch],
                    BankMarker::Group {
                        letter: *letter,
                        buttons,
                    },
                )
            }
            _ => return Err("Invalid program address for this memory layout".into()),
        };
        if !digits.iter().all(u8::is_ascii_digit) {
            return Err("Invalid program address".into());
        }
        Ok(Self {
            digits: digits.map(|d| d - b'0'),
            marker,
        })
    }
}

impl ProgramSpec {
    pub fn compile(self, artwork: &mut Catalog) -> Result<ProgramBrowser, String> {
        let Self::Vertical {
            items,
            patch_buttons,
        } = self;
        if patch_buttons.is_some_and(|n| !(2..=9).contains(&n)) {
            return Err("Expected two to nine patch buttons".into());
        }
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
                    .map(|address| ProgramAddress::parse(address, patch_buttons))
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
