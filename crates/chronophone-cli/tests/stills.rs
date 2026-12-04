//! `studio stills` on a project made from the template, compared with the images the TypeScript
//! studio renders for the same timeline (Chromium + SwiftShader): the 3-D layer alone
//! (`--layer 3d`, overlays hidden in the oracle) and the whole picture (`--layer all`).
//!
//! The oracle images come from `fixtures/template/make-oracle.sh`; the timeline is the one
//! `studio timeline --estimate` computes for the template. Rendering uses the software adapter
//! (`--gpu cpu`), as the oracle does, so no GPU is needed.

use std::path::Path;
use std::process::Command;

const TIMES: [&str; 4] = ["4.7", "11", "17.4", "23.8"];

fn rgba(file: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).expect("png")));
    let mut reader = decoder.read_info().expect("png header");
    let mut data = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut data).expect("png data");
    data.truncate(info.buffer_size());
    let channels = info.color_type.samples();
    let rgba = data.chunks(channels).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    (info.width, info.height, rgba)
}

/// Mean absolute difference over RGB, and the share of pixels whose worst channel differs by
/// more than 24.
fn compare(a: &Path, b: &Path) -> (f64, f64) {
    let (aw, ah, a) = rgba(a);
    let (bw, bh, b) = rgba(b);
    assert_eq!((aw, ah), (bw, bh), "image sizes");
    let mut sum = 0u64;
    let mut over = 0u64;
    for (p, q) in a.chunks(4).zip(b.chunks(4)) {
        let d: Vec<u8> = (0..3).map(|i| p[i].abs_diff(q[i])).collect();
        sum += d.iter().map(|&x| u64::from(x)).sum::<u64>();
        over += u64::from(d.iter().any(|&x| x > 24));
    }
    let pixels = u64::from(aw) * u64::from(ah);
    #[allow(clippy::cast_precision_loss)]
    (sum as f64 / (pixels * 3) as f64, over as f64 / pixels as f64 * 100.0)
}

/// Whether `chronophone doctor` finds a software rasteriser (lavapipe or llvmpipe).
fn software_adapter() -> bool {
    let out = Command::new(env!("CARGO_BIN_EXE_chronophone")).args(["doctor", "--json"]).output().expect("doctor");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON report");
    report["checks"]
        .as_array()
        .is_some_and(|c| c.iter().any(|c| c["label"] == "adaptateur logiciel" && c["ok"] == true))
}

#[test]
fn template_stills_match_the_typescript_studio() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: ffmpeg is not installed (needed for the contact sheet)");
        return;
    }
    if !software_adapter() {
        eprintln!("skipped: no software adapter (lavapipe; Arch: vulkan-swrast), the oracle images need one");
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
    let mut failures = Vec::new();
    for (layer, oracle) in [("3d", "oracle"), ("all", "oracle-all")] {
        let st = Command::new(bin)
            .arg("stills")
            .arg(&project)
            .args(TIMES)
            .args(["--gpu", "cpu", "--layer", layer])
            .output()
            .expect("studio stills");
        assert!(st.status.success(), "studio stills --layer {layer}: {}", String::from_utf8_lossy(&st.stderr));
        assert!(project.join(".studio/contact_sheet.png").is_file(), "contact sheet");
        for t in TIMES {
            let name = format!("t{t}.png");
            let (mean, over) = compare(&project.join(".studio/stills").join(&name), &fixtures.join(oracle).join(&name));
            eprintln!("--layer {layer} {name}: mean {mean:.3}, >24 {over:.3} %");
            if mean > 1.0 || over > 1.0 {
                failures.push(format!("--layer {layer} {name}: mean {mean:.3}, >24 {over:.3} %"));
            }
        }
    }
    assert!(failures.is_empty(), "differs from the TypeScript studio:\n{}", failures.join("\n"));
}
