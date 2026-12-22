//! View selection is local to this Desktop session. It never owns a driver.
use super::{Source, WebState, controller};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
};

#[derive(Clone, Default)]
pub(in crate::web) struct DisplaySources(Arc<RwLock<BTreeMap<String, Source>>>);

impl DisplaySources {
    pub(super) fn synchronize<'a>(&self, ids: impl Iterator<Item = &'a String>) {
        let mut sources = self.0.write().unwrap_or_else(|e| e.into_inner());
        *sources = ids
            .map(|id| (id.clone(), sources.get(id).copied().unwrap_or_default()))
            .collect();
    }

    pub(in crate::web) fn get(&self, id: &str) -> Option<Source> {
        self.0.read().ok()?.get(id).copied()
    }

    fn set(&self, id: &str, source: Source) -> Result<(), StatusCode> {
        let mut sources = self
            .0
            .write()
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        *sources.get_mut(id).ok_or(StatusCode::NOT_FOUND)? = source;
        Ok(())
    }
}

pub(in crate::web) async fn change_source(
    State(state): State<WebState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(source): Json<Source>,
) -> Result<Json<Source>, StatusCode> {
    if !state.local_ui || !controller::same_origin(&headers) {
        return Err(StatusCode::FORBIDDEN);
    }
    state.display_sources.set(&id, source)?;
    Ok(Json(source))
}

#[test]
fn each_enabled_controller_starts_in_session_and_retains_its_own_view() {
    let sources = DisplaySources::default();
    let ids = ["one".to_owned(), "two".to_owned()];
    sources.synchronize(ids.iter());
    assert_eq!(sources.get("one"), Some(Source::Session));
    sources.set("one", Source::Mixer).unwrap();
    sources.synchronize(ids.iter());
    assert_eq!(sources.get("one"), Some(Source::Mixer));
    assert_eq!(sources.get("two"), Some(Source::Session));
    sources.synchronize(ids[1..].iter());
    assert_eq!(
        sources.set("one", Source::Components),
        Err(StatusCode::NOT_FOUND)
    );
    sources.synchronize(ids.iter());
    assert_eq!(sources.get("one"), Some(Source::Session));
}
