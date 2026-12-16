//! Both transports use the same rmcp handler. Legacy SSE converts between
//! newline-delimited JSON-RPC and a pair of event stream / POST endpoints.
use crate::Handler;
use anyhow::{Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{
        Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use parking_lot::Mutex;
use rivo_engine::{Engine, Profile};
use rmcp::{
    ServiceExt,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde::Deserialize;
use std::{collections::HashMap, convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const REQUEST_LIMIT: usize = 4 * 1024 * 1024;
#[derive(Clone)]
struct StateData {
    handler: Handler,
    sessions: Arc<Mutex<HashMap<Uuid, mpsc::Sender<String>>>>,
    shutdown: CancellationToken,
}
#[derive(Clone)]
struct Gate {
    address: SocketAddr,
    auth: Option<String>,
}
async fn authorize(
    State(gate): State<Gate>,
    req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::FORBIDDEN)?;
    if host != gate.address.to_string() && host != format!("localhost:{}", gate.address.port()) {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(origin) = headers.get(header::ORIGIN)
        && origin.to_str().ok() != Some(format!("http://{host}").as_str())
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(auth) = gate.auth
        && headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            != Some(&auth)
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let deleting = req.method() == axum::http::Method::DELETE;
    let mut response = next.run(req).await;
    // rmcp closes the session before acknowledging DELETE. Python MCP 1.x
    // expects 200/204 for the completed close and warns on 202.
    if deleting && response.status() == StatusCode::ACCEPTED {
        *response.status_mut() = StatusCode::OK;
    }
    Ok(response)
}
async fn connect(
    State(state): State<StateData>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    let id = Uuid::new_v4();
    let (to_rpc, mut requests) = mpsc::channel::<String>(16);
    {
        let mut live = state.sessions.lock();
        if live.len() >= 64 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        live.insert(id, to_rpc);
    }
    let (events, output) = mpsc::channel::<Result<Event, Infallible>>(8);
    let (rpc, io) = tokio::io::duplex(64 * 1024);
    let (read, mut write) = tokio::io::split(io);
    let cancel = state.shutdown.child_token();
    let handler = state.handler;
    let rpc_cancel = cancel.clone();
    tokio::spawn(async move {
        if let Ok(service) = handler
            .serve_with_ct(tokio::io::split(rpc), rpc_cancel)
            .await
        {
            let _ = service.waiting().await;
        }
    });
    tokio::spawn(async move {
        let _guard = cancel.clone().drop_guard();
        let forward = async {
            let endpoint = format!("/messages?sessionId={id}");
            if events
                .send(Ok(Event::default().event("endpoint").data(endpoint)))
                .await
                .is_err()
            {
                return;
            }
            let mut lines = BufReader::new(read).lines();
            let writer = async {
                while let Some(msg) = requests.recv().await {
                    if write.write_all(msg.as_bytes()).await.is_err()
                        || write.write_all(b"\n").await.is_err()
                    {
                        break;
                    }
                }
            };
            let reader = async {
                while let Ok(Some(line)) = lines.next_line().await {
                    if events
                        .send(Ok(Event::default().event("message").data(line)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            };
            tokio::select! { _=writer=>{}, _=reader=>{} }
        };
        tokio::select! {
            _=forward=>{},
            _=events.closed()=>{},
            _=cancel.cancelled()=>{},
        }
        state.sessions.lock().remove(&id);
    });
    Ok(Sse::new(ReceiverStream::new(output))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

#[derive(Deserialize)]
struct Session {
    #[serde(rename = "sessionId")]
    id: Uuid,
}
async fn post_message(
    State(state): State<StateData>,
    Query(session): Query<Session>,
    Json(body): Json<serde_json::Value>,
) -> StatusCode {
    let tx = state.sessions.lock().get(&session.id).cloned();
    let Some(tx) = tx else {
        return StatusCode::NOT_FOUND;
    };
    if !body.is_object() {
        return StatusCode::BAD_REQUEST;
    }
    match tx.try_send(body.to_string()) {
        Ok(()) => StatusCode::ACCEPTED,
        Err(mpsc::error::TrySendError::Closed(_)) => StatusCode::GONE,
        Err(mpsc::error::TrySendError::Full(_)) => StatusCode::TOO_MANY_REQUESTS,
    }
}

pub async fn serve(engine: Arc<Engine>, port: u16, token: Option<String>) -> Result<()> {
    let auth = token
        .filter(|v| !v.trim().is_empty())
        .map(|v| format!("Bearer {v}"));
    ensure!(
        auth.is_some() || engine.config.profile == Profile::ReadOnly,
        "Set RIVO_TOKEN to protect HTTP access to trusted projects"
    );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let address = listener.local_addr()?;
    let handler = Handler::new(engine)?;
    let shutdown = CancellationToken::new();
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(true)
        .with_max_request_body_bytes(REQUEST_LIMIT)
        .with_cancellation_token(shutdown.clone());
    let state = StateData {
        handler: handler.clone(),
        sessions: Arc::default(),
        shutdown: shutdown.clone(),
    };
    let stream = StreamableHttpService::<_, LocalSessionManager>::new(
        move || Ok(handler.clone()),
        Default::default(),
        config,
    );
    let router = Router::new()
        .route_service("/stream", stream.clone())
        .route_service("/mcp", stream)
        .route("/sse", get(connect))
        .route("/messages", post(post_message))
        .with_state(state)
        .layer(DefaultBodyLimit::max(REQUEST_LIMIT))
        .layer(middleware::from_fn_with_state(
            Gate { address, auth },
            authorize,
        ));
    eprintln!("Rivo MCP http://{address}/stream (legacy /sse)");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            shutdown.cancel();
        })
        .await?;
    Ok(())
}
