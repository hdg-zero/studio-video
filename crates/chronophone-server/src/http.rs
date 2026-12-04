//! HTTP plumbing of the servers: errors with a status, JSON in and out, host and origin checks
//! (`ui/http.ts`).

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chronophone_protocol::{ApiError, ApiIssue};
use serde_json::Value;

/// Largest JSON body.
const MAX_JSON: usize = 2 << 20;

/// An error answered with its status and a JSON body.
#[derive(Debug, Clone)]
pub struct HttpError {
    /// HTTP status.
    pub status: StatusCode,
    /// Message.
    pub message: String,
    /// Validation problems.
    pub issues: Option<Vec<ApiIssue>>,
}

impl HttpError {
    /// An error with this status.
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message: message.into(),
            issues: None,
        }
    }

    /// 422 with the issues, one `path : message` line each (zod's `parse` in the TypeScript
    /// server).
    pub fn invalid(issues: Vec<ApiIssue>) -> Self {
        let text = issues
            .iter()
            .map(|i| format!("{} : {}", if i.path.is_empty() { "(racine)" } else { &i.path }, i.message))
            .collect::<Vec<_>>()
            .join("\n");
        Self { status: StatusCode::UNPROCESSABLE_ENTITY, message: text, issues: Some(issues) }
    }
}

impl From<chronophone_core::Error> for HttpError {
    fn from(e: chronophone_core::Error) -> Self {
        Self::new(500, e.to_string())
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let body = ApiError { error: self.message, issues: self.issues };
        json_status(&chronophone_protocol::to_value(&body), self.status)
    }
}

/// Result of a handler.
pub type HttpResult<T = Response> = Result<T, HttpError>;

/// A JSON answer (`JSON.stringify` layout), never cached.
pub fn json_status(body: &Value, status: StatusCode) -> Response {
    let text = chronophone_core::json::stringify(body);
    let mut res = Response::new(Body::from(text));
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// A JSON answer with status 200.
pub fn json(body: &Value) -> Response {
    json_status(body, StatusCode::OK)
}

/// An empty answer.
pub fn empty(status: u16) -> Response {
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    res
}

/// The JSON body of a request: 415 when it is not declared as JSON, 413 above 2 MiB, 400 when it
/// does not parse.
pub async fn read_json(headers: &HeaderMap, body: Body) -> HttpResult<Value> {
    let declared = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !declared.starts_with("application/json") {
        return Err(HttpError::new(415, "expected application/json"));
    }
    let bytes = axum::body::to_bytes(body, MAX_JSON).await.map_err(|_| HttpError::new(413, "body too large"))?;
    serde_json::from_slice(&bytes).map_err(|_| HttpError::new(400, "invalid JSON"))
}

/// The `host:port` names a server answers to: the address it listens on, `localhost`,
/// `127.0.0.1` and `[::1]`.
pub fn allowed_hosts(host: &str, port: u16) -> Vec<String> {
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
    [host.as_str(), "localhost", "127.0.0.1", "[::1]"].iter().map(|h| format!("{h}:{port}")).collect()
}

/// Rejects requests for another host name (DNS rebinding), and cross-site requests that change
/// something. WebSocket upgrades are GETs that browsers send across sites: they must come from
/// the same origin too (an addition of the Rust studio, whose preview streams over a WebSocket).
pub fn check_origin(method: &Method, headers: &HeaderMap, allowed: &[String]) -> HttpResult<()> {
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !allowed.iter().any(|h| h == host) {
        return Err(HttpError::new(403, format!("unexpected host \"{host}\"")));
    }
    let upgrade = headers.contains_key(header::UPGRADE);
    let changes = method != Method::GET && method != Method::HEAD;
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && (changes || upgrade)
        && origin_host(origin) != Some(host)
    {
        return Err(HttpError::new(403, "cross-site request"));
    }
    Ok(())
}

/// `new URL(origin).host`: what follows the scheme, without a path.
fn origin_host(origin: &str) -> Option<&str> {
    let rest = origin.split_once("://")?.1;
    Some(rest.split('/').next().unwrap_or(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn hosts_and_origins() {
        let allowed = allowed_hosts("127.0.0.1", 8123);
        let ok = headers(&[("host", "localhost:8123")]);
        assert!(check_origin(&Method::GET, &ok, &allowed).is_ok());
        let rebinding = headers(&[("host", "evil.example:8123")]);
        assert_eq!(check_origin(&Method::GET, &rebinding, &allowed).unwrap_err().status, 403);
        let cross = headers(&[("host", "127.0.0.1:8123"), ("origin", "https://evil.example")]);
        assert!(check_origin(&Method::GET, &cross, &allowed).is_ok());
        assert_eq!(check_origin(&Method::POST, &cross, &allowed).unwrap_err().message, "cross-site request");
        let same = headers(&[("host", "127.0.0.1:8123"), ("origin", "http://127.0.0.1:8123")]);
        assert!(check_origin(&Method::POST, &same, &allowed).is_ok());
        let ws = headers(&[("host", "127.0.0.1:8123"), ("origin", "https://evil.example"), ("upgrade", "websocket")]);
        assert!(check_origin(&Method::GET, &ws, &allowed).is_err());
        assert_eq!(allowed_hosts("::1", 1)[0], "[::1]:1");
    }

    #[test]
    fn validation_errors_list_their_paths() {
        let e = HttpError::invalid(vec![
            ApiIssue { path: String::new(), message: "a".into() },
            ApiIssue { path: "x.0".into(), message: "b".into() },
        ]);
        assert_eq!(e.message, "(racine) : a\nx.0 : b");
        assert_eq!(e.status, 422);
    }
}
