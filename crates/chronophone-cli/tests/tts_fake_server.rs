//! `studio tts` and `studio voices` against local fake servers: never the real, paid APIs.
//!
//! Checks the request (endpoint, key, body), the cache (only stale clips are requested), the
//! retries, the fatal client errors, resampling and the manifest written.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
struct Request {
    path: String,
    auth: String,
    body: String,
}

/// Serves `respond(request, count of earlier requests for the same body)` on 127.0.0.1.
fn serve(
    respond: impl Fn(&Request, usize) -> (u16, &'static str, Vec<u8>) + Send + 'static,
) -> (String, Arc<Mutex<Vec<Request>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::<Request>::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
            let (mut len, mut auth) = (0, String::new());
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => len = v.trim().parse().unwrap(),
                    "authorization" => v.trim().clone_into(&mut auth),
                    _ => {}
                }
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let req = Request { path, auth, body: String::from_utf8(body).unwrap() };
            let earlier = seen.lock().unwrap().iter().filter(|r| r.body == req.body && r.path == req.path).count();
            seen.lock().unwrap().push(req.clone());
            let (status, kind, data) = respond(&req, earlier);
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                data.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&data);
        }
    });
    (addr, log)
}

fn project(dir: &std::path::Path, segments: &Value) {
    std::fs::create_dir_all(dir).unwrap();
    let capsule = json!({
        "title": "Essai",
        "voice": { "model": "fish-audio/s2.1-pro-free:free", "voice": "v1", "concurrency": 2 },
        "segments": segments,
    });
    std::fs::write(dir.join("capsule.json"), capsule.to_string()).unwrap();
}

fn studio(args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_chronophone"));
    c.args(args).env("NO_COLOR", "1").env("NO_PROXY", "127.0.0.1").env("no_proxy", "127.0.0.1");
    for k in ["OPENROUTER_API_KEY", "OR_KEY", "key_or", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        c.env_remove(k);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

#[test]
fn generates_caches_retries_and_resamples() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("p");
    project(
        &dir,
        &json!([
            { "id": "a", "text": "Bonjour." },
            { "id": "b", "text": "Deuxième 24K." },
            { "id": "c", "text": "Instable." },
        ]),
    );
    // 0.5 s at 44.1 kHz; 1 s at 24 kHz for "24K"; a 503 on the first try of "Instable"
    let (url, log) = serve(|r, earlier| {
        if r.body.contains("Instable") && earlier == 0 {
            return (503, "text/plain", b"busy".to_vec());
        }
        if r.body.contains("24K") {
            return (200, "audio/pcm;rate=24000", vec![0; 48_000]);
        }
        (200, "audio/pcm;rate=44100", vec![0; 44_100])
    });
    let endpoint = format!("{url}/api/v1/audio/speech");
    let env = [("CHRONOPHONE_OPENROUTER_URL", endpoint.as_str()), ("OPENROUTER_API_KEY", "cle-de-test")];
    let p = dir.to_string_lossy().into_owned();

    let (code, out, err) = studio(&["tts", &p, "--json"], &env);
    assert_eq!(code, 0, "{err}");
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), json!({ "kind": "tts", "clips": 3 }));
    assert!(err.starts_with("0 clip(s) en cache, 3 à générer (fish-audio/s2.1-pro-free:free)\n"), "{err}");

    let reqs = log.lock().unwrap().clone();
    assert_eq!(reqs.len(), 4, "one retry");
    for r in &reqs {
        assert_eq!(r.path, "/api/v1/audio/speech");
        assert_eq!(r.auth, "Bearer cle-de-test");
    }
    assert!(reqs.iter().any(|r| r.body
        == r#"{"model":"fish-audio/s2.1-pro-free:free","input":"Bonjour.","response_format":"pcm","voice":"v1"}"#));

    let manifest = std::fs::read_to_string(dir.join("voice/manifest.json")).unwrap();
    let hash = |text: &str| chronophone_core::voice::clip_hash("fish-audio/s2.1-pro-free:free", Some("v1"), text);
    let expected = format!(
        "{{\n \"model\": \"fish-audio/s2.1-pro-free:free\",\n \"voice\": \"v1\",\n \"clips\": {{\n  \"a\": {{\n   \"hash\": \"{}\",\n   \"dur\": 0.5\n  }},\n  \"b\": {{\n   \"hash\": \"{}\",\n   \"dur\": 1\n  }},\n  \"c\": {{\n   \"hash\": \"{}\",\n   \"dur\": 0.5\n  }}\n }}\n}}\n",
        hash("Bonjour."),
        hash("Deuxième 24K."),
        hash("Instable.")
    );
    assert_eq!(manifest, expected);
    assert_eq!(std::fs::metadata(dir.join("voice/b.pcm")).unwrap().len(), 88_200, "resampled to 44.1 kHz");

    // cached: no request at all
    let (code, _, err) = studio(&["tts", &p], &env);
    assert_eq!(code, 0, "{err}");
    assert_eq!(log.lock().unwrap().len(), 4);
    assert!(err.starts_with("3 clip(s) en cache, 0 à générer"));

    // --only regenerates just that clip
    let (code, _, _) = studio(&["tts", &p, "--only", "a"], &env);
    assert_eq!(code, 0);
    assert_eq!(log.lock().unwrap().len(), 5);
}

#[test]
fn client_errors_are_fatal_and_keep_finished_clips() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("p");
    project(&dir, &json!([{ "id": "a", "text": "Refusé." }]));
    let (url, log) = serve(|_, _| (402, "application/json", br#"{"error":"no credit"}"#.to_vec()));
    let env = [("CHRONOPHONE_OPENROUTER_URL", url.as_str()), ("OPENROUTER_API_KEY", "x")];
    let (code, out, err) = studio(&["tts", &dir.to_string_lossy(), "--json"], &env);
    assert_eq!(code, 1);
    assert_eq!(out, "{\"error\":\"HTTP 402 for \\\"a\\\": {\\\"error\\\":\\\"no credit\\\"}\"}\n");
    assert!(err.ends_with("✗ HTTP 402 for \"a\": {\"error\":\"no credit\"}\n"), "{err}");
    assert_eq!(log.lock().unwrap().len(), 1, "no retry on 4xx");
    assert_eq!(
        std::fs::read_to_string(dir.join("voice/manifest.json")).unwrap(),
        "{\n \"model\": \"fish-audio/s2.1-pro-free:free\",\n \"voice\": \"v1\",\n \"clips\": {}\n}\n"
    );
}

#[test]
fn no_key_no_request() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("p");
    project(&dir, &json!([{ "id": "a", "text": "x" }]));
    let (url, log) = serve(|_, _| (200, "audio/pcm", vec![]));
    let (code, _, err) = studio(&["tts", &dir.to_string_lossy()], &[("CHRONOPHONE_OPENROUTER_URL", url.as_str())]);
    assert_eq!(code, 1);
    assert!(err.contains("no OpenRouter key: export OPENROUTER_API_KEY=…"));
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn voice_search() {
    let (url, log) = serve(|_, _| {
        let body = json!({ "items": [
            { "_id": "abc", "title": "Narrateur posé", "languages": ["fr"], "task_count": 1234, "description": "Voix\n  grave\tet calme" },
            { "_id": "def", "title": "Sans rien" },
        ]});
        (200, "application/json", body.to_string().into_bytes())
    });
    let fish = format!("{url}/model");
    let (code, out, _) =
        studio(&["voices", "--query", "narr ateur", "--n", "5"], &[("CHRONOPHONE_FISH_URL", fish.as_str())]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "abc | Narrateur posé | fr | 1234 usages | Voix grave et calme\ndef | Sans rien |  | 0 usages | \n"
    );
    let path = log.lock().unwrap()[0].path.clone();
    assert_eq!(path, "/model?page_size=5&language=fr&sort_by=task_count&title=narr+ateur");
}
