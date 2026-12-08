//! What the assistant knows: its role, the narration rules, the scene SDK, the project as it is
//! now, and the answer format that lets the interface apply its proposals in one click
//! (`ai/prompt.ts`, rewritten for Rust scenes).

use crate::scenes::read_scene;
use chronophone_core::capsule::MOODS;
use chronophone_core::js::to_fixed;
use chronophone_core::json::format_number;
use chronophone_core::media::list_media;
use chronophone_core::project::Project;
use chronophone_core::steps::compute_timeline;
use chronophone_protocol::assistant::Focus;
use serde_json::Value;
use std::sync::OnceLock;

fn mood_hint(mood: &str) -> &'static str {
    match mood {
        "intro" => "ouverture, nappe qui s’installe",
        "calm" => "calme, exposé posé",
        "pulse" => "pulsation régulière, récit qui avance",
        "build" => "montée, construction progressive",
        "explosion" => "choc, révélation, impact",
        "suspense" => "tension, mystère",
        "bright" => "lumineux, espoir, découverte",
        "dark" => "sombre, gravité",
        "minimal" => "dépouillé, presque rien",
        _ => "conclusion ample",
    }
}

const PROTOCOL: &str = r##"## Format des réponses

Réponds en français, brièvement : une ou deux phrases, puis les blocs. Ne recopie jamais ce qui ne change pas et ne réexplique pas le code.

Le studio vérifie tes blocs (capsule.json validé, scènes compilées par cargo) ; s'il trouve une erreur, il te la renvoie pour correction. Ensuite l'utilisateur valide d'un clic : les fichiers sont modifiés et la vidéo est mise à jour.

Modifier capsule.json : UN bloc `studio-edits` (JSON) :

```studio-edits
{"edits": [
  {"op": "update", "id": "intro", "fields": {"text": "…"}},
  {"op": "insert", "after": "intro", "segment": {"id": "nouveau", "mood": "pulse", "label": "", "key": "", "text": "…"}},
  {"op": "remove", "id": "ancien"},
  {"op": "move", "id": "outro", "after": "idee"},
  {"op": "set", "path": "title", "value": "…"}
]}
```

- `update` : seulement les champs qui changent (text, key, label, mood, id). `after: null` = en tête.
- Pour écrire toute la narration (nouvelle capsule, sujet donné) : UNE seule opération `replace`, qui remplace tous les segments, plutôt que des remove/insert :
  `{"op": "replace", "segments": [{"id": "accroche", "mood": "intro", "label": "", "key": "…", "text": "…"}, …]}`
- JSON strict : guillemets droits doublés à l'intérieur des textes interdits (utilise « » ou ’), pas de virgule finale, pas de commentaire.
- `set` : title, kicker, closingLine, credits, music.root (MIDI 36-72), music.major (booléen), music.gain (0-2), music.duck (0-1), look.accent, look.background (#rrggbb), look.bloom.

Plan tout prêt, sans code (champ `visual` d'un segment, dans `update`, `insert` ou `replace`) : à préférer quand une image, un chiffre, une citation, une liste, un graphique ou des dates disent mieux le propos qu'une scène 3D, et pour aller vite. `"visual": null` revient à la scène 3D.

- `{"type": "image", "src": "tour.jpg", "motion": "zoom-in", "caption": "…", "credit": "…"}` : fichier du dossier media/ (seulement ceux listés dans le projet) ; motion : zoom-in, zoom-out, pan-left, pan-right, pan-up, pan-down, still ; `"fit": "contain"` pour l'image entière.
- `{"type": "video", "src": "clip.mp4", "start": 12, "loop": true}` : extrait muet d'un fichier de media/.
- `{"type": "title", "text": "…", "sub": "…"}` · `{"type": "quote", "text": "…", "author": "…"}` (le titre à l'écran `key` n'est pas affiché pour ces deux-là).
- `{"type": "stat", "value": 8100000000, "suffix": " habitants", "label": "…", "decimals": 0, "prefix": ""}` : le chiffre défile quand la voix commence.
- `{"type": "list", "items": ["…", "…"], "numbered": false}` : 7 points au plus, ils apparaissent au fil de la voix.
- `{"type": "chart", "kind": "bar", "title": "…", "unit": "%", "data": [{"label": "1900", "value": 12}, …]}` : bar ou line, 12 valeurs au plus.
- `{"type": "dates", "events": [{"date": "1563", "text": "…"}, …]}` : 6 dates au plus.
- Plans sans texte, pour une respiration ou un passage abstrait : `{"type": "gradient", "colors": ["#0b1d3a", "#3fa7ff"], "angle": 135, "motion": "drift"}` (2 à 4 couleurs, facultatives : fond et accent du thème par défaut ; motion : drift, pulse, still) · `{"type": "pattern", "pattern": "grid", "color": "#3fa7ff", "speed": 1}` (pattern : grid, dots, lines, waves, rings ; color et background facultatifs ; speed de 0 à 4). Ils couvrent toute l'image : la scène 3D du segment n'est pas dessinée dessous.

Textes des plans courts (ils se lisent pendant que la voix parle) ; les nombres y sont en chiffres. Un plan s'affiche par-dessus la scène 3D du segment si elle existe, sinon sur un fond animé discret.

Nouvelle scène, ou scène réécrite en grande partie : le fichier Rust complet (le studio la déclare lui-même dans scenes/lib.rs).

```scene:<id>
use chronophone_scene::prelude::*;

pub fn scene() -> SceneDef {
    define_scene("<id>", |ctx| {
        // construction…
        move |f: &Frame<'_>, w: &mut World| {
            // chaque image…
        }
    })
}
```

Petite modification d'une scène existante : seulement les lignes changées, en paires recherche/remplacement. SEARCH recopie exactement des lignes actuelles du fichier (assez pour être unique) :

```scene-patch:<id>
<<<<<<< SEARCH
            w.bloom.strength = 0.9;
=======
            w.bloom.strength = 1.4;
>>>>>>> REPLACE
```

N'invente pas de fonction du SDK : n'utilise que celles de la documentation ci-dessous et de three.js sous leur nom Rust."##;

/// Message sent back to the model when parts of its answer fail the checks.
pub fn repair_prompt(errors: &[String]) -> String {
    format!(
        "Le studio a gardé ce qui est valide dans ta proposition, mais pas ceci :\n{}\n\nRenvoie seulement de quoi corriger ces points : un bloc studio-edits avec uniquement les opérations en cause, corrigées (les autres sont déjà gardées) ; pour une scène, un scene-patch si quelques lignes suffisent. Une phrase au plus.",
        errors.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n")
    )
}

/// Message sent when an answer was cut by the token limit.
pub const CONTINUE_PROMPT: &str = "Ta réponse a été coupée. Continue exactement là où elle s’arrête (au milieu d’un bloc si besoin), sans rien répéter.";

fn narration_rules() -> String {
    format!(
        "## Écrire la narration

- Un segment = une idée, une à trois phrases courtes (15 à 45 mots), dites par une voix de synthèse : le texte est exactement ce qui sera prononcé.
- Nombres, dates et sigles en toutes lettres (« mille sept cent quatre-vingt-six »), pas de parenthèses ni d'abréviations, pas de listes.
- Le premier segment accroche (question, image forte) ; le dernier répond à l'accroche. Ton : clair, concret, sans emphase.
- `key` est le titre affiché à l'écran (court ; HTML permis, `<small>` pour une deuxième ligne), `label` un petit repère de chapitre (lieu, date), souvent vide pour l'ouverture et la fin.
- `id` : minuscules, chiffres, - et _ ; il nomme aussi le fichier de la scène (`scenes/<id>.rs`). « credits » est réservé, « lib » ne peut pas avoir de scène.
- Ambiances (`mood`), qui pilotent la musique : {}.
- Une capsule dure en général deux à quatre minutes : huit à quatorze segments.",
        MOODS.iter().map(|m| format!("{m} ({})", mood_hint(m))).collect::<Vec<_>>().join(", ")
    )
}

const ROLE: &str = "Tu es l'assistant de « Chronophone », qui fabrique des capsules vidéo narrées : une voix off lit la narration, chaque segment a sa scène 3D écrite en Rust (SDK chronophone_scene, l'API de three.js sous des noms Rust) rendue image par image sur le GPU, une musique générée suit les ambiances, des sous-titres sont tirés du texte. Tu écris la narration et programmes les scènes.";

fn scene_guide() -> &'static str {
    static GUIDE: OnceLock<String> = OnceLock::new();
    GUIDE.get_or_init(|| {
        std::fs::read_to_string(chronophone_core::home::INSTALL_DIR.join("docs").join("scenes.md")).unwrap_or_default()
    })
}

/// The part of the prompt that never changes: first, so providers can cache it.
pub fn stable_prompt() -> String {
    [
        ROLE.to_owned(),
        narration_rules(),
        PROTOCOL.to_owned(),
        format!("## Écrire des scènes (documentation du SDK)\n\n{}", scene_guide()),
    ]
    .join("\n\n")
}

const MAX_SCENES: usize = 3;

const VERTICAL_RULES: &str = "Vidéo VERTICALE courte (9:16, Shorts, Reels, TikTok) : viser 60 s au plus ; accroche dès la première phrase ; phrases courtes ; un segment = une idée. Sous-titres mot par mot au milieu de l'écran. Textes des plans très courts (listes de 4 points au plus, graphiques de 6 valeurs au plus, 4 dates au plus). Scènes : le cadre est étroit, garder le sujet au centre et utiliser la hauteur (`ctx.portrait` vaut true).";

/// Defaults of a shot, left out of the prompt.
fn is_default(key: &str, v: &Value) -> bool {
    let d = match key {
        "fit" => Value::from("cover"),
        "dim" => Value::from(0.35),
        "loop" => Value::Bool(true),
        "start" | "decimals" => Value::from(0),
        "numbered" => Value::Bool(false),
        "motion" => Value::from("zoom-in"),
        "focus" => serde_json::json!([0.5, 0.5]),
        "kind" => Value::from("bar"),
        _ => return false,
    };
    chronophone_core::json::stringify(v) == chronophone_core::json::stringify(&d)
}

fn or_dash(s: &str) -> &str {
    if s.is_empty() { "—" } else { s }
}

/// The project as it is now, compact: settings the assistant may change, then one entry per
/// segment. Scene code only for the segments the request is about.
pub fn project_prompt(project: &Project, focus: &Focus, mentions: &[String]) -> Result<String, String> {
    let c = &project.capsule;
    let computed = compute_timeline(project).map_err(|e| e.to_string())?;
    let mut lines = vec![
        format!("## Le projet « {} » (état actuel, fait foi)", project.name),
        String::new(),
        format!(
            "title : {} · kicker : {} · closingLine : {} · language : {}",
            c.title,
            or_dash(&c.kicker),
            or_dash(&c.closing_line),
            c.language
        ),
        format!("credits : {}", or_dash(&c.credits)),
        format!(
            "music : root {}, {}, gain {}, duck {}{} · look : accent {}, background {}, bloom {}",
            c.music.root,
            if c.music.major { "majeur" } else { "mineur" },
            format_number(c.music.gain),
            format_number(c.music.duck),
            if c.music.enabled { "" } else { ", désactivée" },
            c.look.accent,
            c.look.background,
            format_number(c.look.bloom)
        ),
        format!(
            "Durée : {} s{}",
            to_fixed(computed.timeline.duration, 1),
            if computed.estimated.is_empty() {
                String::new()
            } else {
                format!(" (voix estimées pour {})", computed.estimated.join(", "))
            }
        ),
    ];
    if c.format.is_portrait() {
        lines.push(VERTICAL_RULES.to_owned());
    }
    lines.push(String::new());
    lines.push("Segments — n°. id · mood · durée · scène :".to_owned());
    for (i, s) in c.segments.iter().enumerate() {
        let at = computed.timeline.segments.iter().find(|x| x.spec.id == s.id);
        let code = read_scene(project, &s.id).ok().flatten();
        lines.push(format!(
            "{}. {} · {} · {} · {}",
            i + 1,
            s.id,
            s.mood,
            at.map_or_else(|| "?".to_owned(), |a| format!("{} s", to_fixed(a.t1 - a.t0, 1))),
            code.map_or_else(
                || "pas de scène".to_owned(),
                |c| format!("scenes/{}.rs ({} lignes)", s.id, c.split('\n').count())
            )
        ));
        lines.push(format!("   text : {}", s.text));
        if let Some(v) = &s.visual
            && let Ok(Value::Object(o)) = serde_json::to_value(v)
        {
            let kept: serde_json::Map<String, Value> =
                o.into_iter().filter(|(k, x)| k == "type" || (x.as_str() != Some("") && !is_default(k, x))).collect();
            lines.push(format!("   visual : {}", chronophone_core::json::stringify(&Value::Object(kept))));
        }
        if !s.key.is_empty() || !s.label.is_empty() {
            lines.push(format!("   key : {} · label : {}", or_dash(&s.key), or_dash(&s.label)));
        }
    }
    let media = list_media(&project.paths.media);
    lines.push(String::new());
    lines.push(if media.is_empty() {
        "Dossier media/ vide : pas de plan image ou vidéo possible (l’utilisateur peut en importer depuis l’écran Écrire).".to_owned()
    } else {
        format!(
            "Fichiers de media/ : {}",
            media
                .iter()
                .map(|m| format!("{} ({})", m.name, if m.kind == "image" { "image" } else { "vidéo" }))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    if let Some(step) = &focus.step {
        lines.push(String::new());
        lines.push(format!("L'utilisateur est sur l'écran « {step} »."));
    }
    let mut wanted: Vec<&str> = Vec::new();
    for id in focus.segment.iter().map(String::as_str).chain(mentions.iter().map(String::as_str)) {
        if !id.is_empty() && !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    for id in wanted.into_iter().take(MAX_SCENES) {
        lines.push(String::new());
        lines.push(match read_scene(project, id).ok().flatten() {
            Some(code) => format!("Code actuel de scenes/{id}.rs :\n\n```rust\n{}\n```", code.trim()),
            None => format!("Le segment « {id} » n'a pas encore de fichier de scène."),
        });
    }
    Ok(lines.join("\n"))
}

/// Segment ids named in a message (whole words), to include their scene code.
pub fn mentioned_segments(project: &Project, text: &str) -> Vec<String> {
    let norm = |s: &str| s.to_lowercase().replace('-', "_");
    let hay = norm(text);
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    project
        .capsule
        .segments
        .iter()
        .map(|s| s.id.clone())
        .filter(|id| {
            if id.chars().count() < 3 {
                return false;
            }
            let needle = norm(id);
            hay.match_indices(&needle)
                .any(|(i, m)| !word(hay[..i].chars().next_back()) && !word(hay[i + m.len()..].chars().next()))
        })
        .collect()
}
