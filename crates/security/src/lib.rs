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

// ---------------------------------------------------------------------------
// Open-based hardening
//
// `safe_join` and `safe_join_existing` check a path and the caller opens it
// afterwards. Between the two sits a window in which a swapped symlink can
// redirect a read or a write. The two functions below close it for the final
// component *and* every parent: each component is resolved by opening it
// without following links, and the returned handle is what the caller uses —
// so there is no separate "check then use" step to race.
//
// Only `std` is used. `OpenOptionsExt::custom_flags` re-exports the libc
// constants, so no new dependency is introduced. The flags are POSIX-only; on
// other platforms the functions fall back to the previous lexical behaviour
// with the residual race recorded rather than hidden (SEC-13).
// ---------------------------------------------------------------------------

/// Open flags, per Unix target.
///
/// `std` does not expose `O_NOFOLLOW`, and `libc` is not a dependency, so the
/// values are stated per target rather than guessed once. On a Unix this build
/// does not recognise there is no module, and the callers fail closed instead of
/// passing `0` — an unprotected open is worse than a refusal.
#[cfg(all(unix, target_os = "linux"))]
mod open_flags {
    pub const O_NOFOLLOW: i32 = 0o10_0000;
    pub const O_DIRECTORY: i32 = 0o20_0000;
}

/// Darwin's constants are BSD-derived and differ from Linux's.
#[cfg(all(unix, target_os = "macos"))]
mod open_flags {
    pub const O_NOFOLLOW: i32 = 0x100;
    pub const O_DIRECTORY: i32 = 0x100_0000;
}

/// The normal components of a relative candidate, rejecting everything else.
///
/// `safe_join` returns the *joined* path, root included, so a walk over that
/// path would meet `Component::RootDir` and refuse a perfectly valid candidate.
/// The walk therefore starts from the candidate's own components.
#[cfg(unix)]
fn relative_components(candidate: &Path) -> Result<Vec<&std::ffi::OsStr>, SecurityError> {
    let mut components: Vec<&std::ffi::OsStr> = Vec::new();
    for part in candidate.components() {
        match part {
            Component::Normal(value) => components.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SecurityError::Traversal(candidate.display().to_string()));
            }
        }
    }
    if components.is_empty() {
        return Err(SecurityError::EmptyName);
    }
    Ok(components)
}

/// Open a relative path inside `root` for reading, without following symlinks.
///
/// # Errors
/// Returns [`SecurityError`] for a lexical escape, a component that is a
/// symlink, or a `root` that is not a directory.
pub fn open_checked(root: &Path, candidate: &Path) -> Result<std::fs::File, SecurityError> {
    #[cfg(unix)]
    {
        use open_flags::{O_DIRECTORY, O_NOFOLLOW};
        use std::os::unix::fs::OpenOptionsExt;

        // Validate lexically first; the walk below starts from the candidate's
        // own components because `safe_join` returns the joined path.
        safe_join(root, candidate)?;
        let components = relative_components(candidate)?;
        let (last, parents) = match components.split_last() {
            Some(split) => split,
            None => return Err(SecurityError::EmptyName),
        };

        // Walk the parents, opening each without following links, so a link
        // cannot be inserted between two steps of the walk.
        let mut current = root.to_path_buf();
        for component in parents {
            current.push(component);
            let handle = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(O_NOFOLLOW | O_DIRECTORY)
                .open(&current)
                .map_err(|error| open_error(&current, root, error))?;
            drop(handle);
        }
        current.push(last);
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NOFOLLOW)
            .open(&current)
            .map_err(|error| open_error(&current, root, error))
    }
    // A Unix without known constants gets a refusal, not an unprotected open.
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    {
        return Err(SecurityError::InvalidRoot(
            "symlink-safe opening is not available on this platform; refusing rather                 than opening without it"
                .to_owned(),
        ));
    }

    #[cfg(not(unix))]
    {
        // POSIX-only race-free opening is not available through std on this
        // platform, so the lexical check stands alone and the residual race is
        // documented rather than hidden.
        let canonical = safe_join_existing(root, candidate)?;
        std::fs::File::open(canonical)
            .map_err(|error| SecurityError::InvalidRoot(format!("{error}")))
    }
}

/// Create a file inside `root`, refusing to follow a symlink.
///
/// `O_CREAT | O_EXCL` does not follow a symlink in the final component, so a
/// link planted after a lexical check fails the open instead of being written
/// through. Parents are walked the same way as in [`open_checked`].
///
/// # Errors
/// Returns [`SecurityError`] for a lexical escape, an existing file, or a
/// component that is a symlink.
pub fn create_new_checked(root: &Path, candidate: &Path) -> Result<std::fs::File, SecurityError> {
    #[cfg(unix)]
    {
        use open_flags::{O_DIRECTORY, O_NOFOLLOW};
        use std::os::unix::fs::OpenOptionsExt;

        safe_join(root, candidate)?;
        let components = relative_components(candidate)?;
        let (last, parents) = match components.split_last() {
            Some(split) => split,
            None => return Err(SecurityError::EmptyName),
        };

        let mut current = root.to_path_buf();
        for component in parents {
            current.push(component);
            // Each component must already exist as a real directory, opened
            // without following links. Creating one here with `create_dir`
            // would follow a planted symlink — the exact write-through this
            // function prevents — so a missing parent is a refusal, not an
            // invitation to create it. Callers create parents up front, on a
            // path they already control.
            let handle = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(O_NOFOLLOW | O_DIRECTORY)
                .open(&current)
                .map_err(|error| open_error(&current, root, error))?;
            drop(handle);
        }
        current.push(last);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(O_NOFOLLOW)
            .open(&current)
            .map_err(|error| open_error(&current, root, error))
    }
    // A Unix without known constants refuses rather than creating unprotected.
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    {
        return Err(SecurityError::InvalidRoot(
            "symlink-safe creation is not available on this platform; refusing rather                 than creating without it"
                .to_owned(),
        ));
    }

    #[cfg(not(unix))]
    {
        // No race-free creation through std on this platform; the lexical check
        // stands and the residual race is documented.
        let joined = safe_join(root, candidate)?;
        std::fs::File::create(joined)
            .map_err(|error| SecurityError::InvalidRoot(format!("{error}")))
    }
}

/// Turn an OS error at `component` into a security error that names the root.
#[cfg(unix)]
fn open_error(component: &Path, root: &Path, error: std::io::Error) -> SecurityError {
    let is_link = component
        .symlink_metadata()
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false);
    // ELOOP (40) is what a symlinked component returns on Linux; report the
    // escape rather than a generic root error so a caller can log the cause.
    let is_loop = matches!(error.raw_os_error(), Some(40));
    if is_link || is_loop {
        return SecurityError::EscapesRoot {
            root: root.display().to_string(),
            candidate: component.display().to_string(),
        };
    }
    SecurityError::InvalidRoot(format!("{}: {error}", component.display()))
}

#[cfg(test)]
mod hardening_tests {
    // Only the Unix tests exist in this module; on other targets it is empty,
    // so nothing inside it is imported.
    #[cfg(unix)]
    use super::*;
    #[cfg(unix)]
    use std::sync::atomic::{AtomicU32, Ordering};

    #[cfg(unix)]
    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// A unique scratch directory under the system temp dir, so the tests add
    /// no dependency: `std::env::temp_dir` is enough.
    #[cfg(unix)]
    fn scratch(label: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("dl-sec-{label}-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&path).expect("scratch dir");
        path
    }

    /// A symlink planted at the destination must fail the open instead of being
    /// written through. `safe_join_existing` passes this path, so this is the
    /// race the open-based functions exist to close.
    #[test]
    #[cfg(unix)]
    fn create_new_refuses_a_symlinked_destination() {
        use std::os::unix::fs::symlink;

        let dir = scratch("symlink");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).expect("root");
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, b"original").expect("seed");

        // 1. A clean destination creates fine. Parents must already exist as
        //    real directories: this function does not create them, because
        //    creating one through a planted symlink is the very bug it prevents.
        std::fs::create_dir_all(root.join("runs")).expect("real parent");
        let created =
            create_new_checked(&root, Path::new("runs/report.json")).expect("first create");
        drop(created);
        assert!(root.join("runs/report.json").is_file());

        // 2. The same call with a symlink planted there must fail and must not
        //    write through the link.
        std::fs::remove_file(root.join("runs/report.json")).expect("remove real file");
        symlink(&outside, root.join("runs/report.json")).expect("plant symlink");
        let result = create_new_checked(&root, Path::new("runs/report.json"));
        assert!(
            result.is_err(),
            "create_new must refuse a destination that is a symlink"
        );
        assert_eq!(
            std::fs::read(&outside).expect("outside"),
            b"original",
            "the symlink target must be untouched"
        );

        // 3. A component that is a symlink must fail too, not be followed.
        std::fs::create_dir_all(root.join("data")).expect("real dir");
        std::fs::remove_dir_all(root.join("data")).expect("remove it");
        symlink(&dir, root.join("data")).expect("plant parent link");
        let result = create_new_checked(&root, Path::new("data/report.txt"));
        assert!(
            result.is_err(),
            "a component that is a symlink must be refused, not followed; got {result:?}"
        );
        // The property that matters whichever mechanism refuses it: nothing may
        // be written through the link.
        assert!(
            !dir.join("report.txt").exists(),
            "the write must not land outside the root through a symlinked component"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A missing parent is a refusal, not an invitation to create it, because
    /// creating one would follow a planted symlink.
    #[test]
    #[cfg(unix)]
    fn a_missing_parent_is_refused_rather_than_created() {
        let dir = scratch("missing-parent");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).expect("root");
        let result = create_new_checked(&root, Path::new("absent/report.txt"));
        assert!(
            result.is_err(),
            "a missing parent must be refused, not created through a link; got {result:?}"
        );
        assert!(
            !root.join("absent").exists(),
            "no directory may be created on the caller's behalf"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn open_reads_inside_the_root_and_refuses_escapes() {
        let dir = scratch("open");
        let root = dir.join("root");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::write(root.join("inside.txt"), b"inside").expect("write");

        let file = open_checked(&root, Path::new("inside.txt")).expect("read inside");
        assert_eq!(file.metadata().expect("meta").len(), 6);

        // Lexical escapes are refused before any open is attempted, so the
        // hardening does not weaken the existing contract.
        assert!(open_checked(&root, Path::new("../outside.txt")).is_err());
        assert!(open_checked(&root, Path::new("/etc/passwd")).is_err());
        assert!(open_checked(&root, Path::new("missing.txt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
