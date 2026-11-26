//! Parity with the TypeScript studio: the same command lines, run by both in the same folder,
//! must print the same text, exit with the same code and leave the same files.
//!
//! Needs the TypeScript studio, built: `STUDIO_ORACLE_HOME=/path/to/studio cargo test -p studio-cli
//! --test parity`. Without that variable the test is skipped (and says so). No network is used:
//! the OpenRouter key variables are removed, and the cases only hit cached voices.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROJECTS: [&str; 3] = ["studio-demo", "tout-est-code", "panoptique"];

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
    files: BTreeMap<String, Vec<u8>>,
}

fn sh(cmd: &str, args: &[&str]) {
    let st = Command::new(cmd).args(args).status().expect(cmd);
    assert!(st.success(), "{cmd} {args:?}");
}

/// A fresh workspace: `home/` (template, schemas), `projects/` (copies with their timestamps,
/// a dummy PCM file for every clip of the voice manifests), an invalid project and a stray folder.
fn workspace(oracle: &Path, root: &Path) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root.join("home/templates")).unwrap();
    std::fs::create_dir_all(root.join("home/schemas")).unwrap();
    std::fs::create_dir_all(root.join("projects")).unwrap();
    sh(
        "cp",
        &["-a", &oracle.join("templates/capsule").to_string_lossy(), &root.join("home/templates/").to_string_lossy()],
    );
    for p in PROJECTS {
        let dest = root.join("projects").join(p);
        sh("cp", &["-a", &oracle.join("projects").join(p).to_string_lossy(), &dest.to_string_lossy()]);
        let manifest = dest.join("voice/manifest.json");
        if let Ok(text) = std::fs::read_to_string(&manifest) {
            let m: serde_json::Value = serde_json::from_str(&text).unwrap();
            for (id, clip) in m["clips"].as_object().unwrap() {
                let samples = (clip["dur"].as_f64().unwrap() * 44_100.0).round() as usize;
                std::fs::write(dest.join("voice").join(format!("{id}.pcm")), vec![0u8; samples * 2]).unwrap();
            }
        }
    }
    std::fs::create_dir_all(root.join("projects/casse")).unwrap();
    std::fs::write(root.join("projects/casse/capsule.json"), r#"{"title": "", "segments": [{"id": "A"}]}"#).unwrap();
    std::fs::create_dir_all(root.join("projects/vide")).unwrap();
    // same timestamps on both sides
    sh("find", &[&root.to_string_lossy(), "-exec", "touch", "-h", "-d", "2026-01-01T00:00:00Z", "{}", "+"]);
}

fn snapshot(dir: &Path, base: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
        let t = e.file_type().unwrap();
        if t.is_symlink() {
            out.insert(
                format!("{rel} ->"),
                std::fs::read_link(&p).unwrap().to_string_lossy().into_owned().into_bytes(),
            );
        } else if t.is_dir() {
            out.insert(format!("{rel}/"), Vec::new());
            snapshot(&p, base, out);
        } else {
            out.insert(rel, std::fs::read(&p).unwrap());
        }
    }
}

/// Masks what legitimately differs between two runs: modification times written by the command.
fn mask(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("\"mtime\": ") {
        let (head, tail) = rest.split_at(at + 9);
        out.push_str(head);
        let end = tail.find([',', '\n', '}']).unwrap_or(tail.len());
        let value = &tail[..end];
        out.push_str(if value == "null" { "null" } else { "<t>" });
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn run(program: &[String], args: &[&str], root: &Path) -> Run {
    let o = Command::new(&program[0])
        .args(&program[1..])
        .args(args)
        .current_dir(root)
        .env("STUDIO_HOME", root.join("home"))
        .env("STUDIO_PROJECTS", root.join("projects"))
        .env("NO_COLOR", "1")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OR_KEY")
        .env_remove("key_or")
        .env_remove("STUDIO_DEBUG")
        .output()
        .expect("run studio");
    let mut files = BTreeMap::new();
    snapshot(root, root, &mut files);
    // the timeline file's own mtime is not compared, its content is
    Run {
        code: o.status.code().unwrap_or(-1),
        stdout: mask(&String::from_utf8_lossy(&o.stdout)),
        stderr: mask(&String::from_utf8_lossy(&o.stderr)),
        files,
    }
}

fn cases() -> Vec<Vec<&'static str>> {
    let mut c: Vec<Vec<&str>> = vec![
        vec![],
        vec!["help"],
        vec!["help", "status"],
        vec!["help", "nope"],
        vec!["nope"],
        vec!["--json"],
        vec!["status", "--foo"],
        vec!["status", "--help"],
        vec!["new", "--title"],
        vec!["status"],
        vec!["status", "--json"],
        vec!["status", "absent", "--json"],
        vec!["status", "casse", "--json"],
        vec!["projects"],
        vec!["projects", "--json"],
        vec!["new", "essai"],
        vec!["new", "essai", "--title", "Été $& 2", "--json"],
        vec!["new", "vertical", "--vertical", "--json"],
        vec!["new", "Mauvais"],
        vec!["new", "studio-demo"],
        vec!["new", "ailleurs", "--dir", "autres"],
        vec!["schema", "--json"],
        vec!["voices", "--n", "0"],
        vec!["voices", "--n", "x"],
        vec!["render", "studio-demo", "--codec"],
    ];
    for p in PROJECTS {
        let p: &'static str = p;
        c.extend([
            vec!["status", p],
            vec!["status", p, "--json"],
            vec!["timeline", p],
            vec!["timeline", p, "--estimate", "--json"],
            vec!["tts", p, "--json"],
            vec!["tts", p, "--force"],
            vec!["short", p],
            vec!["short", p, "--json"],
            vec!["short", p, "--segments", "zzz"],
            vec!["short", p, "--segments", ","],
            vec!["clean", p, "--json"],
        ]);
    }
    c.extend([
        vec!["short", "studio-demo", "--segments", "intro,web,intro"],
        vec!["short", "studio-demo", "--segments", "intro,web", "--json"],
        vec!["short", "studio-demo", "--segments", " web , musique", "--title", "Court $' x", "--name", "court"],
        vec!["short", "tout-est-code", "--segments", "intro", "--dir", "ailleurs", "--json"],
        vec!["short", "studio-demo", "--segments", "intro", "--name", "Bad"],
    ]);
    c
}

#[test]
fn same_behaviour_as_the_typescript_studio() {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        eprintln!("parity skipped: set STUDIO_ORACLE_HOME to a built TypeScript studio");
        return;
    };
    let ts: Vec<String> = vec!["node".into(), oracle.join("bin/studio.mjs").to_string_lossy().into_owned()];
    let rs: Vec<String> = vec![env!("CARGO_BIN_EXE_studio-rs").to_owned()];
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("w");
    let mut failures = Vec::new();
    let all = cases();
    for args in &all {
        workspace(&oracle, &root);
        let a = run(&ts, args, &root);
        workspace(&oracle, &root);
        let b = run(&rs, args, &root);
        let mut diff = Vec::new();
        if a.code != b.code {
            diff.push(format!("exit {} ≠ {}", a.code, b.code));
        }
        if a.stdout != b.stdout {
            diff.push(format!("stdout\n--- ts\n{}\n--- rs\n{}", a.stdout, b.stdout));
        }
        if a.stderr != b.stderr {
            diff.push(format!("stderr\n--- ts\n{}\n--- rs\n{}", a.stderr, b.stderr));
        }
        let keys: std::collections::BTreeSet<_> = a.files.keys().chain(b.files.keys()).collect();
        for k in keys {
            match (a.files.get(k), b.files.get(k)) {
                (Some(x), Some(y)) if x == y => {}
                (x, y) => diff.push(format!(
                    "file {k}: {}",
                    match (x, y) {
                        (Some(x), Some(y)) => format!(
                            "differs\n--- ts\n{}\n--- rs\n{}",
                            String::from_utf8_lossy(x),
                            String::from_utf8_lossy(y)
                        ),
                        (Some(_), None) => "only written by ts".to_owned(),
                        _ => "only written by rs".to_owned(),
                    }
                )),
            }
        }
        if !diff.is_empty() {
            failures.push(format!("studio {}\n{}", args.join(" "), diff.join("\n")));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n\n{}", failures.len(), all.len(), failures.join("\n\n"));
}

/// Every project of the TypeScript studio (scenes not ported included): status, timeline and
/// short only read the capsule and the voice manifest, so all of them must match.
#[test]
fn whole_corpus() {
    let Some(oracle) = std::env::var_os("STUDIO_ORACLE_HOME").map(PathBuf::from) else {
        eprintln!("parity skipped: set STUDIO_ORACLE_HOME to a built TypeScript studio");
        return;
    };
    let ts: Vec<String> = vec!["node".into(), oracle.join("bin/studio.mjs").to_string_lossy().into_owned()];
    let rs: Vec<String> = vec![env!("CARGO_BIN_EXE_studio-rs").to_owned()];
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("w");
    workspace(&oracle, &root);
    let mut names: Vec<String> = std::fs::read_dir(oracle.join("projects"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("capsule.json").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for n in &names {
        let dest = root.join("projects").join(n);
        if !dest.exists() {
            sh("cp", &["-a", &oracle.join("projects").join(n).to_string_lossy(), &dest.to_string_lossy()]);
        }
    }
    let shorts = root.join("shorts");
    let mut failures = Vec::new();
    let mut count = 0;
    for n in &names {
        let capsule: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("projects").join(n).join("capsule.json")).unwrap())
                .unwrap();
        let ids: Vec<&str> = capsule["segments"].as_array().unwrap().iter().filter_map(|s| s["id"].as_str()).collect();
        let pick = ids.iter().rev().take(2).copied().collect::<Vec<_>>().join(",");
        let shorts_dir = shorts.to_string_lossy().into_owned();
        let runs: Vec<Vec<&str>> = vec![
            vec!["status", n, "--json"],
            vec!["timeline", n, "--json"],
            vec!["timeline", n, "--estimate"],
            vec!["short", n, "--json"],
            vec!["short", n, "--segments", &pick, "--dir", &shorts_dir, "--title", "Court", "--json"],
        ];
        for args in runs {
            count += 1;
            let mut outcome = Vec::new();
            for program in [&ts, &rs] {
                let _ = std::fs::remove_dir_all(root.join("projects").join(n).join(".studio"));
                let _ = std::fs::remove_dir_all(&shorts);
                let o = Command::new(&program[0])
                    .args(&program[1..])
                    .args(&args)
                    .current_dir(&root)
                    .env("STUDIO_HOME", root.join("home"))
                    .env("STUDIO_PROJECTS", root.join("projects"))
                    .env("NO_COLOR", "1")
                    .env_remove("OPENROUTER_API_KEY")
                    .env_remove("OR_KEY")
                    .env_remove("key_or")
                    .output()
                    .unwrap();
                let mut files = BTreeMap::new();
                for d in [root.join("projects").join(n).join(".studio"), shorts.clone()] {
                    if d.exists() {
                        snapshot(&d, &root, &mut files);
                    }
                }
                outcome.push((
                    o.status.code(),
                    mask(&String::from_utf8_lossy(&o.stdout)),
                    mask(&String::from_utf8_lossy(&o.stderr)),
                    files,
                ));
            }
            if outcome[0] != outcome[1] {
                let (a, b) = (&outcome[0], &outcome[1]);
                failures.push(format!(
                    "studio {}\n--- ts {:?}\n{}{}\n--- rs {:?}\n{}{}\nfiles equal: {}",
                    args.join(" "),
                    a.0,
                    a.1,
                    a.2,
                    b.0,
                    b.1,
                    b.2,
                    a.3 == b.3
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.join("projects/casse"));
    assert!(failures.is_empty(), "{} of {count} runs differ:\n\n{}", failures.len(), failures.join("\n\n"));
    eprintln!("{count} runs over {} projects: identical", names.len());
}
