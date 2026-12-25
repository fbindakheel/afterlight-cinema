//! Development and test harness: exposes the real engine over loopback HTTP so the interface can
//! be driven in a browser. Never shipped. Usage: devbridge <port> <profile dir> <ui dist dir>
use afterlight_engine::{Dirs, Engine};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::{
        Html, IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

type S = (Arc<Engine>, PathBuf);
async fn rpc(State((e, _)): State<S>, Path(m): Path<String>, Json(v): Json<Value>) -> Response {
    match e.dispatch(&m, v).await {
        Ok(v) => Json(v).into_response(),
        Err(x) => (StatusCode::BAD_REQUEST, Json(json!({"error": x.to_string()}))).into_response(),
    }
}
async fn asset(State((_, ui)): State<S>, uri: axum::http::Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let p = ui.join(rel);
    if rel.contains("..") || !p.is_file() {
        return Html(std::fs::read_to_string(ui.join("index.html")).unwrap_or_default()).into_response();
    }
    let t = match p.extension().and_then(|e| e.to_str()) {
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("woff2") => "font/woff2",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    ([("content-type", t)], std::fs::read(p).unwrap_or_default()).into_response()
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let a: Vec<String> = std::env::args().collect();
    let d = PathBuf::from(&a[2]);
    let res = std::env::var("AFTERLIGHT_RESOURCES").map(PathBuf::from).unwrap_or_else(|_| "services".into());
    let opts: Vec<(String, String)> = std::env::var("AFTERLIGHT_MPV")
        .unwrap_or_else(|_| "vo=null,ao=null".into())
        .split(',')
        .filter_map(|x| x.split_once('='))
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
    let e = Engine::start(
        Dirs {
            data: d.join("data"),
            cache: d.join("cache"),
            downloads: d.join("downloads"),
            pictures: d.join("pictures"),
            resources: res,
        },
        opts,
    )
    .await?;
    // The interface test for updates brings its own list, files and key.
    if let Ok(from) = std::env::var("AFTERLIGHT_TEST_UPDATES") {
        *e.updates.list.lock() = format!("{from}/list");
        *e.updates.files.lock() = format!("{from}/files");
        *e.updates.key.lock() = std::env::var("AFTERLIGHT_TEST_KEY").ok();
        e.updates_begin(afterlight_engine::update::Kind::Setup, Box::new(|_, _, _| Ok(())));
    }
    if let Ok(from) = std::env::var("AFTERLIGHT_TEST_FIND") {
        *e.finder.open.lock() = format!("{from}/open");
        *e.finder.subdl.lock() = format!("{from}/subdl");
        *e.finder.subdl_files.lock() = format!("{from}/files");
    }
    let ev =
        get(|State((e, _)): State<S>| async move {
            Sse::new(tokio_stream::wrappers::BroadcastStream::new(e.subscribe()).filter_map(|x| async {
                x.ok().map(|v| Ok::<_, std::convert::Infallible>(Event::default().data(v.to_string())))
            }))
            .keep_alive(KeepAlive::default())
        });
    let app = Router::new()
        .route("/rpc/{method}", post(rpc))
        // What Windows does when somebody clicks a link.
        .route("/clicked", post(|State((e, _)): State<S>, link: String| async move { e.clicked([link]) }))
        .route("/events", ev)
        .fallback(asset)
        .with_state((e.clone(), a.get(3).cloned().unwrap_or_default().into()));
    let l = tokio::net::TcpListener::bind(("127.0.0.1", a[1].parse::<u16>()?)).await?;
    println!("ready");
    tokio::select! { r = axum::serve(l, app) => r?, _ = tokio::signal::ctrl_c() => {} }
    e.shutdown().await;
    Ok(())
}
