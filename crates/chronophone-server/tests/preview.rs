//! `studio preview` end to end: the page, a frame over the WebSocket, a reload after an edit of
//! the capsule, and the origin check of the socket. Builds the template's scenes and draws on
//! whatever adapter the machine has (a software one in CI).

use futures_util::{SinkExt as _, StreamExt as _};
use std::time::Duration;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest as _};

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The next text message, skipping nothing else.
async fn next_text(ws: &mut Socket, within: Duration) -> serde_json::Value {
    let msg = tokio::time::timeout(within, ws.next()).await.expect("a message in time").expect("open").unwrap();
    let Message::Text(text) = msg else { panic!("expected text, got {msg:?}") };
    serde_json::from_str(&text).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_over_a_socket_and_reloads_on_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let root =
        chronophone_core::scaffold::create_project("essai", Some("Essai <aperçu>"), Some(tmp.path()), false).unwrap();
    let project = chronophone_core::project::load_project(&root.to_string_lossy()).unwrap();
    let server = chronophone_server::serve_preview(&project, 0).await.unwrap();
    let base = server.url.trim_end_matches('/').to_owned();

    let page = http_get(&format!("{base}/")).await;
    assert!(page.contains("<title>Essai &lt;aperçu&gt;</title>"), "{page}");

    let ws_url = format!("{}/ws", base.replacen("http", "ws", 1));
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let ready = next_text(&mut ws, Duration::from_secs(600)).await;
    assert_eq!(ready["type"], "ready", "{ready}");
    let duration = ready["duration"].as_f64().unwrap();
    assert!(duration > 5.0 && ready["gpu"].as_str().is_some_and(|g| !g.is_empty()));

    ws.send(Message::Text(r#"{"t": 2}"#.into())).await.unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(60), ws.next()).await.unwrap().unwrap().unwrap();
    let Message::Binary(jpeg) = frame else { panic!("expected a frame, got {frame:?}") };
    assert_eq!(&jpeg[..2], [0xff, 0xd8], "a JPEG");
    assert_eq!(jpeg_size(&jpeg), (1280, 720), "720p, as a draft");

    // a longer narration: the preview reloads by itself and says so
    let file = root.join("capsule.json");
    let mut capsule: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    capsule["segments"][0]["text"] =
        "Une phrase bien plus longue que la première, pour que la durée estimée change nettement.".into();
    std::fs::write(&file, serde_json::to_string_pretty(&capsule).unwrap()).unwrap();
    let reloaded = next_text(&mut ws, Duration::from_secs(60)).await;
    assert_eq!(reloaded["type"], "ready", "{reloaded}");
    assert!(reloaded["duration"].as_f64().unwrap() > duration, "{reloaded}");

    // a format whose 720p width is odd (1280×1080 → 853.3×720): the frame takes the 2-D
    // layer's size instead of failing on the even size an encoder needs
    capsule["format"] = serde_json::json!({ "width": 1280, "height": 1080 });
    std::fs::write(&file, serde_json::to_string_pretty(&capsule).unwrap()).unwrap();
    let reloaded = next_text(&mut ws, Duration::from_secs(60)).await;
    assert_eq!(reloaded["type"], "ready", "{reloaded}");
    ws.send(Message::Text(r#"{"t": 2}"#.into())).await.unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(60), ws.next()).await.unwrap().unwrap().unwrap();
    let Message::Binary(jpeg) = frame else { panic!("expected a frame, got {frame:?}") };
    assert_eq!(jpeg_size(&jpeg), (853, 720));

    // an invalid capsule: an error, the last valid preview stays
    std::fs::write(&file, "{").unwrap();
    let error = next_text(&mut ws, Duration::from_secs(60)).await;
    assert_eq!(error["type"], "error", "{error}");
    ws.send(Message::Text(r#"{"t": 1}"#.into())).await.unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(60), ws.next()).await.unwrap().unwrap().unwrap();
    assert!(matches!(frame, Message::Binary(_)), "still drawing");

    // a page of another site cannot open the socket
    let mut req = ws_url.as_str().into_client_request().unwrap();
    req.headers_mut().insert("origin", "https://evil.example".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(req).await.is_err());

    server.close().await;
}

/// Width and height from a JPEG's SOF0 marker.
fn jpeg_size(jpeg: &[u8]) -> (u16, u16) {
    let mut i = 2;
    while i + 9 < jpeg.len() {
        let (marker, len) = (jpeg[i + 1], usize::from(u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]])));
        if (0xc0..=0xc2).contains(&marker) {
            return (u16::from_be_bytes([jpeg[i + 7], jpeg[i + 8]]), u16::from_be_bytes([jpeg[i + 5], jpeg[i + 6]]));
        }
        i += 2 + len;
    }
    panic!("no SOF marker")
}

/// A GET over a plain TCP connection (no HTTP client among the dependencies).
async fn http_get(url: &str) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let rest = url.trim_start_matches("http://");
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let mut s = tokio::net::TcpStream::connect(host).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    out
}
