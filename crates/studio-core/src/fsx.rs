//! File copies with the semantics of Node's `fs.cp(src, dst, { recursive: true })`.

use std::io;
use std::path::Path;

/// Copies a file, a symbolic link or a folder tree. Symbolic links are recreated, pointing to
/// their target resolved against the source folder (Node's default without `verbatimSymlinks`).
pub fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(src)?;
    let ft = meta.file_type();
    if ft.is_symlink() {
        let target = std::fs::read_link(src)?;
        let base = src.parent().unwrap_or(Path::new("/"));
        let resolved = crate::js::path::resolve(base, &target);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        return std::os::unix::fs::symlink(resolved, dst);
        // the studio runs on Unix; other targets (the web UI's wasm) only share the types
        #[cfg(not(unix))]
        return Err(io::Error::new(io::ErrorKind::Unsupported, format!("symbolic link {}", resolved.display())));
    }
    if ft.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_recursive(&e.path(), &dst.join(e.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(src, dst).map(|_| ())
}
