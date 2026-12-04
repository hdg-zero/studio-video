//! The window driven like a user would (egui_kittest): clicks, typing, then what it shows.
//! `CHRONOPHONE_APP_SHOTS=<dir>` also writes a PNG of each checked screen there.

use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::time::{Duration, Instant};

struct Fixture {
    _runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn fixture() -> (Fixture, Services) {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("projects");
    std::fs::create_dir(&root).unwrap();
    chronophone_core::scaffold::create_project("demo", Some("La tour de Babel"), Some(&root), false).unwrap();
    let services = {
        let _entered = runtime.enter();
        Services::start(root.clone(), runtime.handle().clone())
    };
    (Fixture { _runtime: runtime, _dir: dir, root }, services)
}

fn harness<'a>(services: Services, project: Option<String>) -> Harness<'a, App> {
    Harness::builder().with_size(egui::vec2(1360.0, 860.0)).wgpu().build_eframe(move |cc| {
        theme::install(&cc.egui_ctx);
        services.waker.set(&cc.egui_ctx);
        App::new(services, project)
    })
}

/// Steps the window until `done` holds (the background work comes in on other threads).
fn settle(h: &mut Harness<'_, App>, done: impl Fn(&App) -> bool) {
    settle_within(h, Duration::from_secs(60), done);
}

fn settle_within(h: &mut Harness<'_, App>, limit: Duration, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < limit, "the window never settled");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.step();
    h.step();
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    let Some(dir) = std::env::var_os("CHRONOPHONE_APP_SHOTS") else { return };
    let image = h.render().expect("the window renders");
    image.save(PathBuf::from(dir).join(format!("{name}.png"))).unwrap();
}

#[test]
fn home_lists_the_projects_and_creates_one() {
    let (fx, services) = fixture();
    let mut h = harness(services, None);
    settle(&mut h, |a| a.projects.is_some() && a.doctor.is_some());
    h.get_by_label("Capsules");
    assert!(h.query_all_by_label("La tour de Babel").count() >= 2, "sidebar and card");
    h.get_by_label("Machine");
    shot(&mut h, "home");

    h.get_by_label("Nouveau projet").click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::TextInput).type_text("Été : l'œuvre");
    h.run_steps(2);
    h.get_by_label("dossier : projects/ete-l-uvre");
    shot(&mut h, "new-project");
    h.get_by_label("Créer").click();
    h.run_steps(2);
    assert!(fx.root.join("ete-l-uvre/capsule.json").is_file());
    assert_eq!(h.state().route, Route::Project("ete-l-uvre".into(), project::Tab::Ecrire));
}

#[test]
fn a_project_opens_on_its_steps() {
    let (_fx, services) = fixture();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    for step in ["Écrire", "Voix", "Musique", "Vérifier", "Exporter"] {
        assert!(h.query_all_by_label(step).next().is_some(), "{step} in the stepper");
    }
    h.get_by_label("Enregistré");
    shot(&mut h, "project");
    h.get_by_label("Voix").click();
    h.run_steps(2);
    assert_eq!(h.state().route, Route::Project("demo".into(), project::Tab::Voix));
}

#[test]
fn the_narration_saves_itself() {
    let (fx, services) = fixture();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    h.get_by_label("Écrire la narration");
    shot(&mut h, "write");
    let before = std::fs::read_to_string(fx.root.join("demo/capsule.json")).unwrap();
    let first = h.get_all_by_role(egui::accesskit::Role::MultilineTextInput).next().expect("a segment text");
    first.focus();
    first.type_text(" Encore.");
    h.run_steps(2);
    h.get_by_label("Modifié…");
    settle(&mut h, |_| std::fs::read_to_string(fx.root.join("demo/capsule.json")).unwrap() != before);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fx.root.join("demo/capsule.json")).unwrap()).unwrap();
    assert!(saved["segments"][0]["text"].as_str().unwrap().ends_with(" Encore."));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| !v.dirty()));
    h.get_by_label("Enregistré");
}

#[test]
fn every_screen_draws() {
    let (_fx, services) = fixture();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    for (tab, name) in [
        (project::Tab::Voix, "voice"),
        (project::Tab::Musique, "music"),
        (project::Tab::Verifier, "review"),
        (project::Tab::Exporter, "export"),
        (project::Tab::Reglages, "settings"),
    ] {
        h.state_mut().open(Route::Project("demo".into(), tab));
        h.run_steps(3);
        shot(&mut h, name);
    }
}

#[test]
fn the_preview_draws_the_project() {
    let (_fx, services) = fixture();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    h.state_mut().open(Route::Project("demo".into(), project::Tab::Verifier));
    // the first build of the scenes compiles them
    settle_within(&mut h, Duration::from_secs(600), |a| {
        a.view.as_ref().and_then(|v| v.steps.preview.as_ref()).is_some_and(crate::preview::Pane::drawn)
    });
    h.get_by_label("Planche contact");
    h.state_mut().view.as_mut().unwrap().seek_to(6.0);
    settle(&mut h, |a| a.view.as_ref().and_then(|v| v.steps.preview.as_ref()).is_some_and(|p| p.shows(6.0)));
    shot(&mut h, "review");
}

#[test]
fn the_assistant_without_a_key_says_how_to_set_one() {
    let (_fx, services) = fixture();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    h.query_all_by_label("Assistant").next().expect("the assistant button").click();
    h.run_steps(3);
    h.get_by_label("Clé OpenRouter manquante");
    shot(&mut h, "assistant-no-key");
}

#[test]
fn a_proposal_applies_and_undoes() {
    use chronophone_protocol::assistant::{Plan, StudioEdit};
    let (fx, services) = fixture();
    let capsule = fx.root.join("demo/capsule.json");
    let before = std::fs::read_to_string(&capsule).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&before).unwrap();
    let id = raw["segments"][0]["id"].as_str().unwrap().to_owned();
    let mut h = harness(services, Some("demo".into()));
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| v.detail().is_some()));
    let mut fields = serde_json::Map::new();
    fields.insert("text".into(), "Une ville, une tour, une seule langue.".into());
    let mut answer = conversation::Message::new("assistant", "Voici une accroche plus directe.");
    answer.plan = Some(Plan {
        edits: vec![StudioEdit::Update { id, fields }],
        scenes: vec![],
        warnings: vec![],
        dropped: vec![],
    });
    let view = h.state_mut().view.as_mut().unwrap();
    view.steps.chat.offline("demo", vec![conversation::Message::new("user", "Une accroche ?"), answer]);
    view.steps.assistant_open = true;
    h.run_steps(3);
    h.get_by_label("Prêt à appliquer");
    shot(&mut h, "assistant-plan");
    // no video update: it would ask for voices
    h.get_by_label("Puis mettre à jour la vidéo (voix, musique, brouillon 720p)").click();
    h.run_steps(1);
    h.get_by_label("Valider").click();
    settle(&mut h, |_| std::fs::read_to_string(&capsule).unwrap() != before);
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&capsule).unwrap()).unwrap();
    assert_eq!(after["segments"][0]["text"], "Une ville, une tour, une seule langue.");
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| !v.steps.chat.is_busy()));
    assert!(h.state().jobs.is_empty(), "no job without the update");
    h.get_by_label("Appliqué");
    h.get_by_label("Annuler ces modifications").click();
    settle(&mut h, |_| std::fs::read_to_string(&capsule).unwrap() == before);
    settle(&mut h, |a| a.view.as_ref().is_some_and(|v| !v.steps.chat.is_busy()));
    h.get_by_label("Annulé");
}
