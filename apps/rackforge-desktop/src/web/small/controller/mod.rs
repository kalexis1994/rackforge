//! Desktop owns physical sessions. Local diagnostics may attach an emulator.
mod automatic;
pub(in crate::web) use automatic::supervise;
mod package;
#[cfg(desktop_host)]
mod performance;
#[cfg(test)]
mod tests;

use super::{Cache, Source, Transport, WebState, resolve_batch};
use anyhow::{Result, anyhow};
use axum::{
    Extension,
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::time::{Duration, Instant};
use tokio::time::{self, timeout};

const DEADLINE: Duration = Duration::from_secs(1);

#[derive(serde::Deserialize)]
pub(in crate::web) struct LinkRequest {
    source: Source,
    transport: Transport,
    controller: Option<String>,
}

pub(in crate::web) async fn destinations(
    State(state): State<WebState>,
) -> Result<axum::Json<Vec<serde_json::Value>>, StatusCode> {
    if !state.local_ui {
        return Err(StatusCode::FORBIDDEN);
    }
    let controllers = package::available(state.controllers_root)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(axum::Json(controllers.iter().map(|c| {
        let manifest=c.package.manifest();
        serde_json::json!({"id":manifest.id,"name":manifest.name, "display":manifest.surfaces.iter().find_map(|s|s.display.as_ref())})
    }).collect()))
}

pub(in crate::web) async fn connect(
    State(state): State<WebState>,
    Extension(cache): Extension<Cache>,
    Query(query): Query<LinkRequest>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !state.local_ui || !same_origin(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    upgrade.on_upgrade(move |socket| run_emulator(socket, state, cache, query))
}

pub(super) fn same_origin(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    host.strip_prefix("127.0.0.1:")
        .is_some_and(|port| port.parse::<u16>().is_ok())
        && headers
            .get(header::ORIGIN)
            .is_some_and(|origin| origin.as_bytes() == format!("http://{host}").as_bytes())
}

async fn run_emulator(mut socket: WebSocket, state: WebState, cache: Cache, query: LinkRequest) {
    let mut retry_ms = 700;
    loop {
        if socket.send(Message::Text("waiting".into())).await.is_err() {
            return;
        }
        let acquire = package::Driver::open(
            state.controllers_root.clone(),
            query.controller.as_deref(),
            query.transport,
        );
        let result = tokio::select! {
            biased;
            _=socket.recv()=>return,
            result=timeout(Duration::from_secs(5),acquire)=>result,
        };
        if let Ok(Ok(mut terminal)) = result {
            retry_ms = 700;
            if socket.send(Message::Text("linked".into())).await.is_err() {
                return;
            }
            tokio::select! {
                biased;
                _=socket.recv()=>return,
                _=drive(&mut terminal,&state,&cache,query.source)=>{}
            }
            if socket.send(Message::Text("waiting".into())).await.is_err() {
                return;
            }
        }
        tokio::select! {
            _=socket.recv()=>return,
            _=time::sleep(Duration::from_millis(retry_ms))=>{}
        }
        retry_ms = (retry_ms * 2).min(5000);
    }
}

#[cfg(desktop_host)]
struct ControlSession {
    profile: std::sync::Arc<crate::small_controls::SurfaceProfile>,
    channel: std::sync::mpsc::Sender<super::DesktopControlCall>,
}

#[cfg(desktop_host)]
impl Drop for ControlSession {
    fn drop(&mut self) {
        let _ = self
            .channel
            .send(super::DesktopControlCall::SmallDisconnected(
                self.profile.clone(),
            ));
    }
}

async fn drive(
    terminal: &mut package::Driver,
    state: &WebState,
    cache: &Cache,
    source: Source,
) -> Result<()> {
    let (viewport, fps) = (terminal.viewport, terminal.fps);
    let mut interval = time::interval(Duration::from_secs_f64(1.0 / f64::from(fps)));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let poll = terminal.is_physical();
    let mut current = source;
    #[cfg(desktop_host)]
    let session = (poll && terminal.controls)
        .then(|| terminal.profile.clone())
        .map(crate::small_controls::resolve_surface)
        .transpose()?
        .map(|profile| ControlSession {
            profile: std::sync::Arc::new(profile),
            channel: state.control.clone(),
        });
    #[cfg(desktop_host)]
    let mut registered = false;
    #[cfg(desktop_host)]
    if let Some(session) = &session {
        terminal.start_performance(state, session.profile.clone())?;
    }
    #[cfg(desktop_host)]
    let mut guide = None;
    #[cfg(desktop_host)]
    let mut layer_cursor = rackforge_surface_runtime::small::LayerCursor::default();
    let mut inputs = Vec::new();
    loop {
        interval.tick().await;
        if poll {
            let selected = state
                .display_sources
                .get(&terminal.profile.driver_id)
                .unwrap_or_default();
            if selected != current {
                // Gestures belong to the screen that produced their legends.
                inputs.clear();
                terminal.actions.clear();
                terminal.held_actions = 0;
                terminal.open_programs = false;
                terminal.guide_held = false;
                terminal.layer_held = false;
                current = selected;
            }
        }
        inputs = timeout(DEADLINE, async {
            let mut overlay = None;
            #[cfg(desktop_host)]
            if let Some(lights) = &mut terminal.action_lights {
                *lights = Default::default();
                if let Some(session) = &session
                    && (guide.is_some() || current == Source::Session)
                {
                    let (reply, response) = tokio::sync::oneshot::channel();
                    let layer_help = if terminal.layer_held
                        && !terminal.guide_held
                        && let Some(layer) = &session.profile.policy.layer
                        && !layer.guide_groups.is_empty()
                    {
                        layer_cursor.browse(&layer.guide_groups, &inputs);
                        Some(layer_cursor)
                    } else {
                        layer_cursor = Default::default();
                        None
                    };
                    let request = crate::small_controls::actions::GuideRequest {
                        profile: session.profile.clone(),
                        viewport,
                        previous: guide.take(),
                        session_visible: current == Source::Session,
                        open_programs: std::mem::take(&mut terminal.open_programs),
                        help: terminal.guide_held,
                        layer_help,
                        actions: std::mem::take(&mut terminal.actions),
                        held_actions: terminal.held_actions,
                        positions: std::mem::take(&mut terminal.positions),
                        inputs: std::mem::take(&mut inputs),
                        reply,
                    };
                    session
                        .channel
                        .send(super::DesktopControlCall::SmallActions(Box::new(request)))
                        .map_err(|_| anyhow!("Desktop control channel closed"))?;
                    let (next, screen) = response.await?;
                    guide = next;
                    if let Some(g) = &guide {
                        *lights = g.lights;
                    }
                    overlay = screen;
                }
            }
            let mut screen = match overlay {
                Some(screen) => screen,
                None => resolve_batch(state, cache, current, viewport, &inputs)
                    .await
                    .map_err(|status| anyhow!("{status}"))?,
            };
            screen.set_animation_time(cache.animation_start.get_or_init(Instant::now).elapsed());
            let (gestures, messages) = terminal.sync(screen, poll).await?;
            #[cfg(desktop_host)]
            if terminal.layer_held
                && let Some(layer) = session
                    .as_ref()
                    .and_then(|s| s.profile.policy.layer.as_ref())
            {
                layer_cursor.follow(&layer.guide_groups, &messages);
            }
            #[cfg(desktop_host)]
            if let Some(session) = &session
                && (!registered || !messages.is_empty())
            {
                session
                    .channel
                    .send(super::DesktopControlCall::SmallControls(
                        session.profile.clone(),
                        messages,
                    ))
                    .map_err(|_| anyhow!("Desktop control channel closed"))?;
                registered = true;
            }
            Ok::<_, anyhow::Error>(gestures)
        })
        .await??;
    }
}
