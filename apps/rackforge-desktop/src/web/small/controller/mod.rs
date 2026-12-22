//! The local Desktop workspace owns the connection lifetime. Only status travels
//! over its WebSocket. Rust handles frames and inputs directly.
mod package;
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
use rackforge_controller_catalog::compatibility::Terminal;
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpStream,
    time::{self, timeout},
};

const PORT: u16 = 47861;
const DEADLINE: Duration = Duration::from_secs(1);

#[derive(serde::Deserialize)]
pub(in crate::web) struct LinkRequest {
    source: Source,
    #[serde(default)]
    transport: Transport,
    controller: Option<String>,
}

enum Connection {
    Emulator(Terminal),
    Package(package::Driver),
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
    upgrade.on_upgrade(move |socket| run(socket, state, cache, query))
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

async fn run(mut socket: WebSocket, state: WebState, cache: Cache, query: LinkRequest) {
    let mut retry_ms = 700;
    loop {
        if socket.send(Message::Text("waiting".into())).await.is_err() {
            return;
        }
        let acquire = async {
            match query.transport {
                Transport::Emulator => {
                    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, PORT)).await?;
                    Terminal::acquire(stream).await.map(Connection::Emulator)
                }
                #[cfg(desktop_host)]
                Transport::Usb => package::Driver::open(
                    state.controllers_root.clone(),
                    query.controller.as_deref(),
                )
                .await
                .map(Connection::Package),
                #[cfg(not(desktop_host))]
                Transport::Usb => Err(anyhow!("USB requires Desktop")),
            }
        };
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
    terminal: &mut Connection,
    state: &WebState,
    cache: &Cache,
    source: Source,
) -> Result<()> {
    let (viewport, fps) = match &*terminal {
        Connection::Emulator(link) => (link.viewport, link.fps),
        Connection::Package(link) => (link.viewport, link.fps),
    };
    let mut interval = time::interval(Duration::from_secs_f64(1.0 / f64::from(fps)));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let poll = !matches!(source, Source::Components);
    #[cfg(desktop_host)]
    let session = match &*terminal {
        Connection::Package(link) if poll && link.controls => Some(link.profile.clone()),
        Connection::Emulator(link) if poll && link.controls => Some(link.profile()),
        _ => None,
    }
    .map(crate::small_controls::resolve_surface)
    .transpose()?
    .map(|profile| ControlSession {
        profile: std::sync::Arc::new(profile),
        channel: state.control.clone(),
    });
    #[cfg(desktop_host)]
    let mut registered = false;
    let mut inputs = Vec::new();
    loop {
        interval.tick().await;
        inputs = timeout(DEADLINE, async {
            let mut screen = resolve_batch(state, cache, source, viewport, &inputs)
                .await
                .map_err(|status| anyhow!("{status}"))?;
            screen.set_animation_time(cache.animation_start.get_or_init(Instant::now).elapsed());
            let (gestures, messages) = match &mut *terminal {
                Connection::Package(link) => link.sync(screen, poll).await?,
                Connection::Emulator(link) => {
                    let gestures = link.sync(screen).await?;
                    #[cfg(desktop_host)]
                    if session.is_some() {
                        (gestures, link.read_controls().await?)
                    } else {
                        (gestures, Vec::new())
                    }
                    #[cfg(not(desktop_host))]
                    (gestures, Vec::new())
                }
            };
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
