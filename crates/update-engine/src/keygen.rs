//! Offline release-key generation.
//!
//! A production signing key is created once, on a machine that stays offline,
//! and the seed file never leaves it. This module only produces that file: it
//! draws 32 bytes from the operating-system CSPRNG, writes them as 64 lowercase
//! hex characters with owner-only permissions, and refuses to touch a path that
//! already exists. The seed is never logged, and the caller only receives the
//! public key and fingerprint it derives from it.
//!
//! Generation is separate from signing so the two steps can be audited
//! independently: this code has no access to a manifest, and
//! [`crate::sign_manifest`] has no access to the system RNG.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

use crate::UpdateError;

/// Length of an Ed25519 seed in bytes.
pub const SEED_LEN: usize = 32;

/// Draw a fresh signing seed from the operating-system CSPRNG.
pub fn generate_seed() -> Result<[u8; SEED_LEN], UpdateError> {
    let mut seed = [0u8; SEED_LEN];
    getrandom::fill(&mut seed)
        .map_err(|error| UpdateError::Io(std::io::Error::other(error.to_string())))?;
    Ok(seed)
}

/// Write a seed file as 64 lowercase hex characters followed by a newline.
///
/// `create_new` makes the "never overwrite" rule atomic: if the path exists —
/// including as a symlink — the call fails and the file is left untouched. On
/// Unix the file is created with mode `0600`; the process umask can only make
/// that stricter.
pub fn write_seed_file(path: &Path, seed: &[u8; SEED_LEN]) -> Result<(), UpdateError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::AlreadyExists => UpdateError::KeyFile(format!(
            "{} already exists; refusing to overwrite a signing key",
            path.display()
        )),
        _ => UpdateError::Io(error),
    })?;
    let hex = crate::encode_hex(seed);
    file.write_all(hex.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decode_hex, public_key_for, sign_manifest, verify_manifest};

    #[test]
    fn generated_seeds_differ_and_produce_working_keys() {
        let first = generate_seed().unwrap();
        let second = generate_seed().unwrap();
        assert_ne!(first, second, "two draws must not collide");

        let message = b"{\"schema\":1}";
        let signature = sign_manifest(message, &first);
        let public = public_key_for(&first);
        assert!(verify_manifest(message, &signature, &public).is_ok());
        assert!(
            verify_manifest(message, &signature, &public_key_for(&second)).is_err(),
            "a different key must not verify"
        );
    }

    #[test]
    fn seed_file_round_trips_as_hex() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.seed");
        let seed = generate_seed().unwrap();
        write_seed_file(&path, &seed).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.trim().len(), 64);
        let parsed = decode_hex(&text, "seed").unwrap();
        assert_eq!(parsed, seed);
    }

    #[cfg(unix)]
    #[test]
    fn seed_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.seed");
        write_seed_file(&path, &generate_seed().unwrap()).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the seed must not be group- or world-readable");
    }

    #[test]
    fn refuses_to_overwrite_a_signing_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release.seed");
        std::fs::write(&path, "do-not-replace\n").unwrap();

        let error = write_seed_file(&path, &generate_seed().unwrap()).unwrap_err();
        assert!(matches!(error, UpdateError::KeyFile(_)), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "do-not-replace\n");
    }
}
