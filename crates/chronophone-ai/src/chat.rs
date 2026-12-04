//! One request = one answer, streamed as events, then checked (`ai/chat.ts`):
//!
//! ```text
//! stream the answer ─▶ blocks? ─no─▶ done
//!                        │yes
//!                        ▼
//!               check (capsule schema, media, cargo check) ─ok─▶ `plan` (validation card)
//!                        │errors
//!                        ▼
//!      errors sent back to the model, which answers with corrected blocks (2 rounds at most)
//! ```
//!
//! An answer cut by the token limit is continued. Token use: the stable part of the prompt comes
//! first and is marked for caching, the project is described compactly, and earlier answers are
//! sent back without their code (the current files are in the prompt).

use crate::check::{ProposalState, absorb, verify};
use crate::openrouter::{self, ChatOptions, Chunk, Message, StreamError};
use crate::prompt::{CONTINUE_PROMPT, mentioned_segments, project_prompt, repair_prompt, stable_prompt};
use crate::search;
use chronophone_core::log;
use chronophone_core::project::Project;
use chronophone_protocol::assistant::{
    ChatEvent, ChatMessage, ChatRequest, Outcome, Usage, compact_answer, parse_answer,
};
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

/// Correction rounds after a failed check.
pub const MAX_REPAIRS: u32 = 2;
/// Continuations of an answer cut by the token limit or the connection.
pub const MAX_CONTINUATIONS: u32 = 2;
/// Earlier messages sent back to the model.
pub const HISTORY: usize = 12;

/// Where the events go. A closed receiver (the browser left) cancels the answer: no more tokens
/// are paid for.
struct Out<'a> {
    tx: UnboundedSender<ChatEvent>,
    cancel: &'a CancellationToken,
}

impl Out<'_> {
    fn send(&self, e: ChatEvent) {
        if self.tx.send(e).is_err() {
            self.cancel.cancel();
        }
    }

    fn notice(&self, message: impl Into<String>) {
        self.send(ChatEvent::Notice { message: message.into() });
    }
}

/// Answers `body` about `project`, sending [`ChatEvent`]s to `tx` until `done` or `error`.
/// Cancelled (stop button, page left) it stops quietly.
pub async fn stream_chat(
    project: Project,
    body: ChatRequest,
    cancel: CancellationToken,
    tx: UnboundedSender<ChatEvent>,
) {
    let out = Out { tx, cancel: &cancel };
    match answer(&project, &body, &out).await {
        Ok(()) | Err(StreamError::Cancelled) => {}
        Err(StreamError::Failed(_)) if cancel.is_cancelled() => {}
        Err(StreamError::Failed(message)) => out.send(ChatEvent::Error { message }),
    }
}

async fn answer(project: &Project, body: &ChatRequest, out: &Out<'_>) -> Result<(), StreamError> {
    // only the chosen model answers: no automatic switch to another one
    let model = match &body.model {
        Some(m) => m.clone(),
        None => openrouter::default_model(&openrouter::list_models().await.unwrap_or_default()),
    };
    out.send(ChatEvent::Start { model: model.clone() });

    // resuming an interrupted answer: it is the last message, sent back as is
    let resumed = match body.messages.last() {
        Some(m) if body.resume && m.role == "assistant" => m.content.clone(),
        _ => String::new(),
    };
    let asked = if resumed.is_empty() { &body.messages[..] } else { &body.messages[..body.messages.len() - 1] };
    let last = asked.last().map(|m| m.content.clone()).unwrap_or_default();
    let mentions = mentioned_segments(project, &last);
    let described = project_prompt(project, &body.focus, &mentions).map_err(StreamError::Failed)?;
    let mut messages = vec![system_message(&model, &stable_prompt(), &described)];
    messages.extend(history(asked));

    // one search per question: continuations and corrections reuse what was found
    let provider = if resumed.is_empty() { body.web.provider().map(str::to_owned) } else { None };
    if let Some(p) = provider.as_deref().filter(|p| *p != "openrouter") {
        out.notice(format!("recherche web ({})…", search::label(p)));
        let found = tokio::select! {
            () = out.cancel.cancelled() => return Err(StreamError::Cancelled),
            r = search::web_search(p, &last, &project.capsule.language) => r,
        };
        match found {
            Ok(results) => {
                if let Some(q) = messages.last_mut().filter(|m| m["role"] == "user")
                    && let Some(text) = q["content"].as_str()
                {
                    let content = format!("{}\n\nQuestion : {text}", search::search_context(p, &results));
                    *q = openrouter::message("user", &content);
                }
            }
            // the answer comes without the web rather than not at all
            Err(e) => out.notice(format!("{e} : réponse sans recherche web")),
        }
    }

    let mut caller = Asker { model: &model, web: provider.as_deref() == Some("openrouter"), usage: None, out };
    let mut proposal = ProposalState::default();
    let mut round = 0;
    loop {
        let start = if round == 0 { resumed.clone() } else { String::new() };
        let text = caller.ask(&messages, start).await?;
        let blocks: Vec<_> =
            parse_answer(&text).into_iter().filter(chronophone_protocol::assistant::Part::is_block).collect();
        let errors = absorb(project, &mut proposal, &blocks);
        if !proposal.has_proposal() && errors.is_empty() {
            break;
        }
        let (state, checked) = check(project, proposal).await;
        proposal = state;
        let checked = checked.map_err(StreamError::Failed)?;
        let all: Vec<String> = errors.into_iter().chain(checked.errors).collect();
        if all.is_empty() {
            out.send(ChatEvent::Plan { plan: checked.plan });
            break;
        }
        if round >= MAX_REPAIRS {
            // keep what passes: the user validates it, the rest is listed as left out
            if checked.plan.is_empty() {
                out.send(ChatEvent::Invalid { errors: all });
            } else {
                out.send(ChatEvent::Plan {
                    plan: chronophone_protocol::assistant::Plan { dropped: all, ..checked.plan },
                });
            }
            break;
        }
        round += 1;
        log::debug(&format!("assistant : correction {round}/{MAX_REPAIRS} ({} erreur(s))", all.len()));
        out.send(ChatEvent::Repair { round, errors: all.clone() });
        messages.push(openrouter::message("assistant", &text));
        messages.push(openrouter::message("user", &repair_prompt(&all)));
    }
    out.send(ChatEvent::Done { usage: caller.usage });
    if let Some(u) = caller.usage {
        log::debug(&format!(
            "assistant {model} : {} (dont {} en cache) + {} jetons",
            u.prompt_tokens, u.cached_tokens, u.completion_tokens
        ));
    }
    Ok(())
}

/// The checks run `cargo check`: off the async threads.
async fn check(project: &Project, mut state: ProposalState) -> (ProposalState, Result<crate::check::Verified, String>) {
    let project = project.clone();
    let fallback = state.clone();
    tokio::task::spawn_blocking(move || {
        let r = verify(&project, &mut state);
        (state, r)
    })
    .await
    .unwrap_or_else(|e| (fallback, Err(format!("vérification interrompue : {e}"))))
}

/// Model calls of one answer, with the usage summed over them.
struct Asker<'a, 'o> {
    model: &'a str,
    /// OpenRouter's web plugin, for the first call only.
    web: bool,
    usage: Option<Usage>,
    out: &'a Out<'o>,
}

impl Asker<'_, '_> {
    /// One model call, continued when the answer is cut (token limit, connection lost after some
    /// text: what was received is kept and the model asked for the rest); returns the round's text.
    async fn ask(&mut self, messages: &[Message], start: String) -> Result<String, StreamError> {
        let mut text = start;
        let mut part = u32::from(!text.is_empty());
        loop {
            let search = std::mem::take(&mut self.web);
            if search {
                self.out.notice("recherche web (OpenRouter)…");
            }
            let continued;
            let sent: &[Message] = if part == 0 {
                messages
            } else {
                continued = [
                    messages,
                    &[openrouter::message("assistant", &text), openrouter::message("user", CONTINUE_PROMPT)],
                ]
                .concat();
                &continued
            };
            let opts = ChatOptions { model: self.model, messages: sent, web: search };
            let mut finish = String::new();
            let mut received = String::new();
            let (out, model, usage) = (self.out, self.model, &mut self.usage);
            let streamed = openrouter::chat_stream(
                &opts,
                out.cancel,
                &mut |chunk| match chunk {
                    Chunk::Delta(t) => {
                        received.push_str(&t);
                        out.send(ChatEvent::Delta { text: t });
                    }
                    Chunk::Usage(u) => *usage = Some(Usage::add(*usage, u)),
                    Chunk::Finish(f) => finish = f,
                    Chunk::Model(m) => {
                        if !m.starts_with(model) {
                            out.send(ChatEvent::Model { model: m });
                        }
                    }
                },
                &mut |message| out.notice(message),
            )
            .await;
            text.push_str(&received);
            if let Err(e) = streamed {
                if out.cancel.is_cancelled() || text.trim().is_empty() || part >= MAX_CONTINUATIONS {
                    return Err(e);
                }
                "length".clone_into(&mut finish);
                out.notice(format!("{e} : reprise de la réponse"));
            }
            if finish != "length" || part >= MAX_CONTINUATIONS {
                return Ok(text);
            }
            out.notice("réponse coupée : suite demandée");
            part += 1;
        }
    }
}

/// Stable instructions, then the project: two cache breakpoints where the provider needs them.
pub fn system_message(model: &str, stable: &str, project: &str) -> Message {
    if !openrouter::explicit_cache(model) {
        return openrouter::message("system", &format!("{stable}\n\n{project}"));
    }
    json!({
        "role": "system",
        "content": [
            {"type": "text", "text": stable, "cache_control": {"type": "ephemeral"}},
            {"type": "text", "text": project, "cache_control": {"type": "ephemeral"}},
        ],
    })
}

/// The last messages, earlier answers without their code.
pub fn history(messages: &[ChatMessage]) -> Vec<Message> {
    let mut recent = &messages[messages.len().saturating_sub(HISTORY)..];
    // a conversation sent to the model starts with the user
    while recent.first().is_some_and(|m| m.role == "assistant") {
        recent = &recent[1..];
    }
    recent
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if m.role == "assistant" && i + 1 < recent.len() {
                openrouter::message("assistant", &compact_answer(&m.content, m.outcome.unwrap_or(Outcome::Pending)))
            } else {
                openrouter::message(&m.role, &m.content)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage { role: role.to_owned(), content: content.to_owned(), outcome: None }
    }

    #[test]
    fn history_starts_with_the_user_and_drops_old_code() {
        let code = "Voici :\n```studio-edits\n[{\"op\":\"remove\",\"id\":\"a\"}]\n```";
        let mut all = vec![msg("assistant", "bonjour")];
        all.extend((0..6).flat_map(|i| [msg("user", &format!("q{i}")), msg("assistant", code)]));
        let h = history(&all);
        assert_eq!(h.len(), 12);
        assert_eq!(h[0]["role"], "user");
        assert!(!h[1]["content"].as_str().unwrap_or_default().contains("```"));
        // the last answer is sent as is (it may be resumed)
        assert_eq!(h[11]["content"], code);
        let h = history(&[msg("assistant", "x"), msg("user", "y")]);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn cache_marks_only_where_needed() {
        let plain = system_message("openai/gpt-5", "A", "B");
        assert_eq!(plain["content"], "A\n\nB");
        let marked = system_message("anthropic/claude-sonnet-4", "A", "B");
        assert_eq!(marked["content"][1]["cache_control"]["type"], "ephemeral");
    }
}
