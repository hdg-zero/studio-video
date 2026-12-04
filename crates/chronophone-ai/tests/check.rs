//! Proposals checked before validation, then applied and undone (`test/check.test.ts`), on a copy
//! of the project template. Scene checks run `cargo check` on the copied scenes.

use chronophone_ai::apply::{ApplyError, apply_plan, undo_plan};
use chronophone_ai::check::{ProposalState, Verified, absorb, verify};
use chronophone_core::project::{Project, load_project};
use chronophone_protocol::assistant::{Part, PlanToApply, SceneFile, StudioEdit, parse_answer};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn template() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/capsule")
}

/// A fresh copy of the template (each test changes it its own way).
fn project() -> (tempfile::TempDir, Project) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("demo");
    let copied = std::process::Command::new("cp").arg("-r").arg(template()).arg(&dir).status().unwrap();
    assert!(copied.success());
    let p = load_project(&dir.to_string_lossy()).unwrap();
    (tmp, p)
}

fn idee(p: &Project) -> String {
    std::fs::read_to_string(p.paths.scenes.join("idee.rs")).unwrap()
}

/// Runs an answer through the same steps as the chat endpoint.
fn check(p: &Project, answer: &str) -> Verified {
    let mut state = ProposalState::default();
    let blocks: Vec<Part> = parse_answer(answer).into_iter().filter(Part::is_block).collect();
    let mut errors = absorb(p, &mut state, &blocks);
    let mut v = verify(p, &mut state).unwrap();
    errors.append(&mut v.errors);
    v.errors = errors;
    v
}

fn fence(lang: &str, body: &str) -> String {
    format!("```{lang}\n{body}\n```")
}

fn edits(v: &Verified) -> Value {
    serde_json::to_value(&v.plan.edits).unwrap()
}

#[test]
fn accepts_valid_edits() {
    let (_t, p) = project();
    let v = check(
        &p,
        &fence("studio-edits", r#"{"edits":[{"op":"update","id":"idee","fields":{"text":"Autre texte."}}]}"#),
    );
    assert_eq!(v.errors, Vec::<String>::new());
    assert_eq!(v.plan.edits.len(), 1);
}

#[test]
fn keeps_the_valid_edits_and_names_the_ones_left_out() {
    let (_t, p) = project();
    let body = json!({"edits": [
        {"op": "update", "id": "idee", "fields": {"text": ""}},
        {"op": "update", "id": "absent", "fields": {"text": "x"}},
        {"op": "set", "path": "look.accent", "value": "orange"},
        {"op": "update", "id": "intro", "fields": {"text": "Gardé."}},
    ]});
    let v = check(&p, &fence("studio-edits", &body.to_string()));
    let all = v.errors.join("\n");
    assert!(all.contains("texte vide pour « idee »"), "{all}");
    assert!(all.contains("« absent » introuvable"), "{all}");
    assert!(all.contains("look.accent"), "{all}");
    assert_eq!(edits(&v), json!([{"op": "update", "id": "intro", "fields": {"text": "Gardé."}}]));
}

#[test]
fn fixes_what_has_an_obvious_meaning() {
    let (_t, p) = project();
    let answer = fence(
        "json",
        "{\"edits\": [\n  {\"op\": \"add\", \"segment\": {\"id\": \"Nouvelle Idée\", \"mood\": \"montée\", \"text\": \"Il dit \"oui\" puis\ns'en va.\"}},\n  {\"op\": \"edit\", \"id\": \"intro\", \"text\": \"Autre accroche.\", \"mood\": \"joyeux\"},\n  {\"op\": \"delete\", \"id\": \"fantome\"},\n]}",
    );
    let v = check(&p, &answer);
    assert_eq!(v.errors, Vec::<String>::new());
    assert_eq!(
        edits(&v),
        json!([
            {"op": "insert", "after": "outro", "segment": {"id": "nouvelle-idee", "text": "Il dit \"oui\" puis\ns'en va.", "mood": "build"}},
            {"op": "update", "id": "intro", "fields": {"text": "Autre accroche.", "mood": "calm"}},
        ])
    );
    let warnings = v.plan.warnings.join("\n");
    assert!(warnings.contains("joyeux") && warnings.contains("fantome"), "{warnings}");
}

#[test]
fn writes_a_whole_narration_keeping_the_good_segments() {
    let (_t, p) = project();
    let body = json!({"edits": [{"op": "replace", "segments": [
        {"id": "accroche", "mood": "intro", "text": "Une question."},
        {"id": "accroche", "text": "Même identifiant."},
        {"id": "vide", "text": ""},
        {"id": "credits", "mood": "finale", "text": "La fin."},
    ]}]});
    let v = check(&p, &fence("studio-edits", &body.to_string()));
    assert!(v.errors.join("\n").contains("segments[2] : texte manquant"), "{:?}", v.errors);
    let Some(StudioEdit::Replace { segments }) = v.plan.edits.first() else { panic!("{:?}", v.plan.edits) };
    let ids: Vec<&str> = segments.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["accroche", "accroche-2", "credits-2"]);
}

#[test]
fn accepts_loose_shots_and_keeps_the_text_when_a_shot_is_wrong() {
    let (_t, p) = project();
    std::fs::create_dir_all(p.paths.media.clone()).unwrap();
    std::fs::write(p.paths.media.join("tour.jpg"), "x").unwrap();
    let body = json!({"edits": [{"op": "replace", "segments": [
        {"id": "a", "text": "Un.", "visual": {"type": "chiffre", "value": "8 100", "suffix": " hab."}},
        {"id": "b", "text": "Deux.", "visual": {"type": "graphique", "data": {"Afrique": 2140, "Asie": "2290"}}},
        {"id": "c", "text": "Trois.", "visual": {"type": "image", "src": "media/tour.jpg"}},
        {"id": "d", "text": "Quatre.", "visual": {"type": "image", "src": "absente.jpg"}},
        {"id": "e", "text": "Cinq.", "visual": {"type": "list", "items": []}},
    ]}]});
    let v = check(&p, &fence("studio-edits", &body.to_string()));
    let Some(StudioEdit::Replace { segments }) = v.plan.edits.first() else { panic!("{:?}", v.plan.edits) };
    // every text is kept; only the two bad shots are left out
    let ids: Vec<&str> = segments.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["a", "b", "c", "d", "e"]);
    let types: Vec<Option<&str>> = segments.iter().map(|s| s.get("visual").and_then(|v| v["type"].as_str())).collect();
    assert_eq!(types, [Some("stat"), Some("chart"), Some("image"), None, None]);
    assert_eq!(segments[0]["visual"]["value"], json!(8100));
    assert_eq!(
        segments[1]["visual"]["data"],
        json!([{"label": "Afrique", "value": 2140}, {"label": "Asie", "value": 2290}])
    );
    assert_eq!(segments[2]["visual"]["src"], "tour.jpg");
    let all = v.errors.join("\n");
    assert!(
        all.lines().any(|l| l.contains("« d »") && l.contains("absente.jpg n'existe pas") && l.contains("tour.jpg")),
        "{all}"
    );
    assert!(all.lines().any(|l| l.contains("« e »") && l.contains("visual.items")), "{all}");
}

#[test]
fn sets_a_shot_named_in_french() {
    let (_t, p) = project();
    let v = check(
        &p,
        &fence(
            "studio-edits",
            r#"{"edits":[{"op":"update","id":"idee","fields":{"visual":{"type":"titre","text":"Babel"}}}]}"#,
        ),
    );
    assert_eq!(
        edits(&v),
        json!([{"op": "update", "id": "idee", "fields": {"visual": {"type": "title", "text": "Babel"}}}])
    );
    // checked in memory: the capsule on disk is untouched
    let capsule: Value = serde_json::from_str(&std::fs::read_to_string(&p.paths.capsule).unwrap()).unwrap();
    assert!(capsule["segments"].as_array().unwrap().iter().all(|s| s.get("visual").is_none()));
}

#[test]
fn checks_the_scene_id_and_compiles_the_scenes() {
    let (_t, p) = project();
    let code = idee(&p);
    let wrong = check(&p, &fence("scene:idee", &code.replace("define_scene(\"idee\"", "define_scene(\"autre\"")));
    assert!(
        wrong.errors.join("\n").contains("define_scene(\"autre\") au lieu de define_scene(\"idee\")"),
        "{:?}",
        wrong.errors
    );

    let syntax = check(&p, &fence("scene:idee", &code.replace("ctx.add(group, form);", "ctx.add(group, form;")));
    assert!(syntax.errors.iter().any(|e| e.starts_with("compilation : scenes/idee.rs:")), "{:?}", syntax.errors);
    assert!(syntax.plan.scenes.is_empty(), "{:?}", syntax.plan.scenes);

    let missing = check(&p, &fence("scene:idee", &code.replace("smooth(0.0, 1.0, f.u)", "wobble(0.0, 1.0, f.u)")));
    assert!(missing.errors.join("\n").contains("wobble"), "{:?}", missing.errors);

    let typed = check(&p, &fence("scene:idee", &code.replace("w.bloom.strength = 0.8;", "w.bloom.intensity = 0.8;")));
    assert!(
        typed.errors.iter().any(|e| e.starts_with("compilation : scenes/idee.rs:") && e.contains("intensity")),
        "{:?}",
        typed.errors
    );
}

#[test]
fn applies_a_patch_to_the_file_on_disk() {
    let (_t, p) = project();
    let patch = "<<<<<<< SEARCH\n            w.bloom.strength = 0.8;\n=======\n            w.bloom.strength = 1.2;\n>>>>>>> REPLACE";
    let v = check(&p, &fence("scene-patch:idee", patch));
    assert_eq!(v.errors, Vec::<String>::new());
    let s = &v.plan.scenes[0];
    assert_eq!((s.id.as_str(), s.created, s.added, s.removed), ("idee", false, 1, 1));
    assert!(s.code.contains("w.bloom.strength = 1.2;"));
}

#[test]
fn asks_for_a_full_file_when_patching_a_missing_scene() {
    let (_t, p) = project();
    let v = check(&p, &fence("scene-patch:nouveau", "<<<<<<< SEARCH\na\n=======\nb\n>>>>>>> REPLACE"));
    assert!(v.errors.join("\n").contains("n'existe pas"), "{:?}", v.errors);
}

#[test]
fn keeps_a_passing_scene_when_another_one_fails() {
    let (_t, p) = project();
    let code = idee(&p);
    let good = code.replace("w.bloom.strength = 0.8;", "w.bloom.strength = 1.0;");
    let bad = code.replace("\"idee\"", "\"intro\"").replace("ctx.add(group, form);", "ctx.add(group, form;");
    let v = check(&p, &format!("{}\n{}", fence("scene:idee", &good), fence("scene:intro", &bad)));
    let ids: Vec<&str> = v.plan.scenes.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["idee"]);
    assert_eq!(v.plan.dropped, ["scène « intro »"]);
    assert!(v.errors.join("\n").contains("scenes/intro.rs"), "{:?}", v.errors);
}

#[test]
fn applies_a_new_segment_and_its_scene_then_undoes_it_all() {
    let (_t, p) = project();
    let capsule_before = std::fs::read_to_string(&p.paths.capsule).unwrap();
    let lib = p.paths.scenes.join("lib.rs");
    let lib_before = std::fs::read_to_string(&lib).unwrap();
    let code = idee(&p).replace("\"idee\"", "\"neuf\"");
    let plan = PlanToApply {
        edits: vec![StudioEdit::Insert {
            after: Some("idee".into()),
            segment: json!({"id": "neuf", "text": "Un segment neuf."}).as_object().unwrap().clone(),
        }],
        scenes: vec![SceneFile { id: "neuf".into(), code }],
    };
    let applied = apply_plan(&p, &plan).unwrap();
    let mut files = applied.files.clone();
    files.sort();
    assert_eq!(files, ["capsule.json", "scenes/lib.rs", "scenes/neuf.rs"]);
    let lib_after = std::fs::read_to_string(&lib).unwrap();
    assert!(lib_after.contains("vec![intro::scene(), idee::scene(), neuf::scene(), outro::scene()]"), "{lib_after}");
    assert!(lib_after.contains("mod idee;\nmod intro;\nmod neuf;\nmod outro;"), "{lib_after}");

    undo_plan(&p, &applied.undo).unwrap();
    assert_eq!(std::fs::read_to_string(&p.paths.capsule).unwrap(), capsule_before);
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), lib_before);
    assert!(!p.paths.scenes.join("neuf.rs").exists());
    assert!(undo_plan(&p, &applied.undo).unwrap_err().contains("rien à annuler"));
}

#[test]
fn refuses_a_plan_that_no_longer_fits_the_capsule() {
    let (_t, p) = project();
    let plan = PlanToApply { edits: vec![StudioEdit::Remove { id: "absent".into() }], scenes: Vec::new() };
    match apply_plan(&p, &plan) {
        Err(ApplyError::Rejected(m)) => assert!(m.contains("a changé"), "{m}"),
        other => panic!("{other:?}"),
    }
}
