//! Portable installation, version switching and rollback.
//!
//! Layout under the install root:
//!
//! ```text
//! <root>/versions/<version>/devicelab   extracted release content
//! <root>/bin/devicelab                  launcher symlink to the active build (Unix)
//! <root>/install.json                   authoritative active/previous pointer and log
//! ```
//!
//! The archive contract is deliberately small: a gzipped tar whose entries are
//! plain relative paths, regular files and directories only, containing a
//! `devicelab` binary at its root. Archives that violate the contract — path
//! traversal, links, devices, oversized expansion — are refused before the
//! active version is touched. A release is only installed after its bytes match
//! the signed length and hash, so a mirror cannot swap the payload.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use flate2::read::GzDecoder;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{Channel, Release, UpdateError};

/// Name of the release binary inside an archive and inside an install root.
pub const BINARY_NAME: &str = "devicelab";

/// History file inside the install root.
pub const HISTORY_FILE: &str = "install.json";

/// Current install-history schema.
pub const HISTORY_SCHEMA: u32 = 1;

/// Largest expansion an archive may produce, in bytes.
pub const EXTRACT_LIMIT: u64 = 512 * 1024 * 1024;

/// Largest number of entries an archive may contain.
pub const MAX_ENTRIES: usize = 10_000;

/// One install or rollback event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallEventKind {
    /// A release was extracted and made active.
    Install,
    /// The previous version was made active again.
    Rollback,
}

/// A recorded change to the active version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallEvent {
    /// What happened.
    pub kind: InstallEventKind,
    /// Version that became active.
    pub version: String,
    /// Version that was active before, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    /// RFC 3339 UTC timestamp.
    pub at: String,
    /// Signed artifact hash, for installs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Signed artifact length, for installs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Channel the installed release came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<Channel>,
}

/// The authoritative install state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallHistory {
    /// Must equal [`HISTORY_SCHEMA`].
    pub schema: u32,
    /// Active version, if any.
    pub current: Option<String>,
    /// Version a rollback would activate, if any.
    pub previous: Option<String>,
    /// Newest-last event log.
    #[serde(default)]
    pub events: Vec<InstallEvent>,
}

impl Default for InstallHistory {
    fn default() -> Self {
        Self {
            schema: HISTORY_SCHEMA,
            current: None,
            previous: None,
            events: Vec::new(),
        }
    }
}

impl InstallHistory {
    fn validate(&self) -> Result<(), UpdateError> {
        if self.schema != HISTORY_SCHEMA {
            return Err(UpdateError::Install(format!(
                "{HISTORY_FILE} schema {} is not supported (this build writes {HISTORY_SCHEMA})",
                self.schema
            )));
        }
        if let Some(current) = &self.current {
            check_version(current, "current")?;
        }
        if let Some(previous) = &self.previous {
            check_version(previous, "previous")?;
        }
        for event in &self.events {
            check_version(&event.version, "event version")?;
            if let Some(previous) = &event.previous {
                check_version(previous, "event previous")?;
            }
        }
        Ok(())
    }
}

fn check_version(value: &str, field: &str) -> Result<Version, UpdateError> {
    Version::parse(value).map_err(|error| {
        UpdateError::Install(format!(
            "{HISTORY_FILE} {field} '{value}' is not a semantic version: {error}"
        ))
    })
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Result of making a version active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallOutcome {
    /// Version now active.
    pub version: String,
    /// Directory that holds the version.
    pub directory: PathBuf,
    /// Version a rollback would activate.
    pub previous: Option<String>,
    /// Path to the active binary.
    pub binary: PathBuf,
    /// True when the same version was already active and was replaced.
    pub reinstalled: bool,
}

/// An install root and its history.
#[derive(Debug, Clone)]
pub struct Installer {
    root: PathBuf,
    history: InstallHistory,
}

impl Installer {
    /// Open an install root, creating nothing yet.
    ///
    /// A root without a history file is an empty installation.
    ///
    /// # Errors
    /// Fails when the history file cannot be read or does not validate.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, UpdateError> {
        let root = root.into();
        let path = root.join(HISTORY_FILE);
        let history = match fs::read(&path) {
            Ok(bytes) => {
                let history: InstallHistory = serde_json::from_slice(&bytes).map_err(|error| {
                    UpdateError::Install(format!("{} is not valid JSON: {error}", path.display()))
                })?;
                history.validate()?;
                history
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => InstallHistory::default(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self { root, history })
    }

    /// Install root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Path of the history file.
    #[must_use]
    pub fn history_path(&self) -> PathBuf {
        self.root.join(HISTORY_FILE)
    }

    /// Current install state.
    #[must_use]
    pub fn history(&self) -> &InstallHistory {
        &self.history
    }

    /// Version that is active, parsed.
    ///
    /// # Errors
    /// Fails when nothing is installed.
    pub fn current_version(&self) -> Result<Version, UpdateError> {
        let Some(current) = &self.history.current else {
            return Err(UpdateError::Install(
                "nothing is installed in this root".to_owned(),
            ));
        };
        check_version(current, "current").map_err(|_| {
            UpdateError::Install(format!("the active version '{current}' is not semver"))
        })
    }

    /// Path to the active binary.
    ///
    /// # Errors
    /// Fails when nothing is installed or the recorded version is missing on
    /// disk (a partially removed root).
    pub fn current_binary(&self) -> Result<PathBuf, UpdateError> {
        let Some(current) = &self.history.current else {
            return Err(UpdateError::Install(
                "nothing is installed in this root".to_owned(),
            ));
        };
        let binary = self.root.join("versions").join(current).join(BINARY_NAME);
        if !binary.is_file() {
            return Err(UpdateError::Install(format!(
                "active version {current} has no binary at {}",
                binary.display()
            )));
        }
        Ok(binary)
    }

    /// Extract, verify and activate a release.
    ///
    /// The artifact is hashed against the signed entry before anything under
    /// `versions/` is created. Reinstalling the active version or installing
    /// an older one is refused unless `force` is set; rollback is the normal
    /// way back.
    ///
    /// # Errors
    /// Fails when the entry or archive is invalid, the artifact does not match
    /// its signed hash and length, the archive breaks the layout contract, or
    /// the history file cannot be written.
    pub fn install(
        &mut self,
        release: &Release,
        archive: &Path,
        force: bool,
    ) -> Result<InstallOutcome, UpdateError> {
        let version = release.parsed_version()?;
        let identity = version.to_string();

        if let Some(current) = &self.history.current {
            let installed = check_version(current, "current")?;
            if installed == version && !force {
                return Err(UpdateError::Install(format!(
                    "{identity} is already active; pass force to reinstall it"
                )));
            }
            if installed > version && !force {
                return Err(UpdateError::Install(format!(
                    "{identity} is older than the active {current}; use rollback or pass force"
                )));
            }
        }

        let verification = release.verify_artifact(archive)?;
        if !verification.is_valid() {
            return Err(UpdateError::Install(format!(
                "artifact does not match the signed entry: {} bytes vs {}, sha256 {}… vs {}…",
                verification.bytes,
                verification.expected_bytes,
                first_bytes(&verification.sha256),
                first_bytes(&verification.expected_sha256),
            )));
        }

        let versions = self.root.join("versions");
        let destination = versions.join(&identity);
        if destination.exists() && !force {
            return Err(UpdateError::Install(format!(
                "{} already exists; pass force to replace it",
                destination.display()
            )));
        }

        fs::create_dir_all(&versions)?;
        let staging = versions.join(format!(".staging-{identity}-{}", std::process::id()));
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        if let Err(error) = self.place(archive, &staging, &destination) {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }

        let snapshot = self.history.clone();
        let prior_current = self.history.current.clone();
        let reinstalled = prior_current.as_deref() == Some(identity.as_str());
        if !reinstalled {
            self.history.previous = prior_current.clone();
        }
        self.history.current = Some(identity.clone());
        self.history.events.push(InstallEvent {
            kind: InstallEventKind::Install,
            version: identity.clone(),
            previous: prior_current,
            at: now(),
            sha256: Some(release.sha256.to_ascii_lowercase()),
            bytes: Some(release.bytes),
            channel: Some(release.channel),
        });

        if let Err(error) = self.save() {
            self.history = snapshot;
            return Err(error);
        }
        self.refresh_launcher(&identity)?;

        Ok(InstallOutcome {
            version: identity,
            directory: destination,
            previous: self.history.previous.clone(),
            binary: self.current_binary()?,
            reinstalled,
        })
    }

    /// Activate the previous version again.
    ///
    /// # Errors
    /// Fails when there is no previous version, its directory is gone, or the
    /// history file cannot be written.
    pub fn rollback(&mut self) -> Result<InstallOutcome, UpdateError> {
        let Some(previous) = self.history.previous.clone() else {
            return Err(UpdateError::Install(
                "no previous version to roll back to".to_owned(),
            ));
        };
        let directory = self.root.join("versions").join(&previous);
        if !directory.join(BINARY_NAME).is_file() {
            return Err(UpdateError::Install(format!(
                "previous version {previous} is no longer on disk at {}",
                directory.display()
            )));
        }

        let snapshot = self.history.clone();
        let current = self.history.current.clone();
        self.history.current = Some(previous.clone());
        self.history.previous = current.clone();
        self.history.events.push(InstallEvent {
            kind: InstallEventKind::Rollback,
            version: previous.clone(),
            previous: current,
            at: now(),
            sha256: None,
            bytes: None,
            channel: None,
        });

        if let Err(error) = self.save() {
            self.history = snapshot;
            return Err(error);
        }
        self.refresh_launcher(&previous)?;

        Ok(InstallOutcome {
            version: previous,
            directory,
            previous: self.history.previous.clone(),
            binary: self.current_binary()?,
            reinstalled: false,
        })
    }

    /// Extract into `staging`, check the binary, then move it into place.
    fn place(&self, archive: &Path, staging: &Path, destination: &Path) -> Result<(), UpdateError> {
        extract_tar_gz(archive, staging)?;
        let binary = staging.join(BINARY_NAME);
        if !binary.is_file() {
            return Err(UpdateError::Archive(format!(
                "the archive has no '{BINARY_NAME}' file at its root"
            )));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
        }
        if destination.exists() {
            fs::remove_dir_all(destination)?;
        }
        fs::rename(staging, destination)?;
        Ok(())
    }

    fn save(&self) -> Result<(), UpdateError> {
        let path = self.history_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let bytes = serde_json::to_vec_pretty(&self.history)
            .map_err(|error| UpdateError::Install(format!("cannot serialize history: {error}")))?;
        fs::write(&temp, bytes)?;
        fs::rename(&temp, &path)?;
        Ok(())
    }

    #[cfg(unix)]
    fn refresh_launcher(&self, version: &str) -> Result<(), UpdateError> {
        use std::os::unix::fs::symlink;

        let bin = self.root.join("bin");
        fs::create_dir_all(&bin)?;
        let link = bin.join(BINARY_NAME);
        let target = Path::new("..")
            .join("versions")
            .join(version)
            .join(BINARY_NAME);
        let temp = bin.join(format!(".{BINARY_NAME}.{}.tmp", std::process::id()));
        let _ = fs::remove_file(&temp);
        symlink(target, &temp)?;
        fs::rename(&temp, &link)?;
        Ok(())
    }

    #[cfg(not(unix))]
    fn refresh_launcher(&self, _version: &str) -> Result<(), UpdateError> {
        // Directory junctions need elevation on Windows and the active version
        // is recorded in install.json, so no launcher is created there.
        Ok(())
    }
}

/// Refuse a destination path that passes through an existing symlink.
///
/// The archive itself cannot contain links — those are rejected entry by entry —
/// but a *pre-existing* symlink in the destination directory can redirect a
/// `File::create`/`create_dir_all` outside the install root. Checking every
/// component that already exists on disk closes that write-through: a component
/// that exists and is a symlink is refused, and one that does not exist yet is
/// created as a real directory by the walk that follows.
fn reject_symlinked_path(target: &Path) -> Result<(), UpdateError> {
    // The target itself, then every component above it. A component that does
    // not exist yet cannot be a symlink, so only what is already on disk is
    // judged, and the walk that follows creates real directories.
    let mut cursor = Some(target);
    while let Some(component) = cursor {
        if fs::symlink_metadata(component)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(UpdateError::Archive(format!(
                "destination '{}' passes through the symlink '{}'; refusing to write outside the install root",
                target.display(),
                component.display()
            )));
        }
        cursor = component.parent();
    }
    Ok(())
}

fn first_bytes(hex: &str) -> &str {
    &hex[..hex.len().min(12)]
}

/// Extract a gzipped tar into `dest`, refusing unsafe entries.
///
/// Returns the number of bytes written. Existing files are overwritten.
///
/// # Errors
/// Fails when the archive cannot be read, contains an entry that is not a
/// plain relative file or directory, expands beyond [`EXTRACT_LIMIT`] bytes,
/// or contains more than [`MAX_ENTRIES`] entries.
pub fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<u64, UpdateError> {
    extract_tar_gz_capped(archive, dest, EXTRACT_LIMIT)
}

/// [`extract_tar_gz`] with an explicit expansion limit, for tests and for
/// callers with a known small payload.
///
/// # Errors
/// As [`extract_tar_gz`].
pub fn extract_tar_gz_capped(archive: &Path, dest: &Path, limit: u64) -> Result<u64, UpdateError> {
    let file = fs::File::open(archive)?;
    let mut tar = tar::Archive::new(GzDecoder::new(file));
    fs::create_dir_all(dest)?;

    let mut total = 0u64;
    let mut count = 0usize;
    for entry in tar.entries().map_err(archive_error)? {
        let mut entry = entry.map_err(archive_error)?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(UpdateError::Archive(format!(
                "the archive has more than {MAX_ENTRIES} entries"
            )));
        }

        let path = entry.path().map_err(archive_error)?.into_owned();
        if path.as_os_str().is_empty() || !is_plain_relative(&path) {
            return Err(UpdateError::Archive(format!(
                "entry '{}' is not a plain relative path",
                path.display()
            )));
        }

        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(dest.join(&path))?;
            continue;
        }
        if !kind.is_file() {
            return Err(UpdateError::Archive(format!(
                "entry '{}' is not a regular file; links and devices are refused",
                path.display()
            )));
        }

        let target = dest.join(&path);
        reject_symlinked_path(&target)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&target)?;
        let remaining = limit.saturating_sub(total);
        let written = std::io::copy(&mut (&mut entry).take(remaining + 1), &mut out)
            .map_err(archive_error)?;
        if written > remaining {
            return Err(UpdateError::Archive(format!(
                "the archive expands beyond the {limit} byte limit"
            )));
        }
        total += written;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = entry.header().mode().unwrap_or(0o644) & 0o777;
            fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
        }
    }
    Ok(total)
}

fn archive_error(error: std::io::Error) -> UpdateError {
    UpdateError::Archive(format!("cannot read the release archive: {error}"))
}

fn is_plain_relative(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// One tar entry: path, type flag, payload, link target.
    type Entry<'a> = (&'a str, u8, &'a [u8], &'a str);

    /// Build a tar header by hand. The tar crate refuses to write traversal
    /// or link entries through its builder, and the extractor must be tested
    /// against archives produced by other tools anyway.
    fn header(name: &str, kind: u8, size: u64, linkname: &str) -> [u8; 512] {
        let mut block = [0u8; 512];
        block[..name.len()].copy_from_slice(name.as_bytes());
        block[100..108].copy_from_slice(b"0000644\0");
        block[108..116].copy_from_slice(b"0000000\0");
        block[116..124].copy_from_slice(b"0000000\0");
        block[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
        block[136..148].copy_from_slice(b"00000000000\0");
        block[156] = kind;
        if !linkname.is_empty() {
            block[157..157 + linkname.len()].copy_from_slice(linkname.as_bytes());
        }
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        block[148..156].copy_from_slice(b"        ");
        let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        block
    }

    fn archive(entries: &[Entry<'_>]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, kind, payload, linkname) in entries {
            tar.extend_from_slice(&header(name, *kind, payload.len() as u64, linkname));
            tar.extend_from_slice(payload);
            let padding = (512 - payload.len() % 512) % 512;
            tar.extend(std::iter::repeat_n(0u8, padding));
        }
        tar.extend(std::iter::repeat_n(0u8, 1024));

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &tar).expect("gzip");
        encoder.finish().expect("gzip finish")
    }

    fn release_for(version: &str, artifact: &[u8]) -> Release {
        let mut hasher = Sha256::new();
        hasher.update(artifact);
        Release {
            version: version.to_owned(),
            channel: Channel::Stable,
            platform: "linux-aarch64".to_owned(),
            url: "https://updates.example/devicelab.tar.gz".to_owned(),
            bytes: artifact.len() as u64,
            sha256: crate::encode_hex(&hasher.finalize()),
            published: "2026-12-08".to_owned(),
            minimum_from: None,
            notes: String::new(),
        }
    }

    struct Fixture {
        dir: tempfile::TempDir,
        installer: Installer,
        archive: PathBuf,
    }

    fn fixture(version: &str, binary: &[u8]) -> (Fixture, Release) {
        let dir = tempfile::tempdir().expect("temp dir");
        let bytes = archive(&[
            ("devicelab", b'0', binary, ""),
            ("share/readme.txt", b'0', b"release notes", ""),
        ]);
        let archive = dir.path().join("artifact.tar.gz");
        fs::write(&archive, &bytes).expect("write archive");
        let release = release_for(version, &bytes);
        let installer = Installer::open(dir.path().join("root")).expect("open installer");
        (
            Fixture {
                dir,
                installer,
                archive,
            },
            release,
        )
    }

    #[test]
    fn a_release_is_extracted_and_activated() {
        let (mut fixture, release) = fixture("0.3.0", b"#!/bin/sh\necho ok\n");
        let outcome = fixture
            .installer
            .install(&release, &fixture.archive, false)
            .expect("install");

        assert_eq!(outcome.version, "0.3.0");
        assert_eq!(outcome.previous, None);
        assert!(!outcome.reinstalled);
        assert!(outcome.binary.is_file());
        assert_eq!(
            fs::read(&outcome.binary).expect("read binary"),
            b"#!/bin/sh\necho ok\n"
        );
        assert!(outcome.directory.join("share/readme.txt").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&outcome.binary)
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
            let link = fixture.installer.root().join("bin").join(BINARY_NAME);
            assert_eq!(
                fs::read_link(&link).expect("link"),
                Path::new("../versions/0.3.0/devicelab")
            );
        }

        let history = fixture.installer.history();
        assert_eq!(history.current.as_deref(), Some("0.3.0"));
        assert_eq!(history.previous, None);
        assert_eq!(history.events.len(), 1);
        assert_eq!(history.events[0].kind, InstallEventKind::Install);

        let reopened = Installer::open(fixture.installer.root()).expect("reopen");
        assert_eq!(reopened.history().current.as_deref(), Some("0.3.0"));
        assert_eq!(
            reopened.current_version().expect("current").to_string(),
            "0.3.0"
        );
    }

    #[test]
    fn a_second_version_keeps_the_first_for_rollback() {
        let (mut fixture, first) = fixture("0.3.0", b"old binary");
        fixture
            .installer
            .install(&first, &fixture.archive, false)
            .expect("install first");

        let second_bytes = archive(&[("devicelab", b'0', b"new binary", "")]);
        let second_archive = fixture.dir.path().join("second.tar.gz");
        fs::write(&second_archive, &second_bytes).expect("write second");
        let second = release_for("0.4.0", &second_bytes);
        let installed = fixture
            .installer
            .install(&second, &second_archive, false)
            .expect("install second");
        assert_eq!(installed.previous.as_deref(), Some("0.3.0"));
        assert_eq!(fs::read(&installed.binary).expect("binary"), b"new binary");

        let rolled = fixture.installer.rollback().expect("rollback");
        assert_eq!(rolled.version, "0.3.0");
        assert_eq!(rolled.previous.as_deref(), Some("0.4.0"));
        assert_eq!(fs::read(&rolled.binary).expect("binary"), b"old binary");

        let history = fixture.installer.history();
        assert_eq!(history.current.as_deref(), Some("0.3.0"));
        assert_eq!(history.previous.as_deref(), Some("0.4.0"));
        assert_eq!(history.events.len(), 3);
        assert_eq!(history.events[2].kind, InstallEventKind::Rollback);
        assert_eq!(history.events[2].previous.as_deref(), Some("0.4.0"));
    }

    #[test]
    fn a_rollback_without_a_previous_version_is_refused() {
        let (mut fixture, _) = fixture("0.3.0", b"binary");
        let error = fixture.installer.rollback().expect_err("rollback");
        assert!(matches!(error, UpdateError::Install(_)));
    }

    #[test]
    fn a_traversal_entry_is_refused_before_anything_is_written_outside() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bytes = archive(&[("../evil", b'0', b"pwned", "")]);
        let archive_path = dir.path().join("evil.tar.gz");
        fs::write(&archive_path, &bytes).expect("write");
        let dest = dir.path().join("out");
        let error = extract_tar_gz(&archive_path, &dest).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Archive(_)));
        assert!(!dir.path().join("evil").exists());

        let installer_root = dir.path().join("root");
        let mut installer = Installer::open(&installer_root).expect("open");
        let release = release_for("0.3.0", &bytes);
        let error = installer
            .install(&release, &archive_path, false)
            .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Archive(_)));
        assert_eq!(installer.history().current, None);
        let versions = installer_root.join("versions");
        let leftovers: Vec<_> = fs::read_dir(&versions)
            .expect("versions dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert!(leftovers.is_empty(), "staging left behind: {leftovers:?}");
    }

    #[test]
    fn an_absolute_path_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bytes = archive(&[("/etc/devicelab-evil", b'0', b"x", "")]);
        let archive_path = dir.path().join("absolute.tar.gz");
        fs::write(&archive_path, &bytes).expect("write");
        let error =
            extract_tar_gz(&archive_path, &dir.path().join("out")).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Archive(_)));
        assert!(!Path::new("/etc/devicelab-evil").exists());
    }

    #[test]
    fn links_and_devices_are_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        for (kind, name) in [
            (b'2', "a-symlink"),
            (b'1', "a-hardlink"),
            (b'3', "a-device"),
        ] {
            let bytes = archive(&[(name, kind, b"", "/etc/passwd")]);
            let archive_path = dir.path().join(format!("{name}.tar.gz"));
            fs::write(&archive_path, &bytes).expect("write");
            let error =
                extract_tar_gz(&archive_path, &dir.path().join(name)).expect_err("must refuse");
            assert!(
                matches!(error, UpdateError::Archive(_)),
                "{name} was accepted"
            );
        }
    }

    #[test]
    fn an_archive_without_the_binary_is_refused() {
        let (mut fixture, release) = {
            let dir = tempfile::tempdir().expect("temp dir");
            let bytes = archive(&[("share/readme.txt", b'0', b"no binary", "")]);
            let archive = dir.path().join("artifact.tar.gz");
            fs::write(&archive, &bytes).expect("write");
            let release = release_for("0.3.0", &bytes);
            let installer = Installer::open(dir.path().join("root")).expect("open");
            (
                Fixture {
                    dir,
                    installer,
                    archive,
                },
                release,
            )
        };
        let error = fixture
            .installer
            .install(&release, &fixture.archive, false)
            .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Archive(_)));
        assert_eq!(fixture.installer.history().current, None);
    }

    #[test]
    fn a_tampered_artifact_is_refused() {
        let (mut fixture, release) = fixture("0.3.0", b"binary");
        let mut bytes = fs::read(&fixture.archive).expect("read");
        bytes[0] ^= 0x01;
        fs::write(&fixture.archive, &bytes).expect("write");
        let error = fixture
            .installer
            .install(&release, &fixture.archive, false)
            .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Install(_)));
        assert_eq!(fixture.installer.history().current, None);
    }

    #[test]
    fn a_downgrade_needs_force() {
        let (mut fixture, older) = fixture("0.3.0", b"old");
        let newer_bytes = archive(&[("devicelab", b'0', b"new", "")]);
        let newer_archive = fixture.dir.path().join("newer.tar.gz");
        fs::write(&newer_archive, &newer_bytes).expect("write");
        let newer = release_for("0.4.0", &newer_bytes);
        fixture
            .installer
            .install(&newer, &newer_archive, false)
            .expect("install newer");

        let error = fixture
            .installer
            .install(&older, &fixture.archive, false)
            .expect_err("downgrade must be refused");
        assert!(matches!(error, UpdateError::Install(_)));
        assert_eq!(
            fixture.installer.history().current.as_deref(),
            Some("0.4.0")
        );

        let forced = fixture
            .installer
            .install(&older, &fixture.archive, true)
            .expect("forced downgrade");
        assert_eq!(forced.version, "0.3.0");
        assert_eq!(forced.previous.as_deref(), Some("0.4.0"));
    }

    #[test]
    fn reinstalling_the_active_version_needs_force() {
        let (mut fixture, release) = fixture("0.3.0", b"binary");
        fixture
            .installer
            .install(&release, &fixture.archive, false)
            .expect("install");
        let error = fixture
            .installer
            .install(&release, &fixture.archive, false)
            .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Install(_)));

        let forced = fixture
            .installer
            .install(&release, &fixture.archive, true)
            .expect("reinstall");
        assert!(forced.reinstalled);
        assert_eq!(fixture.installer.history().events.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_preexisting_symlink_cannot_redirect_an_extracted_file() {
        // An attacker with write access to the versions directory would place a
        // symlink and let the extractor write through it. Refuse the whole
        // archive instead of following the link.
        let dir = tempfile::tempdir().expect("temp dir");
        let dest = dir.path().join("out");
        fs::create_dir_all(&dest).expect("dest");
        let outside = dir.path().join("outside.txt");
        fs::write(&outside, b"original").expect("seed");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dest.join("devicelab")).expect("symlink");

        let bytes = archive(&[("devicelab", b'0', b"payload", "")]);
        let archive_path = dir.path().join("a.tar.gz");
        fs::write(&archive_path, &bytes).expect("write");

        let result = extract_tar_gz_capped(&archive_path, &dest, EXTRACT_LIMIT);
        assert!(
            result.is_err(),
            "extraction must refuse a symlinked destination"
        );
        assert_eq!(
            fs::read(&outside).expect("outside"),
            b"original",
            "the symlink target must not be written through"
        );
    }

    #[test]
    fn the_expansion_limit_is_enforced() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bytes = archive(&[("devicelab", b'0', b"0123456789", "")]);
        let archive_path = dir.path().join("big.tar.gz");
        fs::write(&archive_path, &bytes).expect("write");
        let error = extract_tar_gz_capped(&archive_path, &dir.path().join("out"), 4)
            .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Archive(_)));
    }

    #[test]
    fn a_foreign_or_unsafe_history_file_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().join("root");
        fs::create_dir_all(&root).expect("root");
        fs::write(
            root.join(HISTORY_FILE),
            r#"{"schema":2,"current":null,"previous":null,"events":[]}"#,
        )
        .expect("write");
        assert!(Installer::open(&root).is_err());

        fs::write(
            root.join(HISTORY_FILE),
            r#"{"schema":1,"current":"../../etc","previous":null,"events":[]}"#,
        )
        .expect("write");
        assert!(Installer::open(&root).is_err());
    }
}
