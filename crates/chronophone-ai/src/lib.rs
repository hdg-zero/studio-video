//! The studio's assistant (`packages/cli/src/ai/` of the TypeScript studio): a conversation with a
//! model through OpenRouter, with the project as context, whose proposals (capsule edits, scene
//! files) are checked before the user validates them, then applied with an undo snapshot.
//!
//! ```text
//! chat ──▶ openrouter (stream) ──▶ chronophone_protocol::assistant::parse_answer
//!   │                                   │ blocks
//!   │                                   ▼
//!   │        check (normalize, capsule schema, media, cargo check of the scenes)
//!   │                                   │ errors ──▶ prompt::repair_prompt ──▶ openrouter
//!   ▼                                   ▼
//! ChatEvent (SSE)                   Plan ──▶ apply / undo
//! ```
//!
//! Keys are read from the environment only (`OPENROUTER_API_KEY`, `BRAVE_API_KEY`,
//! `TAVILY_API_KEY`); endpoints can be replaced for the tests (`OPENROUTER_BASE_URL`,
//! `BRAVE_SEARCH_URL`, `TAVILY_SEARCH_URL`).

pub mod apply;
pub mod chat;
pub mod check;
pub mod normalize;
pub mod openrouter;
pub mod patch;
pub mod prompt;
pub mod scenes;
pub mod search;
