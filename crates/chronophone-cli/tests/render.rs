//! `studio render` and `studio check` on a project made from the template: one segment rendered
//! as a draft on the best adapter, its frame count and metadata, the cache that makes the
//! second render instant, the contact sheet of `check`.
//!
//! The comparison with the TypeScript studio's videos is `cargo xtask render-parity`.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

fn studio(args: &[&str], project: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_chronophone"))
        .args(&args[..1])
        .arg(project)
        .args(&args[1..])
        .arg("--json")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OR_KEY")
        .env_remove("key_or")
        .output()
        .expect("studio");
    assert!(out.status.success(), "studio {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("JSON result")
}

fn ffprobe(video: &Path, entries: &str) -> String {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries", entries, "-of", "default=nw=1"])
        .arg(video)
        .output()
        .expect("ffprobe");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn renders_a_segment_then_reuses_its_chunks() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/template");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = env!("CARGO_BIN_EXE_chronophone");
    let st = Command::new(bin).args(["new", "demo", "--dir"]).arg(dir.path()).output().expect("studio new");
    assert!(st.status.success(), "studio new: {}", String::from_utf8_lossy(&st.stderr));
    let project = dir.path().join("demo");
    std::fs::create_dir_all(project.join(".studio")).unwrap();
    std::fs::copy(fixtures.join("timeline.json"), project.join(".studio/timeline.json")).unwrap();

    let args = ["render", "--draft", "--only", "idee", "--chunk-frames", "60", "-j", "2"];
    let first = studio(&args, &project);
    // idee: 7.3 s → 14.833 s, frames 219 to 445 at 30 fps, in 4 chunks
    assert_eq!(first["frames"], 226);
    assert_eq!(first["renderedFrames"], 226);
    let video = Path::new(first["output"].as_str().unwrap()).to_path_buf();
    assert!(video.ends_with("out/demo_brouillon_idee.mp4"), "{}", video.display());
    let chunks: Vec<_> = std::fs::read_dir(project.join(".studio/chunks/draft")).unwrap().flatten().collect();
    assert_eq!(chunks.len(), 4, "one file per chunk, no partial file left");
    let probe = ffprobe(
        &video,
        "stream=codec_name,width,height,pix_fmt,color_range,color_space,color_transfer,color_primaries,r_frame_rate,nb_read_frames",
    );
    assert_eq!(
        probe,
        "codec_name=h264\nwidth=1280\nheight=720\npix_fmt=yuv420p\ncolor_range=tv\ncolor_space=bt709\n\
         color_transfer=bt709\ncolor_primaries=bt709\nr_frame_rate=30/1\nnb_read_frames=226\n"
    );

    let second = studio(&args, &project);
    assert_eq!(second["renderedFrames"], 0, "every chunk comes from the cache");

    let check = Command::new(bin).arg("check").arg(&video).args(["0.5", "3.7", "--json"]).output().expect("check");
    assert!(check.status.success(), "studio check: {}", String::from_utf8_lossy(&check.stderr));
    let sheet: Value = serde_json::from_slice(&check.stdout).unwrap();
    assert!(sheet["file"].as_str().unwrap().ends_with("demo_brouillon_idee_check.png"));
    assert!(Path::new(sheet["file"].as_str().unwrap()).is_file());
    let late = Command::new(bin).arg("check").arg(&video).arg("60").output().expect("check");
    assert!(!late.status.success(), "a time past the end is an error");
}

#[test]
fn doctor_reports_as_json() {
    let out = Command::new(env!("CARGO_BIN_EXE_chronophone")).args(["doctor", "--json"]).output().expect("doctor");
    let report: Value = serde_json::from_slice(&out.stdout).expect("JSON report");
    assert!(report["checks"].as_array().is_some_and(|c| c.iter().any(|c| c["label"] == "ffmpeg")));
    assert!(report["cpuThreads"].as_u64().is_some_and(|n| n > 0));
    // as the TypeScript studio: with --json, failures are in the report, not in the exit code
    assert!(out.status.success());
    assert!(report["ok"].is_boolean());
}
