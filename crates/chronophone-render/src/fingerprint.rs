//! What the scenes' pixels depend on in a project's `scenes/` sources, for the render cache (the
//! TypeScript studio's `bundle.ts` fingerprints).
//!
//! Every top-level module of `scenes/` (`intro.rs`, or `intro/mod.rs` and its submodules) is a
//! unit; `lib.rs` (world setup, scene list) is shared by every frame. A scene's fingerprint covers
//! its module and the modules it reaches through `crate::…` paths, so editing `shared.rs`
//! re-renders the scenes that use it, and only those.
//!
//! Sources are compared as token streams, not bytes: comments, whitespace and what `rustfmt`
//! changes (trailing commas, the order of `use` items, the braces of a one-expression match arm)
//! do not change a fingerprint, so reformatting a scene re-renders nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use chronophone_core::util::sha256;
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

/// Fingerprints of a project's scene sources.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneSources {
    /// `lib.rs`: shared by every frame.
    pub global: String,
    /// Each scene's closure, by scene id.
    pub scenes: HashMap<String, String>,
    /// Every module: for a segment drawn by no known scene (the library's default).
    pub fallback: String,
    /// A module names `timeline`: what it builds may depend on every segment's timing.
    pub reads_timeline: bool,
}

/// One top-level module: its files (relative paths, normalised sources) and the modules it uses.
#[derive(Debug, Default)]
struct Module {
    files: BTreeMap<String, String>,
    uses: BTreeSet<String>,
    scene_ids: BTreeSet<String>,
}

/// Reads and fingerprints `<project>/scenes`.
pub fn scene_sources(scenes: &Path) -> Result<SceneSources, String> {
    let mut files = Vec::new();
    collect(scenes, &mut files)?;
    files.sort();
    let mut entry = String::new();
    let mut reads_timeline = false;
    let mut modules: BTreeMap<String, Module> = BTreeMap::new();
    for file in &files {
        let rel = file.strip_prefix(scenes).unwrap_or(file);
        let rel_text = rel.to_string_lossy().replace('\\', "/");
        let source = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let tokens: TokenStream = source.parse().map_err(|e| format!("{rel_text}: {e}"))?;
        reads_timeline |= names(tokens.clone(), "timeline");
        let normal = normalise(tokens.clone());
        if rel_text == "lib.rs" {
            entry = sha256(["lib.rs", normal.as_str()]);
            continue;
        }
        let top = top_module(rel);
        let module = modules.entry(top).or_default();
        references(tokens.clone(), &mut module.uses);
        scene_ids(tokens, &mut module.scene_ids);
        module.files.insert(rel_text, normal);
    }
    let names: BTreeSet<String> = modules.keys().cloned().collect();
    let closure = |start: &str| -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start.to_owned()];
        while let Some(m) = stack.pop() {
            if let Some(module) = modules.get(&m) {
                stack.extend(module.uses.iter().filter(|u| names.contains(*u) && !seen.contains(*u)).cloned());
            }
            seen.insert(m);
        }
        seen.into_iter().collect()
    };
    let hash_of = |mods: &[String]| {
        let parts = mods
            .iter()
            .filter_map(|m| modules.get(m))
            .flat_map(|m| m.files.iter().flat_map(|(f, s)| [f.as_str(), s.as_str()]));
        sha256(parts)
    };
    let mut scenes_out = HashMap::new();
    for (name, module) in &modules {
        let hash = hash_of(&closure(name));
        // a scene is named by its `define_scene("…")`, else by its module
        if module.scene_ids.is_empty() {
            scenes_out.entry(name.clone()).or_insert_with(|| hash.clone());
        }
        for id in &module.scene_ids {
            scenes_out.insert(id.clone(), hash.clone());
        }
    }
    let all: Vec<String> = modules.keys().cloned().collect();
    Ok(SceneSources { global: entry, scenes: scenes_out, fallback: hash_of(&all), reads_timeline })
}

/// Whether `ident` appears in a token stream.
fn names(tokens: TokenStream, ident: &str) -> bool {
    tokens.into_iter().any(|t| match t {
        TokenTree::Group(g) => names(g.stream(), ident),
        TokenTree::Ident(i) => i == ident,
        _ => false,
    })
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out)?;
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    Ok(())
}

/// `intro.rs`, `intro/mod.rs`, `intro/parts.rs` → `intro`.
fn top_module(rel: &Path) -> String {
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
    first.strip_suffix(".rs").map_or(first.clone(), str::to_owned)
}

/// The top-level modules a file names: `crate::x`, `crate::{x, y::z}`, and `super::x` from a
/// top-level module (its parent is the crate).
fn references(tokens: TokenStream, out: &mut BTreeSet<String>) {
    let list: Vec<TokenTree> = tokens.into_iter().collect();
    for (i, t) in list.iter().enumerate() {
        match t {
            TokenTree::Group(g) => references(g.stream(), out),
            TokenTree::Ident(id) if id == "crate" || id == "super" => {
                let colons = matches!(list.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':')
                    && matches!(list.get(i + 2), Some(TokenTree::Punct(p)) if p.as_char() == ':');
                if !colons {
                    continue;
                }
                match list.get(i + 3) {
                    Some(TokenTree::Ident(m)) => {
                        out.insert(m.to_string());
                    }
                    Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                        // `crate::{a, b::c}`: the first name of each item
                        let mut at_start = true;
                        for t in g.stream() {
                            match &t {
                                TokenTree::Ident(m) if at_start => {
                                    out.insert(m.to_string());
                                    at_start = false;
                                }
                                TokenTree::Punct(p) if p.as_char() == ',' => at_start = true,
                                _ => at_start = false,
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// The ids of `define_scene("id", …)` calls.
fn scene_ids(tokens: TokenStream, out: &mut BTreeSet<String>) {
    let list: Vec<TokenTree> = tokens.into_iter().collect();
    for (i, t) in list.iter().enumerate() {
        match t {
            TokenTree::Ident(id) if id == "define_scene" => {
                if let Some(TokenTree::Group(g)) = list.get(i + 1)
                    && g.delimiter() == Delimiter::Parenthesis
                    && let Some(TokenTree::Literal(l)) = g.stream().into_iter().next()
                {
                    let text = l.to_string();
                    if let Some(id) = text.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        out.insert(id.to_owned());
                    }
                }
                if let Some(TokenTree::Group(g)) = list.get(i + 1) {
                    scene_ids(g.stream(), out);
                }
            }
            TokenTree::Group(g) => scene_ids(g.stream(), out),
            _ => {}
        }
    }
}

/// The canonical text of a token stream (see the module documentation).
pub fn normalise(tokens: TokenStream) -> String {
    let mut out = String::new();
    write_stream(tokens, Delimiter::None, false, &mut out);
    out
}

fn is_punct(t: Option<&TokenTree>, c: char) -> bool {
    matches!(t, Some(TokenTree::Punct(p)) if p.as_char() == c)
}

/// A `#[doc = …]` or `#![doc = …]` attribute (what `///` and `//!` comments become) at `i`:
/// its token count.
fn doc_attribute(list: &[TokenTree], i: usize) -> Option<usize> {
    if !is_punct(list.get(i), '#') {
        return None;
    }
    let bang = usize::from(is_punct(list.get(i + 1), '!'));
    match list.get(i + 1 + bang) {
        Some(TokenTree::Group(g))
            if g.delimiter() == Delimiter::Bracket
                && matches!(g.stream().into_iter().next(), Some(TokenTree::Ident(id)) if id == "doc") =>
        {
            Some(2 + bang)
        }
        _ => None,
    }
}

/// Top-level comma count of a token list.
fn commas(list: &[TokenTree]) -> usize {
    list.iter().filter(|t| is_punct(Some(t), ',')).count()
}

fn write_stream(tokens: TokenStream, delimiter: Delimiter, in_use: bool, out: &mut String) {
    let mut list: Vec<TokenTree> = tokens.into_iter().collect();
    // doc comments are comments
    let mut i = 0;
    while i < list.len() {
        if let Some(n) = doc_attribute(&list, i) {
            list.drain(i..i + n);
        } else {
            i += 1;
        }
    }
    // a trailing comma is layout, except the one that makes `(x,)` a tuple
    if is_punct(list.last(), ',') && (delimiter != Delimiter::Parenthesis || commas(&list) > 1) {
        list.pop();
    }
    if in_use && delimiter == Delimiter::Brace {
        // `use a::{c, b}` = `use a::{b, c}`
        let mut items: Vec<String> = list
            .split(|t| is_punct(Some(t), ','))
            .map(|item| {
                let mut s = String::new();
                write_list(item, true, &mut s);
                s
            })
            .filter(|s| !s.is_empty())
            .collect();
        items.sort();
        out.push_str(&items.join(" , "));
        return;
    }
    write_list(&list, in_use, out);
}

fn write_list(list: &[TokenTree], in_use: bool, out: &mut String) {
    // the `use` declarations of a block, sorted, before its other items
    let mut uses = Vec::new();
    let mut rest = Vec::with_capacity(list.len());
    let mut i = 0;
    while i < list.len() {
        let starts_use = !in_use
            && matches!(&list[i], TokenTree::Ident(id) if id == "use")
            && (i == 0
                || is_punct(list.get(i - 1), ';')
                || matches!(list.get(i - 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace));
        if starts_use && let Some(end) = list[i..].iter().position(|t| is_punct(Some(t), ';')) {
            let mut s = String::new();
            write_tokens(&list[i..=i + end], true, &mut s);
            uses.push(s);
            i += end + 1;
            continue;
        }
        rest.push(list[i].clone());
        i += 1;
    }
    uses.sort();
    for u in uses {
        out.push_str(&u);
        out.push(' ');
    }
    write_tokens(&rest, in_use, out);
}

fn write_tokens(list: &[TokenTree], in_use: bool, out: &mut String) {
    let mut i = 0;
    while i < list.len() {
        match &list[i] {
            TokenTree::Group(g) => {
                let (open, close) = match g.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                };
                out.push_str(open);
                out.push(' ');
                write_stream(g.stream(), g.delimiter(), in_use, out);
                out.push_str(close);
                out.push(' ');
            }
            TokenTree::Punct(p) => {
                out.push(p.as_char());
                let arrow = p.as_char() == '>' && i > 0 && is_punct(list.get(i - 1), '=');
                if p.spacing() == Spacing::Alone {
                    out.push(' ');
                }
                if arrow
                    && let Some(TokenTree::Group(body)) = list.get(i + 1)
                    && body.delimiter() == Delimiter::Brace
                {
                    // a match arm: `=> { expr }` is `=> expr,`; a block arm needs no comma
                    let inner: Vec<TokenTree> = body.stream().into_iter().collect();
                    let single = !inner.is_empty() && !inner.iter().any(|t| is_punct(Some(t), ';'));
                    let mut s = String::new();
                    if single {
                        write_stream(body.stream(), Delimiter::None, in_use, &mut s);
                        out.push_str(&s);
                    } else {
                        write_tokens(std::slice::from_ref(&list[i + 1]), in_use, out);
                    }
                    i += 2;
                    if is_punct(list.get(i), ',') {
                        i += 1;
                    }
                    // the comma that ends the arm, unless it is the last one
                    if i < list.len() {
                        out.push_str(", ");
                    }
                    continue;
                }
            }
            TokenTree::Ident(id) => {
                out.push_str(&id.to_string());
                out.push(' ');
            }
            TokenTree::Literal(l) => {
                out.push_str(&l.to_string());
                out.push(' ');
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(s: &str) -> String {
        normalise(s.parse().unwrap())
    }

    #[test]
    fn layout_and_comments_do_not_count() {
        let a = "/// doc\nfn f(x: u8) -> u8 { match x { 1 => { 2 } 3 => { let y = 4; y }, _ => 0, } }\n\
                 use std::{fmt, io::Write, collections::HashMap};\nuse std::path::Path;\n\
                 fn g() { let v = vec![1,2,3,]; h(1, 2,); } // end";
        let b = "fn f(x: u8) -> u8 {\n    match x {\n        1 => 2,\n        3 => {\n            let y = 4;\n            y\n        }\n        _ => 0\n    }\n}\n\
                 use std::path::Path;\nuse std::{\n\tcollections::HashMap, fmt,\n\tio::Write,\n};\n\
                 /* block */ fn g() {\n    let v = vec![1, 2, 3];\n    h(1, 2);\n}\n";
        assert_eq!(norm(a), norm(b));
    }

    #[test]
    fn code_changes_count() {
        assert_ne!(norm("fn f() { g(1) }"), norm("fn f() { g(2) }"));
        assert_ne!(norm("fn f() { (x,) }"), norm("fn f() { (x) }"));
        assert_ne!(norm("fn f() { a >> b }"), norm("fn f() { a > > b }"));
        assert_ne!(norm("fn f() { \"a b\" }"), norm("fn f() { \"a  b\" }"));
    }

    #[test]
    fn scenes_depend_on_the_modules_they_use() {
        let dir = tempfile::tempdir().unwrap();
        let s = dir.path();
        std::fs::write(s.join("lib.rs"), "mod a; mod b; mod shared; mod c;").unwrap();
        std::fs::write(s.join("a.rs"), "use crate::shared::f; pub fn scene() { define_scene(\"intro\", f) }").unwrap();
        std::fs::write(s.join("b.rs"), "pub fn scene() { define_scene(\"b\", |_| ()) }").unwrap();
        std::fs::create_dir(s.join("c")).unwrap();
        std::fs::write(s.join("c/mod.rs"), "mod part; use super::{shared::g, b};").unwrap();
        std::fs::write(s.join("c/part.rs"), "pub fn x() {}").unwrap();
        std::fs::write(s.join("shared.rs"), "pub fn f() {}").unwrap();
        let before = scene_sources(s).unwrap();
        assert_eq!(
            before.scenes.keys().collect::<BTreeSet<_>>(),
            ["b", "c", "intro", "shared"].iter().map(|x| (*x).to_owned()).collect::<BTreeSet<_>>().iter().collect()
        );
        std::fs::write(s.join("shared.rs"), "pub fn f() { 1; }").unwrap();
        let after = scene_sources(s).unwrap();
        assert_ne!(before.scenes["intro"], after.scenes["intro"]);
        assert_ne!(before.scenes["c"], after.scenes["c"]);
        assert_eq!(before.scenes["b"], after.scenes["b"]);
        assert_eq!(before.global, after.global);
        assert_ne!(before.fallback, after.fallback);
        std::fs::write(s.join("c/part.rs"), "pub fn x() { 2; }").unwrap();
        let part = scene_sources(s).unwrap();
        assert_ne!(after.scenes["c"], part.scenes["c"]);
        assert_eq!(after.scenes["intro"], part.scenes["intro"]);
        std::fs::write(s.join("lib.rs"), "mod a; mod b; mod shared; mod c; // the list").unwrap();
        assert_eq!(scene_sources(s).unwrap(), part);
        assert!(!part.reads_timeline);
        std::fs::write(s.join("b.rs"), "fn f(c: &C) -> f64 { g(c.timeline.duration) } // timeline").unwrap();
        assert!(scene_sources(s).unwrap().reads_timeline);
        std::fs::write(s.join("lib.rs"), "mod a; mod b; mod shared; mod c; fn setup() {}").unwrap();
        assert_ne!(scene_sources(s).unwrap().global, part.global);
    }
}
