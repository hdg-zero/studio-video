//! `studio doctor`: what the studio needs on this machine (the TypeScript studio's `doctor.ts`).
//!
//! Node.js, Chromium and Python are gone (native renderer, native audio); the checks are ffmpeg
//! and its encoders, the GPU adapters `wgpu` sees, and the Rust toolchain that compiles the scenes.

use serde::Serialize;

use crate::encoder::{self, Codec};

/// One check.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// What is checked.
    pub label: String,
    /// It passed.
    pub ok: bool,
    /// Version, adapter, advice.
    pub detail: String,
    /// A failed blocking check prevents rendering; others only slow it down or disable a feature.
    pub blocking: bool,
}

/// The adapter a render would use.
#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    /// Backend (`Vulkan`, `Gl`).
    pub profile: String,
    /// Adapter description.
    pub renderer: String,
    /// Not a software rasteriser.
    pub hardware: bool,
}

/// The whole diagnosis.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Every check, in order.
    pub checks: Vec<Check>,
    /// CPU threads.
    pub cpu_threads: usize,
    /// The selected adapter, when there is one.
    pub gpu: Option<GpuInfo>,
    /// No blocking check failed.
    pub ok: bool,
}

/// Advice when only a software adapter is found.
pub const GPU_HELP: &str = "Pas de GPU détecté : vérifiez mesa et vulkan-icd-loader (+ vulkan-radeon, vulkan-intel ou nvidia-utils). Le rendu fonctionne quand même, en plus lent (rasteriseur logiciel).";

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or_default().trim().to_owned()
}

/// Runs every check.
pub fn diagnose() -> Report {
    let mut checks = Vec::new();
    let mut add = |label: &str, ok: bool, detail: String, blocking: bool| {
        checks.push(Check { label: label.to_owned(), ok, detail, blocking });
    };
    let ff = encoder::run("ffmpeg", &["-version".into()]);
    add(
        "ffmpeg",
        ff.is_ok(),
        ff.as_ref().map_or_else(|_| "introuvable (pacman -S ffmpeg)".into(), |o| first_line(o)),
        true,
    );
    let probe = encoder::run("ffprobe", &["-version".into()]);
    add(
        "ffprobe",
        probe.is_ok(),
        probe.as_ref().map_or_else(|_| "introuvable (livré avec ffmpeg)".into(), |o| first_line(o)),
        true,
    );
    if ff.is_ok() {
        let enc = encoder::available_encoders().unwrap_or_default();
        add("encodeur libx264", enc.contains(&Codec::X264), String::new(), true);
        let hw: Vec<&str> = enc.iter().filter(|c| **c != Codec::X264).map(|c| c.name()).collect();
        add(
            "encodeur matériel",
            !hw.is_empty(),
            if hw.is_empty() { "aucun (optionnel)".into() } else { hw.join(", ") },
            false,
        );
    }
    for (name, software) in studio_gfx::adapters() {
        add(if software { "adaptateur logiciel" } else { "adaptateur GPU" }, true, name, false);
    }
    let gpu = match studio_gfx::Gpu::new(studio_gfx::GpuChoice::Auto) {
        Ok(g) => {
            let renderer = g.describe();
            let hardware = !g.is_software();
            let profile = renderer.rsplit('(').next().and_then(|r| r.split(',').next()).unwrap_or_default().to_owned();
            add("rendu GPU", hardware, renderer.clone(), false);
            Some(GpuInfo { profile, renderer, hardware })
        }
        Err(e) => {
            add("rendu (wgpu)", false, e.to_string(), true);
            None
        }
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let rust = encoder::run(&cargo, &["--version".into()]);
    add(
        "Rust (cargo)",
        rust.is_ok(),
        rust.as_ref().map_or_else(
            |_| "introuvable : installez Rust (https://rustup.rs), il compile les scènes".into(),
            |o| first_line(o),
        ),
        true,
    );
    add(
        "OPENROUTER_API_KEY",
        studio_core::voice::api_key_available(),
        "nécessaire seulement pour générer des voix".into(),
        false,
    );
    let ok = checks.iter().all(|c| c.ok || !c.blocking);
    Report { checks, cpu_threads: std::thread::available_parallelism().map_or(1, std::num::NonZero::get), gpu, ok }
}
