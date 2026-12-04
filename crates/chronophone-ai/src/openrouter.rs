//! OpenRouter chat client (one HTTP API in front of most models), used by the assistant
//! (`ai/openrouter.ts`).
//!
//! The key is read from the environment, like the voice: it never reaches the browser nor a file.
//! Answers are streamed (server-sent events) so the assistant's answer appears as it is written.
//! `OPENROUTER_BASE_URL` replaces the endpoint (the tests point it at a local fake server).

use chronophone_protocol::assistant::{ModelInfo, Usage};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// Retried HTTP statuses.
const RETRIABLE: [u16; 6] = [408, 429, 500, 502, 503, 504];
const ATTEMPTS: u32 = 3;
/// No byte for this long (OpenRouter sends keep-alive comments every few seconds): give up.
const IDLE: Duration = Duration::from_secs(90);
/// Pages read per web search (OpenRouter bills each result).
const WEB_RESULTS: u32 = 5;

fn base() -> String {
    std::env::var("OPENROUTER_BASE_URL").unwrap_or_else(|_| "https://openrouter.ai/api/v1".to_owned())
}

/// Whether a key is set (`OPENROUTER_API_KEY`, `OR_KEY`, `key_or`).
pub fn available() -> bool {
    chronophone_core::voice::api_key_available()
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build().unwrap_or_default()
}

static MODELS: Mutex<Option<(Instant, Vec<ModelInfo>)>> = Mutex::new(None);

/// Text-output models offered by OpenRouter, newest first (cached for an hour).
pub async fn list_models() -> Result<Vec<ModelInfo>, String> {
    if let Some((at, list)) = MODELS.lock().ok().and_then(|m| m.clone())
        && at.elapsed() < Duration::from_secs(3600)
    {
        return Ok(list);
    }
    let res = client()
        .get(format!("{}/models", base()))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("OpenRouter : liste des modèles indisponible ({e})"))?;
    if !res.status().is_success() {
        return Err(format!("OpenRouter: liste des modèles indisponible (HTTP {})", res.status().as_u16()));
    }
    let body: Value = res.json().await.map_err(|e| format!("OpenRouter : {e}"))?;
    let per_million = |v: &Value| -> f64 {
        let x = match v {
            Value::String(s) => chronophone_core::js::to_number(s),
            Value::Number(n) => n.as_f64().unwrap_or(0.0),
            _ => 0.0,
        };
        if x.is_finite() { x * 1e6 } else { 0.0 }
    };
    let mut list: Vec<ModelInfo> = body["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|m| m["architecture"]["output_modalities"].as_array().is_none_or(|o| o.iter().any(|x| x == "text")))
        .map(|m| {
            let id = m["id"].as_str().unwrap_or_default().to_owned();
            ModelInfo {
                name: m["name"].as_str().map_or_else(|| id.clone(), str::to_owned),
                id,
                context: m["context_length"].as_u64().unwrap_or(0),
                prompt: per_million(&m["pricing"]["prompt"]),
                completion: per_million(&m["pricing"]["completion"]),
                created: m["created"].as_u64().unwrap_or(0),
            }
        })
        .collect();
    list.sort_by_key(|m| std::cmp::Reverse(m.created));
    if let Ok(mut cache) = MODELS.lock() {
        *cache = Some((Instant::now(), list.clone()));
    }
    Ok(list)
}

/// `$CHRONOPHONE_AI_MODEL`, else the newest Claude Sonnet offered, else OpenRouter's automatic router.
pub fn default_model(models: &[ModelInfo]) -> String {
    if let Some(m) = chronophone_core::env::var("AI_MODEL")
        && !m.is_empty()
    {
        return m;
    }
    models
        .iter()
        .find(|m| m.id.starts_with("anthropic/claude-sonnet"))
        .map_or_else(|| "openrouter/auto".to_owned(), |m| m.id.clone())
}

/// Providers that cache a prompt prefix only when asked; the others do it themselves.
pub fn explicit_cache(model: &str) -> bool {
    model.starts_with("anthropic/") || model.starts_with("google/")
}

/// A message sent to the model: `content` is a string, or text parts with cache marks.
pub type Message = Value;

/// A user or assistant message.
pub fn message(role: &str, content: &str) -> Message {
    json!({"role": role, "content": content})
}

/// What the stream yields.
#[derive(Debug, Clone, PartialEq)]
pub enum Chunk {
    /// Text of the answer.
    Delta(String),
    /// Tokens and cost.
    Usage(Usage),
    /// The model that actually answers.
    Model(String),
    /// `length` means the answer was cut by the token limit.
    Finish(String),
}

/// One streamed `data:` payload, read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Parsed {
    /// Text.
    pub text: Option<String>,
    /// Usage, on the last chunk.
    pub usage: Option<Usage>,
    /// Error sent mid-stream.
    pub error: Option<String>,
    /// Model.
    pub model: Option<String>,
    /// Finish reason.
    pub finish: Option<String>,
}

/// Reads one streamed `data:` payload.
pub fn parse_chunk(data: &str) -> Parsed {
    let Ok(json) = serde_json::from_str::<Value>(data) else { return Parsed::default() };
    if let Some(e) = json.get("error").filter(|e| !e.is_null()) {
        return Parsed {
            error: Some(e["message"].as_str().unwrap_or("erreur inconnue").to_owned()),
            ..Parsed::default()
        };
    }
    let choice = &json["choices"][0];
    let u = json.get("usage").filter(|u| u.is_object());
    Parsed {
        model: json["model"].as_str().filter(|m| !m.is_empty()).map(str::to_owned),
        text: choice["delta"]["content"].as_str().filter(|t| !t.is_empty()).map(str::to_owned),
        finish: choice["finish_reason"].as_str().filter(|f| !f.is_empty()).map(str::to_owned),
        usage: u.map(|u| Usage {
            prompt_tokens: u["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: u["completion_tokens"].as_u64().unwrap_or(0),
            cached_tokens: u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0),
            cost: u["cost"].as_f64(),
        }),
        error: None,
    }
}

/// A chat completion request.
pub struct ChatOptions<'a> {
    /// Model.
    pub model: &'a str,
    /// Messages.
    pub messages: &'a [Message],
    /// Searches the web first (OpenRouter's « web » plugin).
    pub web: bool,
}

/// Why a stream stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    /// The caller cancelled.
    Cancelled,
    /// A failure, in words for the user.
    Failed(String),
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("annulé"),
            Self::Failed(m) => f.write_str(m),
        }
    }
}

/// HTTP failures in words that say what to do.
fn http_error(status: u16, body: &str, model: &str) -> String {
    let detail = describe_error(body);
    match status {
        401 => "OpenRouter : clé refusée (401). Vérifier OPENROUTER_API_KEY.".to_owned(),
        402 => {
            "OpenRouter : crédit insuffisant (402). Recharger le compte ou choisir un modèle gratuit (suffixe :free)."
                .to_owned()
        }
        404 => {
            format!("OpenRouter : modèle « {model} » introuvable ou indisponible (404). En choisir un autre{detail}")
        }
        413 => {
            "OpenRouter : conversation trop longue pour ce modèle (413). Démarrer une nouvelle conversation.".to_owned()
        }
        429 => format!("OpenRouter : trop de requêtes (429){detail}"),
        400 if detail.to_lowercase().contains("context") || detail.to_lowercase().contains("token") => {
            format!("OpenRouter : conversation trop longue pour ce modèle{detail}. Démarrer une nouvelle conversation.")
        }
        _ => format!("OpenRouter : HTTP {status}{detail}"),
    }
}

fn describe_error(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body)
        && let Some(m) = v["error"]["message"].as_str().filter(|m| !m.is_empty())
    {
        return format!(": {m}");
    }
    if body.is_empty() { String::new() } else { format!(": {}", body.chars().take(200).collect::<String>()) }
}

async fn sleep(d: Duration, cancel: &CancellationToken) -> Result<(), StreamError> {
    tokio::select! {
        () = cancel.cancelled() => Err(StreamError::Cancelled),
        () = tokio::time::sleep(d) => Ok(()),
    }
}

/// Sends the request, retrying transient failures (network, rate limit, overload) with backoff.
async fn request(
    opts: &ChatOptions<'_>,
    cancel: &CancellationToken,
    on_retry: &mut (dyn FnMut(String) + Send),
) -> Result<reqwest::Response, StreamError> {
    let mut body = json!({
        "model": opts.model,
        "messages": opts.messages,
        "stream": true,
        "temperature": 0.4,
        "max_tokens": 8192,
        "usage": {"include": true},
    });
    // the model is told to cite its sources as Markdown links
    if opts.web {
        body["plugins"] = json!([{"id": "web", "max_results": WEB_RESULTS}]);
    }
    let key = chronophone_core::voice::api_key().map_err(|e| StreamError::Failed(e.to_string()))?;
    let http = client();
    for attempt in 1.. {
        let send = http
            .post(format!("{}/chat/completions", base()))
            .bearer_auth(&key)
            .header("content-type", "application/json")
            // shown in the OpenRouter dashboard
            .header("x-title", "Chronophone")
            .header("http-referer", "http://127.0.0.1/chronophone")
            .body(body.to_string())
            .send();
        let res = tokio::select! {
            () = cancel.cancelled() => return Err(StreamError::Cancelled),
            r = send => r,
        };
        let (failure, status, retry_after) = match res {
            Ok(r) if r.status().is_success() => return Ok(r),
            Ok(r) => {
                let status = r.status().as_u16();
                let retry_after = r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|s| *s > 0.0);
                let text = r.text().await.unwrap_or_default();
                (http_error(status, &text, opts.model), Some(status), retry_after)
            }
            Err(e) => (format!("OpenRouter injoignable ({e})"), None, None),
        };
        if status.is_some_and(|s| !RETRIABLE.contains(&s)) || attempt >= ATTEMPTS {
            return Err(StreamError::Failed(failure));
        }
        let wait = retry_after.unwrap_or_else(|| 1.5 * 2f64.powi(attempt as i32 - 1));
        on_retry(format!("{failure} : nouvel essai dans {} s", chronophone_core::js::math_round(wait)));
        sleep(Duration::from_secs_f64(wait.min(20.0)), cancel).await?;
    }
    unreachable!("the loop returns")
}

/// Streams the completion: model, text deltas, finish reason, then usage when reported.
pub async fn chat_stream(
    opts: &ChatOptions<'_>,
    cancel: &CancellationToken,
    on_chunk: &mut (dyn FnMut(Chunk) + Send),
    on_retry: &mut (dyn FnMut(String) + Send),
) -> Result<(), StreamError> {
    let mut res = tokio::time::timeout(IDLE, request(opts, cancel, on_retry))
        .await
        .map_err(|_| StreamError::Failed("OpenRouter ne répond plus (aucune donnée depuis 90 s)".to_owned()))??;
    let mut buffer: Vec<u8> = Vec::new();
    let mut model = String::new();
    let mut finished = false;
    loop {
        let next = tokio::select! {
            () = cancel.cancelled() => return Err(StreamError::Cancelled),
            r = tokio::time::timeout(IDLE, res.chunk()) => r,
        };
        let part = match next {
            Err(_) => {
                return Err(StreamError::Failed("OpenRouter ne répond plus (aucune donnée depuis 90 s)".to_owned()));
            }
            Ok(Err(_)) => return Err(StreamError::Failed("OpenRouter : connexion interrompue".to_owned())),
            Ok(Ok(None)) => break,
            Ok(Ok(Some(bytes))) => bytes,
        };
        buffer.extend_from_slice(&part);
        while let Some(nl) = buffer.iter().position(|b| *b == b'\n') {
            let line_bytes: Vec<u8> = buffer.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim();
            // comments (« : OPENROUTER PROCESSING ») keep the connection alive
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                return Ok(());
            }
            let chunk = parse_chunk(data);
            if let Some(e) = chunk.error {
                return Err(StreamError::Failed(format!("OpenRouter : {e}")));
            }
            if let Some(m) = chunk.model.filter(|m| *m != model) {
                model.clone_from(&m);
                on_chunk(Chunk::Model(m));
            }
            if let Some(t) = chunk.text {
                on_chunk(Chunk::Delta(t));
            }
            if let Some(f) = chunk.finish {
                finished = true;
                on_chunk(Chunk::Finish(f));
            }
            if let Some(u) = chunk.usage {
                on_chunk(Chunk::Usage(u));
            }
        }
    }
    // the stream ended without its last event: the connection was cut
    if finished { Ok(()) } else { Err(StreamError::Failed("OpenRouter : connexion interrompue".to_owned())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_read() {
        assert_eq!(parse_chunk(r#"{"choices":[{"delta":{"content":"Bonjour"}}]}"#).text.as_deref(), Some("Bonjour"));
        let u = parse_chunk(
            r#"{"choices":[{"delta":{}}],"usage":{"prompt_tokens":120,"completion_tokens":30,"cost":0.002}}"#,
        );
        assert_eq!(
            u.usage,
            Some(Usage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: 0, cost: Some(0.002) })
        );
        assert_eq!(u.text, None);
        assert_eq!(parse_chunk(r#"{"error":{"message":"quota dépassé"}}"#).error.as_deref(), Some("quota dépassé"));
        assert_eq!(parse_chunk("[DONE"), Parsed::default());
    }

    #[test]
    fn failures_say_what_to_do() {
        assert!(http_error(402, "", "m").contains("crédit insuffisant"));
        assert_eq!(http_error(500, r#"{"error":{"message":"surcharge"}}"#, "m"), "OpenRouter : HTTP 500: surcharge");
        assert!(http_error(400, r#"{"error":{"message":"maximum context length"}}"#, "m").contains("trop longue"));
    }
}
