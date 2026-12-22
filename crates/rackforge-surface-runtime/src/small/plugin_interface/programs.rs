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
}

#[derive(Debug)]
pub(super) struct ProgramBrowser(BTreeMap<String, PlaySymbol>);

impl ProgramSpec {
    pub fn compile(self, artwork: &mut Catalog) -> Result<ProgramBrowser, String> {
        let Self::Vertical { items } = self;
        let mut drawings = BTreeMap::new();
        for item in items {
            if !valid(&item.program) || drawings.contains_key(&item.program) {
                return Err("Invalid or duplicate SMALL program ID".into());
            }
            drawings.insert(item.program, artwork.resolve(&item.illustration)?);
        }
        Ok(ProgramBrowser(drawings))
    }
}

impl PluginInterface {
    pub(crate) fn has_program_cards(&self) -> bool {
        self.programs.is_some()
    }

    pub(crate) fn program_symbol(&self, id: &str) -> PlaySymbol {
        self.programs
            .as_ref()
            .and_then(|browser| browser.0.get(id))
            .unwrap_or(&self.symbol)
            .clone()
    }
}
