//! Locations of the installation itself (not of a project).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Whether `dir` looks like an installation (it has the project template).
fn is_home(dir: &Path) -> bool {
    dir.join("templates").join("capsule").join("capsule.json").is_file()
}

/// Installation root: `$CHRONOPHONE_HOME`, else the first parent of the executable that holds
/// `templates/capsule` (`target/release/chronophone` lives two levels below the repository), else
/// the repository this binary was built from.
pub static INSTALL_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    if let Some(h) = crate::env::var_os("HOME") {
        return crate::js::path::resolve_cwd(Path::new(&h));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(found) = exe.ancestors().skip(1).find(|d| is_home(d))
    {
        return found.to_path_buf();
    }
    crate::js::path::resolve(Path::new(env!("CARGO_MANIFEST_DIR")), Path::new("../.."))
});

/// `<home>/templates`.
pub fn templates_dir() -> PathBuf {
    INSTALL_DIR.join("templates")
}

/// `<home>/schemas/capsule.schema.json`.
pub fn schema_file() -> PathBuf {
    INSTALL_DIR.join("schemas").join("capsule.schema.json")
}

/// Per-user cache, following the XDG convention.
pub fn user_cache() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"), PathBuf::from);
    base.join("chronophone")
}

/// Folder holding the projects: `$CHRONOPHONE_PROJECTS`, else `<home>/projects`.
pub fn projects_root() -> PathBuf {
    let p = crate::env::var_os("PROJECTS").map_or_else(|| INSTALL_DIR.join("projects"), PathBuf::from);
    crate::js::path::resolve_cwd(&p)
}
