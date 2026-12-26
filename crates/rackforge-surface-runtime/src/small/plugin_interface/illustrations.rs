//! A local symbol can be shared by many pages and frames without reparsing SVG.
use super::{PlaySymbol, valid};
use serde::Deserialize;
use std::collections::BTreeMap;

// Room for 32 complete optical sets, including inline drawings. The same
// interface byte limit applies before deserializing or parsing any artwork.
const MAX_DRAWINGS: usize = 32 * 3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SymbolSpec {
    id: String,
    small: Option<String>,
    medium: Option<String>,
    large: Option<String>,
}

#[derive(Default)]
pub(super) struct Catalog {
    symbols: BTreeMap<String, PlaySymbol>,
    drawings: usize,
}

impl Catalog {
    pub fn compile(specs: Vec<SymbolSpec>) -> Result<Self, String> {
        let mut catalog = Self::default();
        for spec in specs {
            if !valid(&spec.id) || catalog.symbols.contains_key(&spec.id) {
                return Err("Invalid or duplicate SMALL symbol ID".into());
            }
            let symbol = catalog.compile_sizes(
                spec.small.as_deref(),
                spec.medium.as_deref(),
                spec.large.as_deref(),
            )?;
            catalog.symbols.insert(spec.id, symbol);
        }
        Ok(catalog)
    }

    pub fn resolve(&mut self, source: &str) -> Result<PlaySymbol, String> {
        if let Some(id) = source.strip_prefix('@') {
            return self
                .symbols
                .get(id)
                .cloned()
                .ok_or_else(|| "Unknown SMALL symbol".into());
        }
        self.compile_sizes(Some(source), None, None)
    }

    fn compile_sizes(
        &mut self,
        small: Option<&str>,
        medium: Option<&str>,
        large: Option<&str>,
    ) -> Result<PlaySymbol, String> {
        let count = [small, medium, large].into_iter().flatten().count();
        if count == 0 || self.drawings + count > MAX_DRAWINGS {
            return Err("Missing or excessive SMALL illustrations".into());
        }
        self.drawings += count;
        PlaySymbol::from_svg(small, medium, large).map_err(|_| "Invalid SMALL illustration".into())
    }
}
