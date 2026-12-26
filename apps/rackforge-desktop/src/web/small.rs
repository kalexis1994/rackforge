//! Controller display output and offline frame diagnostics.
//! Only the local router registers these endpoints.
mod controller;
mod display_sources;
use super::{DesktopControlCall, SmallTarget, WebState};
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
pub(super) use controller::{connect, destinations, supervise};
pub(super) use display_sources::{DisplaySources, change_source};
use rackforge_surface_runtime::{
    Input,
    small::{Change, ComponentGallery, PixelFormat, RetainedSurface, SoftKey, Viewport},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::sync::oneshot;

#[derive(Clone, Default)]
pub(super) struct Cache {
    animation_start: Arc<OnceLock<Instant>>,
    frame: Arc<Mutex<Option<RetainedSurface>>>,
    gallery: Arc<Mutex<Option<ComponentGallery>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Gesture {
    Confirm,
    Previous,
    Next,
    Back,
    Left,
    Right,
    Push,
    HoldConfirm,
    HoldPrevious,
    HoldNext,
    HoldBack,
}

impl From<Gesture> for Input {
    fn from(action: Gesture) -> Self {
        match action {
            Gesture::Confirm => Self::Button1,
            Gesture::Previous => Self::Button2,
            Gesture::Next => Self::Button3,
            Gesture::Back => Self::Button4,
            Gesture::Left => Self::EncoderLeft,
            Gesture::Right => Self::EncoderRight,
            Gesture::Push => Self::EncoderPress,
            Gesture::HoldConfirm => Self::Button1Long,
            Gesture::HoldPrevious => Self::Button2Long,
            Gesture::HoldNext => Self::Button3Long,
            Gesture::HoldBack => Self::Button4Long,
        }
    }
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Output {
    #[default]
    Rgb888,
    Rgb565,
    Mono,
}

impl From<Output> for PixelFormat {
    fn from(output: Output) -> Self {
        match output {
            Output::Rgb888 => Self::Rgb888,
            Output::Rgb565 => Self::Rgb565Be,
            Output::Mono => Self::MonoPages,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Dimensions {
    #[serde(default)]
    format: Output,
    width: usize,
    height: usize,
    known: Option<u64>,
    #[serde(default)]
    gallery: bool,
    #[serde(default)]
    mixer: bool,
    #[serde(default)]
    clips: bool,
    #[serde(default)]
    patterns: bool,
    #[serde(default)]
    effects: bool,
}

pub(super) async fn read(
    State(state): State<WebState>,
    Extension(cache): Extension<Cache>,
    Query(size): Query<Dimensions>,
) -> Response {
    exchange(state, cache, size, None).await
}

pub(super) async fn navigate(
    State(state): State<WebState>,
    Extension(cache): Extension<Cache>,
    Query(size): Query<Dimensions>,
    Json(action): Json<Gesture>,
) -> Response {
    exchange(state, cache, size, Some(action.into())).await
}

async fn exchange(
    state: WebState,
    cache: Cache,
    size: Dimensions,
    input: Option<Input>,
) -> Response {
    if !state.local_ui {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(viewport) = Viewport::new(size.width, size.height) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if [
        size.gallery,
        size.mixer,
        size.clips,
        size.patterns,
        size.effects,
    ]
    .into_iter()
    .filter(|on| *on)
    .count()
        > 1
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let source = if size.gallery {
        Source::Components
    } else if size.effects {
        Source::Effects
    } else if size.patterns {
        Source::Patterns
    } else if size.mixer {
        Source::Mixer
    } else if size.clips {
        Source::Clips
    } else {
        Source::Session
    };
    match resolve(&state, &cache, source, viewport, input).await {
        Ok(screen) => encode_frame(&cache, size, screen, input.is_none()),
        Err(status) => status.into_response(),
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
enum Transport {
    // Physical links can only be started by the native supervisor.
    #[default]
    #[serde(skip_deserializing)]
    Usb,
    Emulator,
}

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq, Default)]
pub(super) enum Source {
    #[default]
    Session,
    Components,
    Patterns,
    #[serde(rename = "Live mixer")]
    Mixer,
    #[serde(rename = "Live clips")]
    Clips,
    #[serde(rename = "Master FX")]
    Effects,
}

/// The browser preview and virtual controller share navigation and gallery
/// state but own independent frame caches, palettes and display sizes.
async fn resolve(
    state: &WebState,
    cache: &Cache,
    source: Source,
    viewport: Viewport,
    input: Option<Input>,
) -> Result<rackforge_surface_runtime::small::SmallScreen, StatusCode> {
    resolve_batch(state, cache, source, viewport, input.as_slice()).await
}

/// One trip to the application thread for the entire encoder burst.
async fn resolve_batch(
    state: &WebState,
    cache: &Cache,
    source: Source,
    viewport: Viewport,
    inputs: &[Input],
) -> Result<rackforge_surface_runtime::small::SmallScreen, StatusCode> {
    let target = match source {
        Source::Components => {
            let mut slot = cache
                .gallery
                .lock()
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let gallery = slot.get_or_insert_with(ComponentGallery::default);
            gallery.advance_to(cache.animation_start.get_or_init(Instant::now).elapsed());
            for &input in inputs {
                gallery.apply_input(input);
            }
            let mut screen = gallery.screen(viewport);
            screen.stage = state.display_sources.gallery_stage(viewport);
            return Ok(screen);
        }
        Source::Session => SmallTarget::Session,
        Source::Effects => SmallTarget::Effects,
        Source::Patterns => SmallTarget::Patterns,
        Source::Mixer => SmallTarget::Mixer,
        Source::Clips => SmallTarget::Clips,
    };
    let (response, reply) = oneshot::channel();
    let call = if inputs.len() > 1 {
        DesktopControlCall::SmallGestures {
            target,
            viewport,
            inputs: inputs.to_vec(),
            response,
        }
    } else {
        DesktopControlCall::SmallSurface {
            target,
            viewport,
            input: inputs.first().copied(),
            response,
        }
    };
    state
        .control
        .send(call)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    tokio::time::timeout(super::DESKTOP_CONTROL_TIMEOUT, reply)
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

fn encode_frame(
    cache: &Cache,
    size: Dimensions,
    mut screen: rackforge_surface_runtime::small::SmallScreen,
    read_only: bool,
) -> Response {
    let Ok(mut slot) = cache.frame.lock() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if screen.is_animated() {
        screen.set_animation_time(cache.animation_start.get_or_init(Instant::now).elapsed());
    }
    let frame = if let Some(frame) = slot.as_mut() {
        let change = frame.update(screen, size.format.into());
        if change == Change::Unchanged && read_only && size.known == Some(frame.revision()) {
            return (
                StatusCode::NO_CONTENT,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response();
        }
        frame
    } else {
        slot.insert(RetainedSurface::new(screen, size.format.into()))
    };
    let model = frame.screen();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "width":size.width,"height":size.height,"format":size.format,
            "revision":frame.revision(),
            "animated":model.is_animated(),
            "pixels":STANDARD.encode(frame.pixels()),
            "description":model.description(),
            "keys":model.keys.map(|key| key.label()),
            "enabled":model.keys.map(|key| key.enabled()),
            "lights":model.keys.map(SoftKey::light)
        })),
    )
        .into_response()
}
