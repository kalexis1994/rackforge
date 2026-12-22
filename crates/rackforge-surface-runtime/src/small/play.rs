//! The carousel projects only the visible part of the host's circular Play catalog.
use super::{Body, Section, SmallScreen, SoftKey, Viewport};
use crate::Menu;
use rackforge_ui::symbols::{SymbolError, SymbolSources, VectorSymbol};
use std::sync::{Arc, LazyLock};

#[cfg(test)]
mod tests;

/// Cheap to clone across menu snapshots. Only replacing the artwork invalidates
/// a retained frame, never populating its internal raster cache.
#[derive(Clone)]
pub struct PlaySymbol(Arc<VectorSymbol>);

impl PlaySymbol {
    pub fn from_svg(
        small: Option<&str>,
        medium: Option<&str>,
        large: Option<&str>,
    ) -> Result<Self, SymbolError> {
        VectorSymbol::from_svg(SymbolSources {
            small,
            medium,
            large,
        })
        .map(|drawing| Self(Arc::new(drawing)))
    }

    pub(super) fn drawing(&self) -> &VectorSymbol {
        &self.0
    }
}

impl Default for PlaySymbol {
    fn default() -> Self {
        static PLUG: LazyLock<PlaySymbol> = LazyLock::new(|| {
            PlaySymbol::from_svg(None, None, None).expect("invalid generic plugin symbol")
        });
        PLUG.clone()
    }
}

impl std::fmt::Debug for PlaySymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PlaySymbol")
            .field(&Arc::as_ptr(&self.0))
            .finish()
    }
}

impl PartialEq for PlaySymbol {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for PlaySymbol {}

static EFFECTS: LazyLock<PlaySymbol> = LazyLock::new(|| {
    PlaySymbol::from_svg(Some(include_str!("symbols/effects.svg")), None, None)
        .expect("invalid effects symbol")
});

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlayCarousel {
    pub count: Option<usize>,
    pub selected: usize,
    pub total: usize,
    pub label: String,
    pub short_label: String,
    pub active: bool,
    pub symbol: PlaySymbol,
    pub neighbors: Option<[PlaySymbol; 2]>,
}

impl PlayCarousel {
    pub(super) fn description(&self) -> String {
        let status = if self.active { "  active" } else { "" };
        let count = self.count.map(|n| format!("  {n}")).unwrap_or_default();
        format!(
            "{} of {}  {}{status}{count}",
            self.selected + 1,
            self.total,
            self.label
        )
    }
}

impl Menu {
    pub(super) fn small_play(&self, viewport: Viewport) -> SmallScreen {
        let count = self.play_plugins.len();
        let total = count + 1;
        let selected = self.play_index.min(count);
        let plugin = self.play_plugins.get(selected);
        let symbol_at = |index: usize| {
            self.play_plugins
                .get(index)
                .map_or_else(|| EFFECTS.clone(), |plugin| plugin.symbol.clone())
        };
        let neighbors = super::keys::ListNavigation::Circular.neighbors(selected, total);
        let carousel = PlayCarousel {
            count: None,
            selected,
            total,
            label: plugin.map_or_else(
                || format!("EFFECTS  {}", self.play_chain.len()),
                |p| p.full_name.clone(),
            ),
            short_label: plugin.map_or_else(
                || format!("FX {}", self.play_chain.len()),
                |p| p.short_name.clone(),
            ),
            active: plugin
                .is_some_and(|p| self.active_plugin_instance_id.as_ref() == Some(&p.instance_id)),
            symbol: symbol_at(selected),
            // With two entries both directions lead to the same destination.
            neighbors: match neighbors {
                [Some(left), Some(right)] if left != right => {
                    Some([symbol_at(left), symbol_at(right)])
                }
                _ => None,
            },
        };
        SmallScreen {
            viewport,
            title: "PLAY".into(),
            section: Section::Play,
            stage: None,
            feedback: None,
            body: Body::Play(Box::new(carousel)),
            keys: SoftKey::browse(total),
        }
    }
}
