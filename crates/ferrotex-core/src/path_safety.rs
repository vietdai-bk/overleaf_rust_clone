use crate::error::CoreError;
use std::path::{Component, Path, PathBuf};

/// Sanitizes a project-relative path, rejecting absolute paths, traversal segments,
/// null bytes, empty strings, and Windows drive prefixes.
pub fn sanitize_rel_path(rel: &str) -> Result<PathBuf, CoreError> {
    if rel.is_empty() {
        return Err(CoreError::InvalidPath("path must not be empty".into()));
    }
    if rel.contains('\0') {
        return Err(CoreError::InvalidPath("path must not contain null bytes".into()));
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(CoreError::InvalidPath("absolute paths are not allowed".into()));
    }

    let bytes = rel.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(CoreError::InvalidPath("drive prefixes are not allowed".into()));
    }

    // Normalize backslashes for cross-platform safety before splitting components.
    let normalized = rel.replace('\\', "/");
    let mut clean = PathBuf::new();

    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.is_empty() {
                    continue;
                }
                clean.push(part);
            }
            Component::CurDir => continue,
            Component::ParentDir => {
                return Err(CoreError::InvalidPath(format!(
                    "parent traversal is not allowed: {rel}"
                )));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::InvalidPath(format!(
                    "absolute or prefixed paths are not allowed: {rel}"
                )));
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(CoreError::InvalidPath("path resolves to empty".into()));
    }

    Ok(clean)
}

/// Resolves `rel` strictly inside `root`.
/// Also rejects symlinks that would escape `root` if the target or an existing ancestor is a symlink.
pub fn resolve_within(root: &Path, rel: &str) -> Result<PathBuf, CoreError> {
    let clean_rel = sanitize_rel_path(rel)?;
    let candidate = root.join(&clean_rel);

    if let Ok(canonical_root) = root.canonicalize() {
        // Walk up to the deepest existing ancestor to ensure symlinks cannot escape root.
        let mut probe = candidate.as_path();
        while !probe.exists() {
            match probe.parent() {
                Some(parent) => probe = parent,
                None => break,
            }
        }
        if probe.exists() {
            let canonical_probe = probe.canonicalize()?;
            if !canonical_probe.starts_with(&canonical_root) {
                return Err(CoreError::InvalidPath(format!(
                    "path escapes project root: {rel}"
                )));
            }
        }
    }

    Ok(candidate)
}

/// Strips Windows verbatim prefixes (`\\?\` / `\\?\UNC\`) produced by `canonicalize()`
/// so external TeX tools and UI displays receive normal filesystem paths.
pub fn clean_canonical_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Converts a relative `Path` into a forward-slash UTF-8 display string.
pub fn normalize_display_path(path: &Path) -> String {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => {}
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_relative_paths() {
        assert_eq!(
            normalize_display_path(&sanitize_rel_path("main.tex").unwrap()),
            "main.tex"
        );
        assert_eq!(
            normalize_display_path(&sanitize_rel_path("./sections/intro.tex").unwrap()),
            "sections/intro.tex"
        );
        assert_eq!(
            normalize_display_path(&sanitize_rel_path("a\\b\\c.png").unwrap()),
            "a/b/c.png"
        );
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        let bad = [
            "",
            ".",
            "./",
            "/etc/passwd",
            "\\windows\\system32",
            "../secret.tex",
            "sections/../../secret.tex",
            "C:\\Windows\\win.ini",
            "C:relative.tex",
            "foo\0bar.tex",
        ];
        for path in bad {
            assert!(
                sanitize_rel_path(path).is_err(),
                "expected error for path: {path:?}"
            );
        }
    }

    #[test]
    fn resolve_within_blocks_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("src");
        std::fs::create_dir_all(&root).unwrap();
        assert!(resolve_within(&root, "main.tex").is_ok());
        assert!(resolve_within(&root, "../build/main.pdf").is_err());
    }
}
