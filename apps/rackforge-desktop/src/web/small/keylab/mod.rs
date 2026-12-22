//! The local Desktop workspace owns the connection lifetime. Only status travels
//! over its WebSocket. Rust handles frames and inputs directly.
mod protocol;
#[cfg(test)]
mod tests;

use super::{Cache, Source, WebState, resolve_batch};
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
use protocol::Terminal;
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
    upgrade.on_upgrade(move |socket| run(socket, state, cache, query.source))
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

async fn run(mut socket: WebSocket, state: WebState, cache: Cache, source: Source) {
    loop {
        if socket.send(Message::Text("waiting".into())).await.is_err() {
            return;
        }
        let acquire = async {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, PORT)).await?;
            Terminal::acquire(stream).await
        };
        let result = tokio::select! {
            biased;
            _=socket.recv()=>return,
            result=timeout(DEADLINE,acquire)=>result,
        };
        if let Ok(Ok(mut terminal)) = result {
            if socket.send(Message::Text("linked".into())).await.is_err() {
                return;
            }
            tokio::select! {
                biased;
                _=socket.recv()=>return,
                _=drive(&mut terminal,&state,&cache,source)=>{}
            }
            if socket.send(Message::Text("waiting".into())).await.is_err() {
                return;
            }
        }
        tokio::select! {
            _=socket.recv()=>return,
            _=time::sleep(Duration::from_millis(700))=>{}
        }
    }
}

async fn drive(
    terminal: &mut Terminal,
    state: &WebState,
    cache: &Cache,
    source: Source,
) -> Result<()> {
    let mut interval = time::interval(Duration::from_secs_f64(1.0 / f64::from(terminal.fps)));
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let mut inputs = Vec::new();
    loop {
        interval.tick().await;
        inputs = timeout(DEADLINE, async {
            let mut screen = resolve_batch(state, cache, source, terminal.viewport, &inputs)
                .await
                .map_err(|status| anyhow!("{status}"))?;
            screen.set_animation_time(cache.animation_start.get_or_init(Instant::now).elapsed());
            let gestures = terminal.sync(screen).await?;
            #[cfg(desktop_host)]
            if terminal.controls && !matches!(source, Source::Components) {
                let messages = terminal.read_controls().await?;
                state
                    .control
                    .send(super::DesktopControlCall::SmallControls(messages))
                    .map_err(|_| anyhow!("Desktop control channel closed"))?;
            }
            Ok::<_, anyhow::Error>(gestures)
        })
        .await??;
    }
}
