//! Security primitives used by the CLI, the report writer and the plugin
//! loader.
//!
//! The rules here are intentionally simple and testable. A path that is not
//! provably inside the allowed root is rejected; a serial number is redacted
//! before it can reach a shared report.

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// Why an operation was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityError {
    /// The candidate path is absolute or starts with a root/prefix component.
    AbsolutePath(String),
    /// The candidate path contains `..` or another non-normal component.
    Traversal(String),
    /// The resolved path escapes the allowed root.
    EscapesRoot { root: String, candidate: String },
    /// The root itself could not be canonicalised.
    InvalidRoot(String),
    /// The file name was empty after sanitisation.
    EmptyName,
}

impl fmt::Display for SecurityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AbsolutePath(path) => write!(f, "absolute paths are not accepted: {path}"),
            Self::Traversal(path) => write!(f, "path traversal is not accepted: {path}"),
            Self::EscapesRoot { root, candidate } => {
                write!(f, "{candidate} resolves outside {root}")
            }
            Self::InvalidRoot(root) => write!(f, "invalid root directory: {root}"),
            Self::EmptyName => write!(f, "the name is empty after sanitisation"),
        }
    }
}

impl std::error::Error for SecurityError {}

/// Join an untrusted relative path onto a trusted root without allowing the
/// result to escape it.
///
/// The check is purely lexical: `..` and absolute components are rejected
/// before touching the filesystem, so it also works for paths that do not
/// exist yet (report output files).
pub fn safe_join(
    root: impl AsRef<Path>,
    candidate: impl AsRef<Path>,
) -> Result<PathBuf, SecurityError> {
    let root = root.as_ref();
    let candidate = candidate.as_ref();
    if candidate.as_os_str().is_empty() {
        return Err(SecurityError::EmptyName);
    }
    if candidate.is_absolute() {
        return Err(SecurityError::AbsolutePath(candidate.display().to_string()));
    }

    let mut relative = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SecurityError::Traversal(candidate.display().to_string()));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(SecurityError::EmptyName);
    }
    Ok(root.join(relative))
}

/// Join and canonicalise, additionally proving the real path is inside the
/// canonical root. Use this when the file already exists and symlinks matter.
pub fn safe_join_existing(
    root: impl AsRef<Path>,
    candidate: impl AsRef<Path>,
) -> Result<PathBuf, SecurityError> {
    let root = root.as_ref();
    let joined = safe_join(root, candidate)?;
    let canonical_root = root
        .canonicalize()
        .map_err(|_| SecurityError::InvalidRoot(root.display().to_string()))?;
    let canonical_joined = joined
        .canonicalize()
        .map_err(|_| SecurityError::InvalidRoot(joined.display().to_string()))?;
    if canonical_joined.starts_with(&canonical_root) {
        Ok(canonical_joined)
    } else {
        Err(SecurityError::EscapesRoot {
            root: canonical_root.display().to_string(),
            candidate: canonical_joined.display().to_string(),
        })
    }
}

/// Remove path separators, control characters and leading dots from a
/// user-supplied file name. The result always has at least one character.
#[must_use]
pub fn sanitize_filename(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for character in input.chars() {
        let allowed = character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | ' ');
        if allowed {
            out.push(character);
        } else {
            out.push('_');
        }
    }
    let mut cleaned = out.trim().to_owned();
    while cleaned.starts_with('.') || cleaned.starts_with('_') {
        cleaned.remove(0);
    }
    let truncated: String = cleaned.chars().take(128).collect();
    let truncated = truncated.trim_end_matches(['.', ' ', '_']).to_owned();
    if truncated.is_empty() {
        "unnamed".to_owned()
    } else {
        truncated
    }
}

/// Keep at most the last four characters of a serial number visible.
#[must_use]
pub fn redact_serial(serial: &str) -> String {
    let cleaned = serial.trim();
    if cleaned.is_empty() {
        return String::new();
    }
    let visible: String = cleaned
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("****{visible}")
}

/// Keep the vendor prefix of a MAC address and mask the rest.
#[must_use]
pub fn redact_mac(mac: &str) -> String {
    let cleaned = mac.trim();
    if cleaned.is_empty() {
        return String::new();
    }
    let groups: Vec<&str> = cleaned.split(':').collect();
    if groups.len() >= 3 {
        format!("{}:{}:**:**:**:**", groups[0], groups[1])
    } else {
        "**:**:**:**:**:**".to_owned()
    }
}

/// Escape a value for a single shell argument. This is defence in depth for
/// logging; the project never builds shell commands from user input.
#[must_use]
pub fn shell_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for character in value.chars() {
        if character == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(character);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_relative_path_joins() {
        let joined = safe_join("/tmp/reports", "run/report.json").unwrap();
        assert_eq!(joined, PathBuf::from("/tmp/reports/run/report.json"));
    }

    #[test]
    fn parent_component_is_rejected() {
        assert!(matches!(
            safe_join("/tmp/reports", "../etc/passwd"),
            Err(SecurityError::Traversal(_))
        ));
        assert!(matches!(
            safe_join("/tmp/reports", "a/../../b"),
            Err(SecurityError::Traversal(_))
        ));
    }

    #[test]
    fn absolute_path_is_rejected() {
        assert!(matches!(
            safe_join("/tmp/reports", "/etc/passwd"),
            Err(SecurityError::AbsolutePath(_))
        ));
    }

    #[test]
    fn dot_prefix_is_ignored_but_not_a_traversal() {
        assert_eq!(
            safe_join("/tmp", "./file.txt").unwrap(),
            PathBuf::from("/tmp/file.txt")
        );
    }

    #[test]
    fn existing_symlink_escape_is_rejected() {
        let root = std::env::temp_dir().join(format!("dl-sec-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("dl-out-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
        std::fs::write(&outside, b"x").unwrap();
        let link = root.join("link");
        let _ = std::fs::remove_file(&link);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        #[cfg(unix)]
        {
            assert!(matches!(
                safe_join_existing(&root, "link"),
                Err(SecurityError::EscapesRoot { .. })
            ));
            let inside = root.join("inside.txt");
            std::fs::write(&inside, b"ok").unwrap();
            assert!(safe_join_existing(&root, "inside.txt").is_ok());
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&outside);
    }

    #[test]
    fn filename_sanitisation_cannot_escape() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "etc_passwd");
        assert_eq!(sanitize_filename(".."), "unnamed");
        assert_eq!(sanitize_filename("report 1.json"), "report 1.json");
        assert_eq!(sanitize_filename("a\u{0}b"), "a_b");
        assert_eq!(sanitize_filename(&"x".repeat(300)).len(), 128);
    }

    #[test]
    fn serial_redaction_keeps_last_four() {
        assert_eq!(redact_serial("ABC12345"), "****2345");
        assert_eq!(redact_serial("abc"), "****abc");
        assert_eq!(redact_serial(""), "");
    }

    #[test]
    fn mac_redaction_masks_host_part() {
        assert_eq!(redact_mac("aa:bb:cc:dd:ee:ff"), "aa:bb:**:**:**:**");
        assert_eq!(redact_mac("nonsense"), "**:**:**:**:**:**");
    }

    #[test]
    fn shell_quoting_escapes_single_quotes() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
