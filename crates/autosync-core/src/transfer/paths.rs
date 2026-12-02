//! Safe paths for received files: a peer must never be able to write outside
//! the receive folder, overwrite existing files, or fill the disk.
use std::path::{Path, PathBuf};

use crate::types::FileEntry;

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("invalid path: {0}")]
    Invalid(String),
    #[error("not enough disk space: need {needed}, have {available}")]
    DiskFull { needed: u64, available: u64 },
}

const FORBIDDEN_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*'];
const RESERVED: &[&str] = &["CON", "PRN", "AUX", "NUL"];

/// Turns a peer-supplied relative path (`/` or `\` separated) into a safe
/// relative [`PathBuf`], or rejects it.
pub fn sanitize_rel_path(p: &str) -> Result<PathBuf, PathError> {
    let bad = |why: &str| Err(PathError::Invalid(format!("{p:?}: {why}")));
    if p.is_empty() {
        return bad("empty");
    }
    if p.starts_with('/') || p.starts_with('\\') {
        return bad("absolute");
    }
    let mut out = PathBuf::new();
    for comp in p.split(['/', '\\']) {
        if comp.is_empty() || comp == "." || comp == ".." {
            return bad("empty, '.' or '..' component");
        }
        if comp.chars().any(|c| FORBIDDEN_CHARS.contains(&c) || c.is_control()) {
            return bad("forbidden character");
        }
        if comp.ends_with('.') || comp.ends_with(' ') {
            return bad("trailing dot or space");
        }
        let stem = comp.split('.').next().unwrap_or("").to_ascii_uppercase();
        let numbered = (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0';
        if RESERVED.contains(&stem.as_str()) || numbered {
            return bad("reserved Windows name");
        }
        out.push(comp);
    }
    Ok(out)
}

/// Every path of an offer must be safe, otherwise the whole offer is refused.
pub fn validate_offer(files: &[FileEntry]) -> Result<(), PathError> {
    for f in files {
        sanitize_rel_path(&f.rel_path)?;
    }
    Ok(())
}

/// `name.ext` → `name (1).ext`, `name (2).ext`, … until the path is free.
pub fn unique_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let parent = p.parent().unwrap_or(Path::new(""));
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|n| parent.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .expect("infinite iterator")
}

/// Temporary file used while receiving.
pub fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Fails with [`PathError::DiskFull`] if `dir`'s disk has less than `needed` bytes free.
pub fn check_space(dir: &Path, needed: u64) -> Result<(), PathError> {
    // The receive folder may not exist yet: measure the nearest existing ancestor.
    let probe = dir.ancestors().find(|a| a.exists()).unwrap_or(dir);
    let available = fs4::available_space(probe).unwrap_or(u64::MAX);
    if available < needed {
        return Err(PathError::DiskFull { needed, available });
    }
    Ok(())
}
