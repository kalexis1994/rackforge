//! The local Desktop workspace owns the connection lifetime. Only status travels
//! over its WebSocket. Rust handles frames and inputs directly.
mod emulator;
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
use emulator::Terminal;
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
    let mut inputs = Vec::new();
    loop {
        interval.tick().await;
        inputs = timeout(DEADLINE, async {
            let mut screen = resolve_batch(state, cache, source, viewport, &inputs)
                .await
                .map_err(|status| anyhow!("{status}"))?;
            screen.set_animation_time(cache.animation_start.get_or_init(Instant::now).elapsed());
            let poll = !matches!(source, Source::Components);
            let (gestures, messages, controller) = match &mut *terminal {
                Connection::Package(link) => {
                    let (gestures, messages) = link.sync(screen, poll).await?;
                    (
                        gestures,
                        messages,
                        link.controls.then_some(link.id.as_str()),
                    )
                }
                Connection::Emulator(link) => {
                    let gestures = link.sync(screen).await?;
                    #[cfg(desktop_host)]
                    if poll && link.controls {
                        let messages = link.read_controls().await?;
                        (
                            gestures,
                            messages,
                            Some(
                                keylab_essential_mk3::controller::package_profile()
                                    .driver_id
                                    .as_str(),
                            ),
                        )
                    } else {
                        (gestures, Vec::new(), None)
                    }
                    #[cfg(not(desktop_host))]
                    (gestures, Vec::new(), None)
                }
            };
            #[cfg(desktop_host)]
            if let Some(id) = controller.filter(|_| poll) {
                state
                    .control
                    .send(super::DesktopControlCall::SmallControls(
                        id.to_owned(),
                        messages,
                    ))
                    .map_err(|_| anyhow!("Desktop control channel closed"))?;
            }
            Ok::<_, anyhow::Error>(gestures)
        })
        .await??;
    }
}
