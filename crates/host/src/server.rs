//! The local server that plugins and pages connect to.
//!
//! It only listens on this computer. Any website open in a browser on the same
//! computer can still try to reach it, hence the checks on every request.

use std::{path::Path, sync::Arc};

use axum::{
    Router,
    body::Body,
    extract::{Path as UrlPath, Request, State, WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use bakingcore_api::{
    names::{InnerPath, Name},
    rpc,
};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    session,
    shared::{Shared, Status},
};

/// Largest message a plugin can send.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// The TypeScript SDK, ready for pages that use no build tool.
const SDK: &str = include_str!("../assets/sdk.js");

pub(crate) fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route(rpc::PATH, get(connect))
        .route("/sdk.js", get(sdk))
        .route("/plugins/{plugin}/{*path}", get(file))
        .layer(middleware::from_fn_with_state(Arc::clone(&shared), guard))
        .with_state(shared)
}

/// Refuses requests made by websites.
///
/// The host name stops a site that points its own domain at this computer. The
/// origin stops the others.
async fn guard(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    if !is_local(request.headers(), shared.port) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    // The address of a page holds its token.
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn is_local(headers: &HeaderMap, port: u16) -> bool {
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .is_some_and(|host| allowed.iter().any(|allowed| allowed == host));
    // Programs that are not browsers send no origin.
    let origin = headers.get(header::ORIGIN).is_none_or(|origin| {
        origin
            .to_str()
            .ok()
            .and_then(|origin| origin.strip_prefix("http://"))
            .is_some_and(|origin| allowed.iter().any(|allowed| allowed == origin))
    });
    host && origin
}

async fn connect(State(shared): State<Arc<Shared>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| session::serve(socket, shared))
}

async fn sdk() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript")], SDK).into_response()
}

/// Serves the `web` folder of active plugins, and nothing else of theirs.
async fn file(
    State(shared): State<Arc<Shared>>,
    UrlPath((plugin, path)): UrlPath<(String, String)>,
    request: Request<Body>,
) -> Response {
    let find = || {
        let plugin: Name = plugin.parse().ok()?;
        let path: InnerPath = without_load(&path).parse().ok()?;
        let state = shared.lock();
        let plugin = state.plugins.get(&plugin)?;
        if matches!(plugin.status, Status::Disabled | Status::Blocked(_)) {
            return None;
        }
        let web = plugin
            .package
            .folder
            .join(plugin.package.manifest.web.as_str());
        Some((web.join(path.as_str()), web))
    };
    let Some((path, web)) = find() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !is_inside(&path, &web).await {
        return StatusCode::NOT_FOUND.into_response();
    }
    match ServeFile::new(path).oneshot(request).await {
        Ok(response) => response.into_response(),
        Err(never) => match never {},
    }
}

/// Removes the number that addresses given to other plugins begin with.
fn without_load(path: &str) -> &str {
    path.strip_prefix('~')
        .and_then(|path| path.split_once('/'))
        .filter(|(load, _)| load.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(path, |(_, path)| path)
}

/// Follows links, which could lead out of the folder.
async fn is_inside(path: &Path, folder: &Path) -> bool {
    let (path, folder) = tokio::join!(
        tokio::fs::canonicalize(path),
        tokio::fs::canonicalize(folder)
    );
    matches!((path, folder), (Ok(path), Ok(folder)) if path.starts_with(&folder) && path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(host: &'static str, origin: Option<&'static str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static(host));
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
        }
        headers
    }

    #[test]
    fn only_lets_this_computer_in() {
        assert!(is_local(&headers("127.0.0.1:5000", None), 5000));
        assert!(is_local(
            &headers("localhost:5000", Some("http://localhost:5000")),
            5000
        ));
        for (host, origin) in [
            ("evil.example:5000", None),
            ("127.0.0.1:5001", None),
            ("127.0.0.1:5000", Some("https://evil.example")),
            ("127.0.0.1:5000", Some("http://127.0.0.1:8080")),
            ("127.0.0.1:5000", Some("null")),
        ] {
            assert!(!is_local(&headers(host, origin), 5000), "{host} {origin:?}");
        }
        assert!(!is_local(&HeaderMap::new(), 5000));
    }
}
