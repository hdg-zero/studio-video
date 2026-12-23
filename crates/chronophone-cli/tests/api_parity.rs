//! Parity of `studio ui` with the TypeScript studio's server, seen from outside: the same
//! requests, sent to both servers over copies of the same projects, must get the same status,
//! the same content type and the same body (once times, ports, job ids and folders are masked).
//!
//! Needs the TypeScript studio, built (`packages/ui/dist` included): `STUDIO_ORACLE_HOME=/path/to/studio
//! cargo test -p chronophone-cli --test api_parity`. Without that variable the test is skipped (and
//! says so). No network is used: the OpenRouter key variables are removed, and voices are not
//! searched.

// the two sides are named alike on purpose (`…_ts`, `…_rs`)
#![allow(clippy::similar_names)]

use serde_json::Value;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const PROJECTS: [&str; 2] = ["studio-demo", "tout-est-code"];

/// A command that must succeed. Copies use `cp -R --preserve=timestamps` and not `cp -a`: the
/// staleness checks need the timestamps, and owners, modes or ACLs cannot always be carried over
/// from the oracle's file system (`cp -a` then fails).
fn sh(cmd: &str, args: &[&str]) {
    let st = Command::new(cmd).args(args).status().expect(cmd);
    assert!(st.success(), "{cmd} {args:?}");
}

/// Copies of the projects (a silent PCM file for every clip of the voice manifests), an invalid
/// project and a folder without capsule, with the same timestamps on both sides.
fn workspace(oracle: &Path, root: &Path) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("projects")).unwrap();
    for p in PROJECTS {
        let dest = root.join("projects").join(p);
        sh(
            "cp",
            &[
                "-R",
                "--preserve=timestamps",
                &oracle.join("projects").join(p).to_string_lossy(),
                &dest.to_string_lossy(),
            ],
        );
        let _ = std::fs::remove_dir_all(dest.join(".studio"));
        let _ = std::fs::remove_dir_all(dest.join("out"));
        let manifest = dest.join("voice/manifest.json");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            let m: Value = serde_json::from_str(&text).unwrap();
            for (id, clip) in m["clips"].as_object().unwrap() {
                let samples = (clip["dur"].as_f64().unwrap() * 44_100.0).round() as usize;
                std::fs::write(dest.join("voice").join(format!("{id}.pcm")), vec![0u8; samples * 2]).unwrap();
            }
        }
    }
    std::fs::create_dir_all(root.join("projects/casse")).unwrap();
    std::fs::write(root.join("projects/casse/capsule.json"), r#"{"title": "", "segments": [{"id": "A"}]}"#).unwrap();
    std::fs::create_dir_all(root.join("projects/vide")).unwrap();
    std::fs::create_dir_all(root.join("projects/tout-est-code/media")).unwrap();
    std::fs::write(root.join("projects/tout-est-code/media/photo.png"), b"\x89PNG not really, 32 bytes long..")
        .unwrap();
    sh("find", &[&root.to_string_lossy(), "-exec", "touch", "-h", "-d", "2026-01-01T00:00:00Z", "{}", "+"]);
}

/// A server and its address.
struct Server {
    child: Child,
    base: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start(program: &[String], root: &Path, oracle: &Path) -> Server {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(&program[0])
        .args(&program[1..])
        .args(["ui", "--port", &port.to_string()])
        .current_dir(root)
        .env("STUDIO_PROJECTS", root.join("projects"))
        .env("STUDIO_UI_DIST", oracle.join("packages/ui/dist"))
        .env("NO_COLOR", "1")
        // the TypeScript studio does not align segments on frames (ADR 0026)
        .env("CHRONOPHONE_TIMELINE", "ms")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OR_KEY")
        .env_remove("key_or")
        .env_remove("BRAVE_API_KEY")
        .env_remove("TAVILY_API_KEY")
        .env_remove("CHRONOPHONE_PROJECTS")
        .env_remove("CHRONOPHONE_UI_DIST")
        .env_remove("CHRONOPHONE_AI_MODEL")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("server");
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(err.read_line(&mut line).unwrap() > 0, "server ended before listening");
        if line.contains("interface : http") {
            break;
        }
    }
    std::thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));
    Server { child, base: format!("http://127.0.0.1:{port}") }
}

/// One request: method, path, headers, body.
struct Req {
    method: &'static str,
    path: String,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn get(path: &str) -> Req {
    Req { method: "GET", path: path.to_owned(), headers: Vec::new(), body: Vec::new() }
}

fn send(method: &'static str, path: &str, content_type: &str, body: &[u8]) -> Req {
    Req { method, path: path.to_owned(), headers: vec![("content-type", content_type.to_owned())], body: body.to_vec() }
}

fn with(mut r: Req, name: &'static str, value: &str) -> Req {
    r.headers.push((name, value.to_owned()));
    r
}

/// What is compared.
#[derive(Debug, PartialEq)]
struct Answer {
    status: u16,
    content_type: String,
    extra: Vec<String>,
    body: Value,
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.chars()
            .enumerate()
            .all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// Masks what differs between two runs: times, durations of work, job ids, the workspace and
/// the port.
fn mask(v: &mut Value, root: &str, base: &str) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if k == "$schema" {
                    // the installation's schema, relative to the project
                    *x = Value::from("<schema>");
                    continue;
                }
                let timed = matches!(
                    k.as_str(),
                    "mtime" | "created" | "started" | "ended" | "time" | "seconds" | "rate" | "eta"
                );
                if timed && x.is_number() {
                    *x = Value::from("<t>");
                } else {
                    mask(x, root, base);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| mask(x, root, base)),
        Value::String(s) => {
            if is_uuid(s) {
                *s = "<id>".into();
            } else {
                // the tool's name (ADR 0023)
                *s = s.replace(root, "<root>").replace(base, "<base>").replace("chronophone", "studio");
            }
        }
        _ => {}
    }
}

async fn ask(client: &reqwest::Client, server: &Server, root: &Path, r: &Req) -> Answer {
    let method = reqwest::Method::from_bytes(r.method.as_bytes()).unwrap();
    let mut b = client.request(method, format!("{}{}", server.base, r.path)).body(r.body.clone());
    for (k, v) in &r.headers {
        b = b
            .header(*k, v.replace("<base>", &server.base).replace("<host>", server.base.trim_start_matches("http://")));
    }
    let res = b.send().await.expect("request");
    let status = res.status().as_u16();
    let h = res.headers();
    let header = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let content_type = header("content-type");
    // the TypeScript server sends JSON chunked, and no length for an empty body
    let sized = !content_type.starts_with("application/json") && !matches!(header("content-length").as_str(), "" | "0");
    let extra = ["content-range", "content-length", "accept-ranges", "cache-control", "location"]
        .iter()
        .filter(|n| sized || **n != "content-length")
        .map(|n| format!("{n}: {}", header(n).replace(&server.base, "<base>")))
        .collect();
    let bytes = res.bytes().await.unwrap();
    let mut body = if content_type.starts_with("application/json") {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    } else {
        Value::String(format!("{} bytes, sha {}", bytes.len(), chronophone_core::util::sha256([&bytes[..]])))
    };
    mask(&mut body, &root.join("projects").to_string_lossy(), &server.base);
    Answer { status, content_type, extra, body }
}

/// The first message of `/api/events`, masked.
async fn hello(client: &reqwest::Client, server: &Server, root: &Path) -> Value {
    let mut res = client.get(format!("{}/api/events", server.base)).send().await.expect("events");
    assert_eq!(res.headers()["content-type"], "text/event-stream");
    let mut text = String::new();
    while !text.contains("\n\n") {
        let chunk = res.chunk().await.unwrap().expect("a first message");
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    let data: String = text.split("\n\n").next().unwrap().lines().map(|l| l.trim_start_matches("data: ")).collect();
    let mut v: Value = serde_json::from_str(&data).unwrap();
    mask(&mut v, &root.join("projects").to_string_lossy(), &server.base);
    v
}

/// The scenario, in order (later requests see what earlier ones changed).
fn scenario() -> Vec<Req> {
    let json = "application/json";
    let capsule = |title: &str| {
        let mut c: Value = serde_json::from_str(include_str!("fixtures/api_capsule.json")).unwrap();
        c["title"] = title.into();
        serde_json::to_vec(&c).unwrap()
    };
    vec![
        get("/api/projects"),
        get("/api/projects/studio-demo"),
        get("/api/projects/tout-est-code"),
        get("/api/projects/casse"),
        get("/api/projects/vide"),
        get("/api/projects/Bad"),
        get("/api/nope"),
        get("/api/projects/a/b/c/d"),
        get("/api/jobs"),
        get("/api/ai/status"),
        send("POST", "/api/ai/chat", json, b"{}"),
        get("/api/ai/nope"),
        send("POST", "/api/ai/apply", json, b"{}"),
        send(
            "POST",
            "/api/ai/apply",
            json,
            br#"{"project":"studio-demo","plan":{"edits":[{"op":"remove","id":"absent"}],"scenes":[]}}"#,
        ),
        send("POST", "/api/ai/apply", json, br#"{"project":"nope","plan":{"edits":[],"scenes":[]}}"#),
        send("POST", "/api/ai/undo", json, br#"{"project":"studio-demo","undo":"x"}"#),
        send(
            "POST",
            "/api/ai/undo",
            json,
            br#"{"project":"studio-demo","undo":"7d444840-9dc0-41d6-9b0c-8a1f2c3d4e5f"}"#,
        ),
        Req { method: "DELETE", path: "/api/jobs/nope".into(), headers: Vec::new(), body: Vec::new() },
        send("POST", "/api/projects/tout-est-code/jobs", "text/plain", b"{}"),
        send("POST", "/api/projects/tout-est-code/jobs", json, b"{nope"),
        send("POST", "/api/projects/tout-est-code/jobs", json, br#"{"kind":"x"}"#),
        send(
            "POST",
            "/api/projects/tout-est-code/jobs",
            json,
            br#"{"kind":"render","options":{"output":"a","workers":0,"gpu":"x"}}"#,
        ),
        send("POST", "/api/projects/tout-est-code/jobs", json, b"[]"),
        send("POST", "/api/projects/vide/jobs", json, br#"{"kind":"timeline"}"#),
        send("POST", "/api/projects", json, br#"{"name":"Bad Name","title":""}"#),
        send("POST", "/api/projects", json, br#"{"name":"nouveau","title":"Nouveau"}"#),
        send("POST", "/api/projects", json, br#"{"name":"nouveau"}"#),
        get("/api/projects/nouveau"),
        send(
            "PUT",
            "/api/projects/nouveau/capsule",
            json,
            br#"{"title":"","segments":[{"id":"A"},{"id":"A"}],"format":{"width":3}}"#,
        ),
        send("PUT", "/api/projects/nouveau/capsule", json, &capsule("Modifié")),
        send("POST", "/api/projects/tout-est-code/media?name=notes.txt", "application/octet-stream", b"x"),
        send("POST", "/api/projects/tout-est-code/media?name=vide.png", "application/octet-stream", b""),
        send(
            "POST",
            "/api/projects/tout-est-code/media?name=%C3%89t%C3%A9%20%C3%A0%20Paris!.PNG",
            "application/octet-stream",
            b"abc",
        ),
        send("POST", "/api/projects/tout-est-code/media?name=ete-a-paris.png", "application/octet-stream", b"abcd"),
        get("/api/projects/tout-est-code"),
        get("/files/tout-est-code/capsule.json"),
        get("/files/tout-est-code/media/photo.png"),
        with(get("/files/tout-est-code/media/photo.png"), "range", "bytes=4-9"),
        with(get("/files/tout-est-code/media/photo.png"), "range", "bytes=-5"),
        with(get("/files/tout-est-code/media/photo.png"), "range", "bytes=99-"),
        get("/files/tout-est-code/media/absent.png"),
        get("/files/tout-est-code/voice/intro.wav"),
        get("/files/tout-est-code/voice/absent.wav"),
        get("/files/nope/media/photo.png"),
        get("/files/tout-est-code/../studio-demo/capsule.json"),
        get("/preview/tout-est-code"),
        get("/preview/tout-est-code?embed"),
        with(get("/api/projects"), "host", "evil.example:80"),
        with(send("POST", "/api/projects", json, b"{}"), "origin", "https://evil.example"),
        with(send("POST", "/api/projects", json, br#"{"name":"x"}"#), "origin", "<base>"),
        send("POST", "/api/projects/nouveau/jobs", json, br#"{"kind":"timeline","options":{"estimate":true}}"#),
        get("/"),
        get("/index.html"),
        get("/a/client/route"),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn same_api_as_the_typescript_server() {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        eprintln!("api parity skipped: set STUDIO_ORACLE_HOME to a built TypeScript studio");
        return;
    };
    let ts: Vec<String> = vec!["node".into(), oracle.join("bin/studio.mjs").to_string_lossy().into_owned()];
    let rs: Vec<String> = vec![env!("CARGO_BIN_EXE_chronophone").to_owned()];
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).no_proxy().build().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let (root_ts, root_rs) = (tmp.path().join("ts"), tmp.path().join("rs"));
    workspace(&oracle, &root_ts);
    workspace(&oracle, &root_rs);
    let server_ts = start(&ts, &root_ts, &oracle);
    let server_rs = start(&rs, &root_rs, &oracle);
    let mut failures = Vec::new();
    let all = scenario();
    for r in &all {
        let a = ask(&client, &server_ts, &root_ts, r).await;
        let b = ask(&client, &server_rs, &root_rs, r).await;
        let same = a == b;
        if !same {
            failures.push(format!(
                "{} {}\n--- ts\n{}\n{:?}\n{}\n--- rs\n{}\n{:?}\n{}",
                r.method,
                r.path,
                a.status,
                a.extra,
                serde_json::to_string_pretty(&a.body).unwrap(),
                b.status,
                b.extra,
                serde_json::to_string_pretty(&b.body).unwrap()
            ));
        }
    }
    // the timeline job ran on both sides: same outcome, same file
    for _ in 0..100 {
        let done = |s: &Server| {
            let (client, base) = (client.clone(), s.base.clone());
            async move {
                let v: Value = client.get(format!("{base}/api/jobs")).send().await.unwrap().json().await.unwrap();
                v.as_array().unwrap().iter().all(|j| j["state"] != "queued" && j["state"] != "running")
            }
        };
        if done(&server_ts).await && done(&server_rs).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let jobs_ts = ask(&client, &server_ts, &root_ts, &get("/api/jobs")).await;
    let jobs_rs = ask(&client, &server_rs, &root_rs, &get("/api/jobs")).await;
    if jobs_ts != jobs_rs {
        failures.push(format!("GET /api/jobs after the job\n--- ts\n{:#}\n--- rs\n{:#}", jobs_ts.body, jobs_rs.body));
    }
    // the event stream starts with the jobs and the log so far
    let hello_ts = hello(&client, &server_ts, &root_ts).await;
    let hello_rs = hello(&client, &server_rs, &root_rs).await;
    if hello_ts != hello_rs {
        failures.push(format!("GET /api/events (hello)\n--- ts\n{hello_ts:#}\n--- rs\n{hello_rs:#}"));
    }
    let timeline = |root: &Path| std::fs::read(root.join("projects/nouveau/.studio/timeline.json")).ok();
    if timeline(&root_ts) != timeline(&root_rs) {
        failures.push("projects/nouveau/.studio/timeline.json differs".into());
    }
    assert!(
        failures.is_empty(),
        "{} of {} requests differ:\n\n{}",
        failures.len(),
        all.len() + 3,
        failures.join("\n\n")
    );
}
