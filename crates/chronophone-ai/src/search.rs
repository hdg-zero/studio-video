//! Web search for the assistant, from the provider picked in the panel (`ai/search.ts`):
//!
//! - `openrouter`: OpenRouter's « web » plugin, inside the model call (no extra key);
//! - `brave`: Brave Search API (`BRAVE_API_KEY`);
//! - `tavily`: Tavily (`TAVILY_API_KEY`).
//!
//! For Brave and Tavily the studio searches itself, with the user's question, and hands the
//! results to the model in the message. Keys are read from the environment only.

use serde_json::{Value, json};
use std::time::Duration;

/// Results given to the model.
const RESULTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(15);

/// Display name of a provider.
pub fn label(provider: &str) -> &'static str {
    match provider {
        "brave" => "Brave Search",
        "tavily" => "Tavily",
        _ => "OpenRouter",
    }
}

fn env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
}

fn brave_key() -> Option<String> {
    env(&["BRAVE_API_KEY", "BRAVE_SEARCH_API_KEY"])
}

fn tavily_key() -> Option<String> {
    env(&["TAVILY_API_KEY"])
}

/// Providers whose key is set, in the panel's order.
pub fn providers() -> Vec<String> {
    chronophone_protocol::assistant::SEARCH_PROVIDERS
        .iter()
        .filter(|p| match **p {
            "openrouter" => crate::openrouter::available(),
            "brave" => brave_key().is_some(),
            _ => tavily_key().is_some(),
        })
        .map(|p| (*p).to_owned())
        .collect()
}

/// A search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// Title.
    pub title: String,
    /// Address.
    pub url: String,
    /// Excerpt.
    pub snippet: String,
}

/// What to search: the question itself, shortened to what the APIs accept (Brave: 400 characters).
fn search_query(question: &str) -> String {
    let flat = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.encode_utf16().count() <= 380 {
        return flat;
    }
    let cut: String = char::decode_utf16(flat.encode_utf16().take(380)).filter_map(Result::ok).collect();
    match cut.rfind(char::is_whitespace) {
        Some(i) => cut[..i].to_owned(),
        None => cut,
    }
}

/// Brave marks the matched words with `<strong>`; the model only needs the text.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'").replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn http_reason(status: u16) -> String {
    match status {
        401 | 403 => format!("clé refusée ({status})"),
        429 => "quota ou limite de requêtes atteint (429)".to_owned(),
        _ => format!("HTTP {status}"),
    }
}

/// Searches with Brave or Tavily (OpenRouter searches inside the model call instead).
pub async fn web_search(provider: &str, question: &str, language: &str) -> Result<Vec<SearchResult>, String> {
    let q = search_query(question);
    let client = reqwest::Client::builder().timeout(TIMEOUT).build().unwrap_or_default();
    if provider == "brave" {
        let key = brave_key().ok_or("Brave Search : pas de clé (BRAVE_API_KEY)")?;
        let base =
            env(&["BRAVE_SEARCH_URL"]).unwrap_or_else(|| "https://api.search.brave.com/res/v1/web/search".to_owned());
        let lang: String = language.chars().take(2).collect();
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("q", &q)
            .append_pair("count", &RESULTS.to_string())
            .append_pair("search_lang", &lang)
            .finish();
        let res = client
            .get(format!("{base}?{query}"))
            .header("accept", "application/json")
            .header("x-subscription-token", key)
            .send()
            .await
            .map_err(|e| format!("Brave Search : {e}"))?;
        if !res.status().is_success() {
            return Err(format!("Brave Search : {}", http_reason(res.status().as_u16())));
        }
        let body: Value = res.json().await.map_err(|e| format!("Brave Search : {e}"))?;
        return Ok(body["web"]["results"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .take(RESULTS)
            .map(|r| SearchResult {
                title: clean(r["title"].as_str().unwrap_or_default()),
                url: r["url"].as_str().unwrap_or_default().to_owned(),
                snippet: clean(r["description"].as_str().unwrap_or_default()),
            })
            .collect());
    }
    let key = tavily_key().ok_or("Tavily : pas de clé (TAVILY_API_KEY)")?;
    let url = env(&["TAVILY_SEARCH_URL"]).unwrap_or_else(|| "https://api.tavily.com/search".to_owned());
    let res = client
        .post(url)
        .bearer_auth(key)
        .header("content-type", "application/json")
        .body(json!({"query": q, "max_results": RESULTS, "search_depth": "basic"}).to_string())
        .send()
        .await
        .map_err(|e| format!("Tavily : {e}"))?;
    if !res.status().is_success() {
        return Err(format!("Tavily : {}", http_reason(res.status().as_u16())));
    }
    let body: Value = res.json().await.map_err(|e| format!("Tavily : {e}"))?;
    Ok(body["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .take(RESULTS)
        .map(|r| SearchResult {
            title: clean(r["title"].as_str().unwrap_or_default()),
            url: r["url"].as_str().unwrap_or_default().to_owned(),
            snippet: clean(r["content"].as_str().unwrap_or_default()).chars().take(600).collect(),
        })
        .collect())
}

/// The results as the model reads them, before the question.
pub fn search_context(provider: &str, results: &[SearchResult]) -> String {
    if results.is_empty() {
        return format!("Recherche web ({}) : aucun résultat.", label(provider));
    }
    format!(
        "Résultats d'une recherche web ({}) sur la question ci-dessous. Appuie-toi dessus quand ils sont pertinents et cite les sources utilisées en liens Markdown ; dis-le si rien ne répond à la question.\n\n{}",
        label(provider),
        results
            .iter()
            .enumerate()
            .map(|(i, r)| format!("[{}] {} — {}\n{}", i + 1, r.title, r.url, r.snippet))
            .collect::<Vec<_>>()
            .join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_cleaned_and_queries_shortened() {
        assert_eq!(clean("La <strong>tour</strong> de&amp;  Babel"), "La tour de& Babel");
        let long = "mot ".repeat(200);
        assert!(search_query(&long).len() <= 380);
        assert!(!search_query(&long).ends_with(' '));
    }
}
