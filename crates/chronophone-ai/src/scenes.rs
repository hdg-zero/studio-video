//! Scene files of a project: read them, and register a new scene in `scenes/lib.rs` (one `mod`
//! declaration plus one entry of `CapsuleDef::new(vec![...])`, in the order of the capsule's
//! segments) — `core/scenes.ts` of the TypeScript studio, for Rust scenes.

use chronophone_core::capsule::is_segment_id;
use chronophone_core::project::Project;
use indexmap::IndexMap;
use std::path::PathBuf;

/// Words a module cannot be named.
const RESERVED: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "abstract",
    "become",
    "box",
    "do",
    "final",
    "macro",
    "override",
    "priv",
    "typeof",
    "unsized",
    "virtual",
    "yield",
    "try",
    "gen",
    "lib",
    "capsule",
    "std",
    "core",
    "chronophone_scene",
];

/// The file of the scene `id` (`scenes/<id>.rs`); an error for an id that cannot name one.
pub fn scene_file(project: &Project, id: &str) -> Result<PathBuf, String> {
    if !is_segment_id(id) {
        return Err(format!("invalid segment id \"{id}\""));
    }
    if id == "lib" {
        return Err("« lib » est réservé (scenes/lib.rs déclare les scènes)".to_owned());
    }
    Ok(project.paths.scenes.join(format!("{id}.rs")))
}

/// The scene file of `id`, if it exists.
pub fn read_scene(project: &Project, id: &str) -> Result<Option<String>, String> {
    let file = scene_file(project, id)?;
    match std::fs::read_to_string(&file) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

/// `mon-segment` → `mon_segment`, avoiding keywords and names already declared.
pub fn identifier_for(id: &str, taken: &[&str]) -> String {
    let mut name = id.replace('-', "_");
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name = format!("s{name}");
    }
    if RESERVED.contains(&name.as_str()) || taken.contains(&name.as_str()) {
        name.push_str("_scene");
    }
    name
}

/// A `mod` declaration of `lib.rs`.
struct Decl {
    /// Byte offset of its first line (the `#[path]` attribute when there is one).
    start: usize,
    /// Byte offset after its line (newline included).
    end: usize,
    ident: String,
    /// File stem it points to.
    stem: String,
}

fn declarations(source: &str) -> Vec<Decl> {
    let mut out = Vec::new();
    let mut offset = 0;
    let mut attr: Option<(usize, String)> = None;
    for line in source.split_inclusive('\n') {
        let t = line.trim();
        let start = offset;
        offset += line.len();
        if let Some(p) = t.strip_prefix("#[path").map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
            let path = p.trim().trim_end_matches(']').trim().trim_matches('"');
            attr = Some((start, path.trim_end_matches(".rs").to_owned()));
            continue;
        }
        if let Some(rest) = t.strip_prefix("mod ").or_else(|| t.strip_prefix("pub mod "))
            && let Some(ident) = rest.strip_suffix(';').map(str::trim)
            && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            let (start, stem) = match attr.take() {
                Some((s, stem)) => (s, stem),
                None => (start, ident.to_owned()),
            };
            out.push(Decl { start, end: offset, ident: ident.to_owned(), stem });
            continue;
        }
        attr = None;
    }
    out
}

/// The text between `CapsuleDef::new(vec![` and its closing bracket: (start, end) byte offsets.
fn scene_list(source: &str) -> Option<(usize, usize)> {
    let open = source.find("CapsuleDef::new(vec![")? + "CapsuleDef::new(vec![".len();
    let mut depth = 0i32;
    for (i, c) in source[open..].char_indices() {
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' if depth == 0 => return Some((open, open + i)),
            ']' | ')' | '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Adds `id` to the source of `scenes/lib.rs`. The source comes back unchanged (and `false`) when
/// the scene is already declared or when the file does not have the expected shape.
pub fn register_scene(source: &str, id: &str, order: &[String]) -> (String, bool) {
    let decls = declarations(source);
    if decls.iter().any(|d| d.stem == id) {
        return (source.to_owned(), false);
    }
    let (Some((open, close)), Some(_)) = (scene_list(source), decls.last()) else {
        return (source.to_owned(), false);
    };
    let taken: Vec<&str> = decls.iter().map(|d| d.ident.as_str()).collect();
    let ident = identifier_for(id, &taken);
    let inner = &source[open..close];
    let mut items: Vec<String> = inner.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
    let id_of = |item: &str| {
        let module = item.split("::").next().unwrap_or_default();
        decls.iter().find(|d| d.ident == module).map(|d| d.stem.as_str())
    };
    // after the closest preceding segment that has a scene; a scene that is not a segment goes
    // before the last one, which stays last (the credits play over the last scene)
    let at = order.iter().position(|s| s == id);
    let anchor = at.and_then(|at| {
        order[..at].iter().rev().find_map(|seg| items.iter().position(|it| id_of(it) == Some(seg.as_str())))
    });
    let index = match (at, anchor) {
        (None, _) => items.len().saturating_sub(1),
        (Some(_), None) => 0,
        (Some(_), Some(a)) => a + 1,
    };
    items.insert(index, format!("{ident}::scene()"));
    let list = if inner.contains('\n') {
        let blank = |s: &str| s.chars().take_while(|c| *c == ' ' || *c == '\t').collect::<String>();
        let item_pad = blank(inner.trim_start_matches(['\n', '\r']));
        let closing = blank(inner.rsplit('\n').next().unwrap_or_default());
        let mut list = String::from("\n");
        for i in &items {
            list.push_str(&item_pad);
            list.push_str(i);
            list.push_str(",\n");
        }
        list.push_str(&closing);
        list
    } else {
        items.join(", ")
    };
    // the declaration in name order within the last group of declarations (rustfmt's order)
    let group_end = decls.last().map_or(0, |d| d.end);
    let mut group: Vec<&Decl> = Vec::new();
    for d in decls.iter().rev() {
        if group.last().is_some_and(|g| d.end != g.start) {
            break;
        }
        group.push(d);
    }
    group.reverse();
    let at_byte = group.iter().find(|d| d.ident.as_str() > ident.as_str()).map_or(group_end, |d| d.start);
    let decl = if ident == id { format!("mod {ident};\n") } else { format!("#[path = \"{id}.rs\"]\nmod {ident};\n") };
    let mut out = String::with_capacity(source.len() + 64);
    out.push_str(&source[..at_byte]);
    out.push_str(&decl);
    out.push_str(&source[at_byte..open]);
    out.push_str(&list);
    out.push_str(&source[close..]);
    (out, true)
}

/// Files to write for new or changed scenes: each `scenes/<id>.rs`, plus `scenes/lib.rs` when a
/// new scene must be declared there (`order`: segment ids in capsule order).
pub fn scene_writes(
    project: &Project,
    scenes: &IndexMap<String, String>,
    order: &[String],
) -> Result<IndexMap<PathBuf, String>, String> {
    let mut out = IndexMap::new();
    let entry = project.paths.scenes.join("lib.rs");
    let mut index = std::fs::read_to_string(&entry).ok();
    let mut registered = false;
    for (id, code) in scenes {
        let text = if code.ends_with('\n') { code.clone() } else { format!("{code}\n") };
        out.insert(scene_file(project, id)?, text);
        if let Some(src) = &index {
            let (next, added) = register_scene(src, id, order);
            index = Some(next);
            registered |= added;
        }
    }
    if registered && let Some(src) = index {
        out.insert(entry, src);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIB: &str = "use chronophone_scene::prelude::*;\n\nmod idee;\nmod intro;\nmod outro;\n\nfn capsule() -> CapsuleDef {\n    CapsuleDef::new(vec![intro::scene(), idee::scene(), outro::scene()])\n        .fonts(&[\"600 64px \\\"Space Grotesk\\\"\"])\n}\n";

    fn order(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn identifiers() {
        assert_eq!(identifier_for("mon-segment_2", &[]), "mon_segment_2");
        assert_eq!(identifier_for("1786", &[]), "s1786");
        assert_eq!(identifier_for("match", &[]), "match_scene");
        assert_eq!(identifier_for("intro", &["intro"]), "intro_scene");
    }

    #[test]
    fn a_scene_is_declared_and_placed_in_segment_order() {
        let (src, added) = register_scene(LIB, "milieu", &order(&["intro", "idee", "milieu", "outro"]));
        assert!(added);
        assert!(src.contains("mod idee;\nmod intro;\nmod milieu;\nmod outro;\n"), "{src}");
        assert!(src.contains("vec![intro::scene(), idee::scene(), milieu::scene(), outro::scene()]"), "{src}");
        let (first, _) = register_scene(LIB, "avant", &order(&["avant", "intro", "idee", "outro"]));
        assert!(first.contains("vec![avant::scene(), intro::scene()"), "{first}");
        assert!(first.contains("mod avant;\nmod idee;"), "{first}");
        let (extra, _) = register_scene(LIB, "extra", &order(&["intro", "idee", "outro"]));
        assert!(extra.contains("idee::scene(), extra::scene(), outro::scene()"), "{extra}");
        let (dashed, _) = register_scene(LIB, "la-fin", &order(&["intro", "idee", "outro", "la-fin"]));
        assert!(dashed.contains("#[path = \"la-fin.rs\"]\nmod la_fin;\nmod outro;"), "{dashed}");
        assert!(dashed.contains("outro::scene(), la_fin::scene()"), "{dashed}");
    }

    #[test]
    fn multi_line_lists_keep_their_layout() {
        let lib = "mod a;\nmod c;\n\nfn capsule() -> CapsuleDef {\n    CapsuleDef::new(vec![\n        a::scene(),\n        c::scene(),\n    ])\n}\n";
        let (src, _) = register_scene(lib, "b", &order(&["a", "b", "c"]));
        assert_eq!(
            src,
            "mod a;\nmod b;\nmod c;\n\nfn capsule() -> CapsuleDef {\n    CapsuleDef::new(vec![\n        a::scene(),\n        b::scene(),\n        c::scene(),\n    ])\n}\n"
        );
    }

    #[test]
    fn unknown_shapes_and_known_scenes_are_left_alone() {
        assert_eq!(register_scene(LIB, "intro", &order(&["intro"])), (LIB.to_owned(), false));
        let custom = "fn capsule() -> CapsuleDef { make() }\n";
        assert_eq!(register_scene(custom, "x", &order(&["x"])), (custom.to_owned(), false));
    }
}
