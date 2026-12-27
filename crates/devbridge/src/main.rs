//! Development and test harness: exposes the real engine over loopback HTTP so the interface can
//! be driven in a browser. Never shipped. Usage: devbridge <port> <profile dir> <ui dist dir>
use afterlight_engine::{Dirs, Engine};
use afterlight_protocol::request::parse_params;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Request, State, rejection::BytesRejection},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{
        Html, IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use futures_util::StreamExt;
use serde_json::json;
use std::{
    path::{Component, Path as FilePath, PathBuf},
    sync::Arc,
};
use tracing_subscriber::{EnvFilter, Layer, filter::filter_fn, layer::SubscriberExt, util::SubscriberInitExt};

type S = (Arc<Engine>, PathBuf);
const MAX_RPC_BYTES: usize = 2 * 1024 * 1024;

async fn rpc(
    State((e, _)): State<S>,
    Path(m): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let refuse = |status| (status, Json(json!({"error": "Invalid request."}))).into_response();
    let bytes = match body {
        Ok(body) => body,
        Err(error) => return refuse(error.status()),
    };
    let json = headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).is_some_and(|value| {
        let mime = value.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        mime == "application/json" || mime.starts_with("application/") && mime.ends_with("+json")
    });
    if !json {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let Some(v) = parse_params(&bytes, MAX_RPC_BYTES) else { return refuse(StatusCode::BAD_REQUEST) };
    match e.dispatch(&m, v).await {
        Ok(v) => Json(v).into_response(),
        Err(x) => (StatusCode::BAD_REQUEST, Json(json!({"error": x.to_string()}))).into_response(),
    }
}

// The harness is for its own browser UI and local test processes. Loopback alone does
// not restrict browser requests to the UI that the harness served.
fn local_request(headers: &HeaderMap, port: u16) -> bool {
    let mut hosts = headers.get_all(header::HOST).iter();
    let Some(host) = hosts.next().and_then(|h| h.to_str().ok()) else { return false };
    if hosts.next().is_some() || (host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}")) {
        return false;
    }
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin_ok = origins.next().is_none_or(|o| o.as_bytes() == format!("http://{host}").as_bytes());
    origin_ok
        && origins.next().is_none()
        && headers.get("sec-fetch-site").is_none_or(|site| site == "same-origin" || site == "none")
}

async fn asset(State((_, ui)): State<S>, uri: axum::http::Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    if rel.contains(['\\', ':']) || !FilePath::new(rel).components().all(|part| matches!(part, Component::Normal(_))) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(root) = ui.canonicalize() else { return Html(String::new()).into_response() };
    let inside = |name: &str| root.join(name).canonicalize().ok().filter(|p| p.starts_with(&root) && p.is_file());
    let Some(p) = inside(rel) else {
        let index = inside("index.html").and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        return Html(index).into_response();
    };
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
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(filter_fn(|meta| afterlight_protocol::diagnostic_target(meta.target()))),
        )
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
    let l = tokio::net::TcpListener::bind(("127.0.0.1", a[1].parse::<u16>()?)).await?;
    let port = l.local_addr()?.port();
    let app = Router::new()
        .route("/rpc/{method}", post(rpc))
        // What Windows does when somebody clicks a link.
        .route("/clicked", post(|State((e, _)): State<S>, link: String| async move { e.clicked([link]) }))
        .route("/events", ev)
        .fallback(asset)
        .layer(DefaultBodyLimit::max(MAX_RPC_BYTES))
        .layer(middleware::from_fn(move |request: Request, next: Next| async move {
            if !local_request(request.headers(), port) {
                return StatusCode::FORBIDDEN.into_response();
            }
            next.run(request).await
        }))
        .with_state((e.clone(), a.get(3).cloned().unwrap_or_default().into()));
    println!("ready");
    tokio::select! { r = axum::serve(l, app) => r?, _ = tokio::signal::ctrl_c() => {} }
    e.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_accepts_its_browser_origin_and_local_test_runner() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:7400".parse().unwrap());
        assert!(local_request(&headers, 7400));
        headers.insert(header::ORIGIN, "http://127.0.0.1:7400".parse().unwrap());
        headers.insert("sec-fetch-site", "same-origin".parse().unwrap());
        assert!(local_request(&headers, 7400));
        headers.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(!local_request(&headers, 7400));
        headers.remove("sec-fetch-site");
        headers.insert(header::ORIGIN, "http://127.0.0.1:7500".parse().unwrap());
        assert!(!local_request(&headers, 7400));
        headers.remove(header::ORIGIN);
        headers.insert(header::HOST, "example.invalid:7400".parse().unwrap());
        assert!(!local_request(&headers, 7400));
    }
}
