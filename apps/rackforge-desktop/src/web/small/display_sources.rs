//! View selection is local to this Desktop session. It never owns a driver.
use super::{Source, WebState, controller};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use rackforge_surface_runtime::small::{StageHeader, StageStrip, Viewport};
use std::{
    collections::BTreeMap,
    sync::{Arc, RwLock},
    time::Instant,
};

#[derive(Clone, Default)]
pub(in crate::web) struct DisplaySources {
    views: Arc<RwLock<BTreeMap<String, Source>>>,
    stage: Arc<RwLock<Option<(StageHeader, Instant)>>>,
}

impl crate::web::DesktopWebServers {
    pub(crate) fn controller_stage(&self, stage: StageHeader, viewport: Viewport) -> StageStrip {
        let start = self.state.display_sources.publish_stage(&stage);
        stage.sample(viewport, start.elapsed())
    }

    // Gallery gestures never enter the session. Publish a read-only snapshot
    // even when no other controller is requesting a live screen.
    pub(crate) fn refresh_gallery_stage(&self, current: impl FnOnce() -> StageHeader) {
        let sources = &self.state.display_sources;
        if sources
            .views
            .read()
            .is_ok_and(|views| views.values().any(|view| *view == Source::Components))
        {
            sources.publish_stage(&current());
        }
    }
}

impl DisplaySources {
    fn publish_stage(&self, stage: &StageHeader) -> Instant {
        let mut snapshot = self.stage.write().unwrap_or_else(|e| e.into_inner());
        if let Some((previous, start)) = snapshot.as_ref()
            && previous == stage
        {
            return *start;
        }
        let start = Instant::now();
        *snapshot = Some((stage.clone(), start));
        start
    }

    pub(super) fn gallery_stage(&self, viewport: Viewport) -> Option<StageStrip> {
        let (stage, start) = self.stage.read().ok()?.clone()?;
        Some(stage.sample(viewport, start.elapsed()))
    }

    pub(super) fn synchronize<'a>(&self, ids: impl Iterator<Item = &'a String>) {
        let mut sources = self.views.write().unwrap_or_else(|e| e.into_inner());
        *sources = ids
            .map(|id| (id.clone(), sources.get(id).copied().unwrap_or_default()))
            .collect();
    }

    pub(in crate::web) fn get(&self, id: &str) -> Option<Source> {
        self.views.read().ok()?.get(id).copied()
    }

    fn set(&self, id: &str, source: Source) -> Result<(), StatusCode> {
        let mut sources = self
            .views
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
fn gallery_reads_the_current_sound_without_restarting_the_scroll() {
    let displays = DisplaySources::default();
    let viewport = Viewport::new(128, 64).unwrap();
    assert!(displays.gallery_stage(viewport).is_none());
    let live = StageHeader::Live {
        name: Some("The Long Way Home".into()),
    };
    let start = displays.publish_stage(&live);
    assert_eq!(displays.publish_stage(&live), start);
    assert_eq!(displays.gallery_stage(viewport).unwrap().source, live);
    displays.publish_stage(&StageHeader::Idle);
    assert_eq!(
        displays.gallery_stage(viewport).unwrap().source,
        StageHeader::Idle
    );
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
