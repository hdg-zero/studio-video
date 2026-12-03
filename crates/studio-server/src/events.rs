//! Server-sent events fan-out (`EventHub` of `core/server.ts`).

use axum::body::Body;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use futures_util::stream;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

/// Messages kept for a slow client before it skips ahead.
const BACKLOG: usize = 1024;

/// Fan-out of text messages to every connected client.
#[derive(Clone)]
pub struct EventHub {
    tx: broadcast::Sender<String>,
    closed: CancellationToken,
}

impl Default for EventHub {
    fn default() -> Self {
        Self { tx: broadcast::channel(BACKLOG).0, closed: CancellationToken::new() }
    }
}

impl EventHub {
    /// Sends `data` to every client.
    pub fn send(&self, data: String) {
        // no client is not an error
        let _ = self.tx.send(data);
    }

    /// Ends every client's stream (server shutdown).
    pub fn close(&self) {
        self.closed.cancel();
    }

    /// `data: …` lines of one message.
    pub fn frame(data: &str) -> String {
        format!("data: {}\n\n", data.replace('\n', "\ndata: "))
    }

    /// A new client: `first` is sent to it alone (initial state), then every message.
    pub fn attach(&self, first: Option<String>) -> Response {
        let rx = self.tx.subscribe();
        let opening = first.map_or_else(|| ": ok\n\n".to_owned(), |f| Self::frame(&f));
        let rest = stream::unfold((rx, self.closed.clone()), |(mut rx, closed)| async move {
            loop {
                let next = tokio::select! {
                    () = closed.cancelled() => return None,
                    next = rx.recv() => next,
                };
                match next {
                    Ok(data) => return Some((Ok::<_, std::io::Error>(Self::frame(&data)), (rx, closed))),
                    // a client too slow to keep up misses messages; the next project event resyncs it
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        });
        let body = futures_util::StreamExt::chain(stream::iter([Ok(opening)]), rest);
        let mut res = Response::new(Body::from_stream(body));
        let h = res.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        h.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
        res
    }
}
