//! The assistant end to end (`test/chat.test.ts`): `studio ui` against a fake OpenRouter and a
//! fake Brave Search on 127.0.0.1, never the real, paid APIs. The fake answers each chat request
//! with the next scripted stream; the test reads the events the browser would get.

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// One scripted answer.
#[derive(Clone, Default)]
struct Script {
    text: String,
    finish: Option<&'static str>,
    status: Option<u16>,
    /// Close the connection after the text, without finishing the stream.
    drop: bool,
}

fn say(text: impl Into<String>) -> Script {
    Script { text: text.into(), ..Script::default() }
}

#[derive(Debug, Clone)]
struct Seen {
    path: String,
    token: String,
    body: Value,
}

#[derive(Default)]
struct Fake {
    scripts: VecDeque<Script>,
    seen: Vec<Seen>,
}

fn respond(mut stream: TcpStream, fake: &Arc<Mutex<Fake>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
    let (mut len, mut token) = (0, String::new());
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).unwrap();
        if h.trim().is_empty() {
            break;
        }
        let (k, v) = h.split_once(':').unwrap();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => len = v.trim().parse().unwrap(),
            "x-subscription-token" => v.trim().clone_into(&mut token),
            _ => {}
        }
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let head =
        |status: u16, kind: &str| format!("HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n");
    if path.starts_with("/brave") {
        fake.lock().unwrap().seen.push(Seen { path, token, body });
        let found = json!({"web": {"results": [
            {"title": "La <strong>tour</strong> de Babel", "url": "https://example.org/babel", "description": "Genèse 11"}
        ]}});
        let _ = stream.write_all(format!("{}{found}", head(200, "application/json")).as_bytes());
        return;
    }
    if path.ends_with("/models") {
        let list = json!({"data": [{"id": "anthropic/claude-sonnet-9", "created": 2}]});
        let _ = stream.write_all(format!("{}{list}", head(200, "application/json")).as_bytes());
        return;
    }
    let script = {
        let mut f = fake.lock().unwrap();
        f.seen.push(Seen { path, token, body });
        f.scripts.pop_front().unwrap_or_else(|| say("plus rien"))
    };
    if let Some(status) = script.status {
        let _ = stream.write_all(
            format!("{}{}", head(status, "application/json"), r#"{"error":{"message":"surcharge"}}"#).as_bytes(),
        );
        return;
    }
    let _ = stream.write_all(head(200, "text/event-stream").as_bytes());
    let chars: Vec<char> = script.text.chars().collect();
    for piece in chars.chunks(40) {
        let text: String = piece.iter().collect();
        let chunk = json!({"model": "anthropic/claude-sonnet-9", "choices": [{"delta": {"content": text}}]});
        let _ = stream.write_all(format!("data: {chunk}\n\n").as_bytes());
        let _ = stream.flush();
    }
    if script.drop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        return;
    }
    let usage = json!({"prompt_tokens": 1000, "completion_tokens": 50, "prompt_tokens_details": {"cached_tokens": 800}, "cost": 0.001});
    let last = json!({"choices": [{"delta": {}, "finish_reason": script.finish.unwrap_or("stop")}], "usage": usage});
    let _ = stream.write_all(format!("data: {last}\n\ndata: [DONE]\n\n").as_bytes());
}

fn serve() -> (String, Arc<Mutex<Fake>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let fake = Arc::new(Mutex::new(Fake::default()));
    let shared = Arc::clone(&fake);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let fake = Arc::clone(&shared);
            std::thread::spawn(move || respond(stream.unwrap(), &fake));
        }
    });
    (addr, fake)
}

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

fn start(root: &Path, env: &[(&str, &str)]) -> Server {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut c = Command::new(env!("CARGO_BIN_EXE_chronophone"));
    c.args(["ui", "--port", &port.to_string()])
        .current_dir(root)
        .env("CHRONOPHONE_PROJECTS", root.join("projects"))
        .env("NO_COLOR", "1")
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for k in [
        "OPENROUTER_API_KEY",
        "OR_KEY",
        "key_or",
        "BRAVE_API_KEY",
        "BRAVE_SEARCH_API_KEY",
        "TAVILY_API_KEY",
        "CHRONOPHONE_AI_MODEL",
        "STUDIO_AI_MODEL",
    ] {
        c.env_remove(k);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().expect("server");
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

fn project(root: &Path) {
    let dest = root.join("projects/demo");
    std::fs::create_dir_all(root.join("projects")).unwrap();
    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/capsule");
    assert!(Command::new("cp").arg("-r").arg(template).arg(&dest).status().unwrap().success());
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

async fn post(server: &Server, path: &str, body: &Value) -> (u16, String) {
    let res = client()
        .post(format!("{}{path}", server.base))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

/// Sends a conversation and returns the events of the answer.
async fn chat(server: &Server, messages: Value, resume: bool, web: Value) -> Vec<Value> {
    let body = json!({"project": "demo", "messages": messages, "focus": {}, "resume": resume, "web": web});
    let (status, text) = post(server, "/api/ai/chat", &body).await;
    assert_eq!(status, 200, "{text}");
    text.split("\n\n").filter_map(|f| f.strip_prefix("data: ")).map(|d| serde_json::from_str(d).unwrap()).collect()
}

async fn ask(server: &Server, content: &str) -> Vec<Value> {
    chat(server, json!([{"role": "user", "content": content}]), false, json!(false)).await
}

fn kinds(events: &[Value]) -> Vec<&str> {
    events.iter().map(|e| e["type"].as_str().unwrap()).filter(|t| *t != "delta").collect()
}

fn find<'a>(events: &'a [Value], kind: &str) -> Option<&'a Value> {
    events.iter().find(|e| e["type"] == kind)
}

fn has_notice(events: &[Value], pred: impl Fn(&str) -> bool) -> bool {
    events.iter().any(|e| e["type"] == "notice" && pred(e["message"].as_str().unwrap()))
}

/// Chat requests seen since `from`, without the searches.
fn chats(fake: &Arc<Mutex<Fake>>, from: usize) -> Vec<Value> {
    fake.lock().unwrap().seen[from..]
        .iter()
        .filter(|s| s.path.ends_with("/chat/completions"))
        .map(|s| s.body.clone())
        .collect()
}

fn script(fake: &Arc<Mutex<Fake>>, scripts: Vec<Script>) -> usize {
    let mut f = fake.lock().unwrap();
    f.scripts = scripts.into();
    f.seen.len()
}

fn last_message(req: &Value) -> String {
    req["messages"].as_array().unwrap().last().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_assistant_answers_checks_corrects_and_applies() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path());
    let (url, fake) = serve();

    // without a key: the chat says how to set one, the status says it is off
    {
        let off = start(tmp.path(), &[]);
        let (status, text) = post(&off, "/api/ai/chat", &json!({"project": "demo", "messages": []})).await;
        assert_eq!(status, 503);
        assert!(text.contains("OPENROUTER_API_KEY"), "{text}");
        let st: Value = client().get(format!("{}/api/ai/status", off.base)).send().await.unwrap().json().await.unwrap();
        assert_eq!(st, json!({"available": false, "defaultModel": null, "search": []}));
    }

    let brave = format!("{url}/brave");
    let server = start(
        tmp.path(),
        &[
            ("OPENROUTER_BASE_URL", url.as_str()),
            ("OPENROUTER_API_KEY", "test-only"),
            ("BRAVE_API_KEY", "test-brave"),
            ("BRAVE_SEARCH_URL", brave.as_str()),
        ],
    );
    let st: Value = client().get(format!("{}/api/ai/status", server.base)).send().await.unwrap().json().await.unwrap();
    assert_eq!(
        st,
        json!({"available": true, "defaultModel": "anthropic/claude-sonnet-9", "search": ["openrouter", "brave"]})
    );

    let scenes = tmp.path().join("projects/demo/scenes");
    let idee = std::fs::read_to_string(scenes.join("idee.rs")).unwrap();
    let wrong = format!("Voici.\n```scene:idee\n{}```\n", idee.replace("\"idee\"", "\"autre\""));
    let fix = "Corrigé.\n```scene-patch:idee\n<<<<<<< SEARCH\n    define_scene(\"autre\", |ctx| {\n=======\n    define_scene(\"idee\", |ctx| {\n>>>>>>> REPLACE\n```";

    // errors go back to the model, which corrects them; the usage of both calls is summed
    let from = script(&fake, vec![say(wrong.clone()), say(fix)]);
    let events = ask(&server, "Change la scène idee").await;
    assert_eq!(kinds(&events), ["start", "repair", "plan", "done"], "{events:?}");
    assert!(find(&events, "repair").unwrap()["errors"].to_string().contains(r#"define_scene(\"autre\")"#));
    let reqs = chats(&fake, from);
    assert!(last_message(&reqs[1]).contains(r#"define_scene(\"autre\")"#), "{}", last_message(&reqs[1]));
    let plan = &find(&events, "plan").unwrap()["plan"];
    assert!(plan["scenes"][0]["code"].as_str().unwrap().contains("define_scene(\"idee\""));
    assert_eq!(
        events.last().unwrap()["usage"],
        json!({"promptTokens": 2000, "completionTokens": 100, "cachedTokens": 1600, "cost": 0.002})
    );
    assert!(reqs.iter().all(|r| r["model"] == "anthropic/claude-sonnet-9" && r.get("models").is_none()));

    // OpenRouter's web search on the first call only
    let from = script(&fake, vec![say(wrong), say(fix)]);
    let events = chat(&server, json!([{"role": "user", "content": "Change la scène idee"}]), false, json!(true)).await;
    let reqs = chats(&fake, from);
    assert_eq!(reqs[0]["plugins"], json!([{"id": "web", "max_results": 5}]));
    assert!(reqs[1].get("plugins").is_none());
    assert!(has_notice(&events, |m| m.contains("recherche web")));

    // Brave: the studio searches, the model gets the results; Tavily without a key: no web
    let from = script(&fake, vec![say("Selon [1], Genèse 11.")]);
    chat(&server, json!([{"role": "user", "content": "Où raconte-t-on la tour de Babel ?"}]), false, json!("brave"))
        .await;
    let seen = fake.lock().unwrap().seen[from..].to_vec();
    let search = seen.iter().find(|s| s.path.starts_with("/brave")).expect("brave");
    assert_eq!(search.token, "test-brave");
    let q = form_query(&search.path, "q");
    assert_eq!(q.as_deref(), Some("Où raconte-t-on la tour de Babel ?"));
    let question = last_message(&chats(&fake, from)[0]);
    assert!(question.contains("https://example.org/babel") && question.contains("La tour de Babel"), "{question}");
    assert!(chats(&fake, from)[0].get("plugins").is_none());
    script(&fake, vec![say("Sans le web.")]);
    let events = chat(&server, json!([{"role": "user", "content": "Et Tavily ?"}]), false, json!("tavily")).await;
    assert!(has_notice(&events, |m| m.contains("TAVILY_API_KEY") && m.ends_with("sans recherche web")), "{events:?}");
    assert_eq!(events.last().unwrap()["type"], "done");

    // the stable prompt first with a cache mark, then the project with the mentioned scene
    let from = script(&fake, vec![say("Rien à changer.")]);
    let events = ask(&server, "Que penses-tu de idee ?").await;
    assert_eq!(kinds(&events), ["start", "done"]);
    let system = &chats(&fake, from)[0]["messages"][0]["content"];
    assert_eq!(system[0]["cache_control"], json!({"type": "ephemeral"}));
    assert!(system[0]["text"].as_str().unwrap().contains("Format des réponses"));
    assert!(system[1]["text"].as_str().unwrap().contains("Code actuel de scenes/idee.rs"));

    // an answer cut by the token limit is continued
    let block = r#"```studio-edits
{"edits":[{"op":"update","id":"idee","fields":{"text":"Nouveau texte."}}]}
```"#;
    let from = script(
        &fake,
        vec![Script { text: block[..30].into(), finish: Some("length"), ..Script::default() }, say(&block[30..])],
    );
    let events = ask(&server, "Réécris idee").await;
    assert!(has_notice(&events, |_| true));
    assert!(find(&events, "plan").is_some(), "{events:?}");
    assert!(last_message(&chats(&fake, from)[1]).contains("coupée"));

    // a transient failure is retried, a fatal one explained
    script(&fake, vec![Script { status: Some(503), ..Script::default() }, say("Bonjour.")]);
    let events = ask(&server, "Bonjour").await;
    assert!(has_notice(&events, |m| m.contains("nouvel essai")), "{events:?}");
    assert_eq!(events.last().unwrap()["type"], "done");
    script(&fake, vec![Script { status: Some(402), ..Script::default() }]);
    let events = ask(&server, "Bonjour").await;
    let last = events.last().unwrap();
    assert_eq!(last["type"], "error");
    assert!(last["message"].as_str().unwrap().contains("crédit insuffisant"));

    // corrections run out: the valid part is kept, the rest listed as left out
    let bad = r#"```studio-edits
{"edits":[{"op":"update","id":"absent","fields":{"text":"x"}},{"op":"update","id":"intro","fields":{"text":"Gardé."}}]}
```"#;
    let from = script(&fake, vec![say(bad), say(format!("Encore.\n{bad}")), say(format!("Toujours.\n{bad}"))]);
    let events = ask(&server, "Réécris").await;
    assert_eq!(events.iter().filter(|e| e["type"] == "repair").count(), 2);
    assert!(last_message(&chats(&fake, from)[1]).contains("gardé ce qui est valide"));
    let plan = &find(&events, "plan").unwrap()["plan"];
    assert_eq!(plan["edits"], json!([{"op": "update", "id": "intro", "fields": {"text": "Gardé."}}]));
    assert!(plan["dropped"].to_string().contains("absent"));

    // a lost connection: what was received is kept and the rest asked for
    let block = r#"```studio-edits
{"edits":[{"op":"update","id":"idee","fields":{"text":"Repris."}}]}
```"#;
    script(&fake, vec![Script { text: block[..40].into(), drop: true, ..Script::default() }, say(&block[40..])]);
    let events = ask(&server, "Réécris idee").await;
    assert!(has_notice(&events, |m| m.contains("reprise de la réponse")), "{events:?}");
    assert!(find(&events, "plan").is_some(), "{events:?}");

    // an interrupted answer sent back by the browser is resumed
    let block = r#"```studio-edits
{"edits":[{"op":"update","id":"idee","fields":{"text":"Fini."}}]}
```"#;
    let from = script(&fake, vec![say(&block[30..])]);
    let messages = json!([{"role": "user", "content": "Réécris idee"}, {"role": "assistant", "content": &block[..30]}]);
    let events = chat(&server, messages, true, json!(false)).await;
    let req = &chats(&fake, from)[0];
    let sent = req["messages"].as_array().unwrap();
    assert_eq!(sent[sent.len() - 2]["content"], &block[..30]);
    assert!(sent[sent.len() - 1]["content"].as_str().unwrap().contains("coupée"));
    let plan = find(&events, "plan").unwrap()["plan"].clone();
    assert_eq!(plan["edits"].as_array().unwrap().len(), 1);

    // the plan applied, then undone
    let capsule = tmp.path().join("projects/demo/capsule.json");
    let before = std::fs::read_to_string(&capsule).unwrap();
    let apply = json!({"project": "demo", "plan": {"edits": plan["edits"], "scenes": []}});
    let (status, text) = post(&server, "/api/ai/apply", &apply).await;
    assert_eq!(status, 200, "{text}");
    let applied: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(applied["files"], json!(["capsule.json"]));
    assert_eq!(applied["job"], Value::Null);
    assert!(std::fs::read_to_string(&capsule).unwrap().contains("Fini."));
    let undo = json!({"project": "demo", "undo": applied["undo"]});
    let (status, text) = post(&server, "/api/ai/undo", &undo).await;
    assert_eq!((status, text.as_str()), (200, r#"{"files":["capsule.json"]}"#));
    assert_eq!(std::fs::read_to_string(&capsule).unwrap(), before);
    let (status, text) = post(&server, "/api/ai/undo", &undo).await;
    assert_eq!(status, 409, "{text}");
    assert!(text.contains("rien à annuler"));
    // a plan that no longer fits: 409; a malformed key: 422, as every invalid body
    let stale = json!({"project": "demo", "plan": {"edits": [{"op": "remove", "id": "absent"}], "scenes": []}});
    assert_eq!(post(&server, "/api/ai/apply", &stale).await.0, 409);
    assert_eq!(post(&server, "/api/ai/undo", &json!({"project": "demo", "undo": "x"})).await.0, 422);
}

fn form_query(path: &str, key: &str) -> Option<String> {
    let query = path.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8(out).unwrap()
}
