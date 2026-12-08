//! Local model catalogue, path resolution and verified downloads.
//!
//! DeviceLab never bundles model weights. The embedded manifest pins the
//! publisher URL, byte length and SHA-256 of each supported GGUF file; a
//! download is written to `<file>.part`, resumed with an HTTP range request
//! when possible, hashed in full, and only then renamed into place. A file
//! that fails verification is deleted, so a later run starts clean instead of
//! silently using corrupt weights.
//!
//! Tests use a local HTTP server and never touch the network.

use std::path::{Path, PathBuf};

use crate::{AiError, ModelEntry, ModelSource};

/// The model `ai pull` and `ai serve` use when none is named.
pub const DEFAULT_MODEL_ID: &str = "qwen2.5-1.5b-instruct-q4_k_m";

/// True when using the model requires the operator to accept terms that are
/// not Apache-2.0. The CLI prints the licence and refuses to download until
/// `--accept-license` is given.
#[must_use]
pub fn requires_license_acceptance(entry: &ModelEntry) -> bool {
    !entry.license.eq_ignore_ascii_case("Apache-2.0")
}

/// Directory that holds downloaded models.
///
/// `DEVICELAB_MODELS_DIR` wins, then the platform data directory. The path is
/// returned even when it does not exist yet; [`download_model`] creates it.
///
/// # Errors
/// Fails when no home directory is available to derive the path from.
pub fn models_dir() -> Result<PathBuf, AiError> {
    if let Some(dir) = std::env::var_os("DEVICELAB_MODELS_DIR")
        && !dir.is_empty()
    {
        return Ok(PathBuf::from(dir));
    }

    let home = || -> Result<PathBuf, AiError> {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                AiError::Directory(
                    "cannot locate a home directory; set DEVICELAB_MODELS_DIR".to_owned(),
                )
            })
    };

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA")
            && !local.is_empty()
        {
            return Ok(PathBuf::from(local).join("DeviceLab").join("models"));
        }
        return Ok(home()?
            .join("AppData")
            .join("Local")
            .join("DeviceLab")
            .join("models"));
    }

    #[cfg(target_os = "macos")]
    {
        return Ok(home()?
            .join("Library")
            .join("Application Support")
            .join("DeviceLab")
            .join("models"));
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(data) = std::env::var_os("XDG_DATA_HOME")
            && !data.is_empty()
        {
            return Ok(PathBuf::from(data).join("devicelab").join("models"));
        }
        Ok(home()?
            .join(".local")
            .join("share")
            .join("devicelab")
            .join("models"))
    }
}

/// Path a verified model file occupies.
#[must_use]
pub fn model_path(dir: &Path, entry: &ModelEntry) -> PathBuf {
    dir.join(&entry.file)
}

/// The `.part` file used while downloading.
#[must_use]
pub fn partial_path(dir: &Path, entry: &ModelEntry) -> PathBuf {
    dir.join(format!("{}.part", entry.file))
}

/// Progress of a download, reported after every received chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Result of a successful download or of finding a valid file already present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    /// Bytes already present when the download started.
    pub resumed_from: u64,
    /// False when the file was already complete and valid.
    pub downloaded: bool,
}

/// Download and verify one model.
///
/// `on_progress` is called for each streamed chunk; it should throttle its own
/// output. A partially downloaded file is kept on transport failure so the
/// next call resumes it. A completed file that fails its pinned length or hash
/// is removed and reported as an error.
///
/// # Errors
/// Fails when the entry has no pinned source, the file name is unsafe, the
/// server refuses the request, or the finished file does not match its pins.
pub async fn download_model<F>(
    client: &reqwest::Client,
    entry: &ModelEntry,
    dir: &Path,
    force: bool,
    mut on_progress: F,
) -> Result<DownloadOutcome, AiError>
where
    F: FnMut(DownloadProgress),
{
    let source = entry.source.as_ref().ok_or_else(|| {
        AiError::Manifest(format!(
            "model '{}' has no download source; install it manually and pin it",
            entry.id
        ))
    })?;
    let (expected_sha, expected_bytes) = pinned_pins(entry, source)?;
    validate_file_name(&entry.file)?;

    let destination = model_path(dir, entry);
    let outcome = devicelab_downloader::fetch(
        client,
        devicelab_downloader::Request {
            url: &source.url,
            sha256: expected_sha,
            bytes: expected_bytes,
        },
        &destination,
        force,
        |progress| {
            on_progress(DownloadProgress {
                downloaded: progress.downloaded,
                total: Some(progress.total),
            });
        },
    )
    .await
    .map_err(|error| match error {
        devicelab_downloader::DownloadError::Invalid(message) => AiError::Download(message),
        other => AiError::Download(other.to_string()),
    })?;

    Ok(DownloadOutcome {
        path: outcome.path,
        bytes: outcome.bytes,
        sha256: outcome.sha256,
        resumed_from: outcome.resumed_from,
        downloaded: outcome.downloaded,
    })
}

fn pinned_pins<'a>(
    entry: &'a ModelEntry,
    source: &'a ModelSource,
) -> Result<(&'a str, u64), AiError> {
    let entry_sha = entry.sha256.as_deref().ok_or_else(|| {
        AiError::Manifest(format!(
            "model '{}' has no pinned SHA-256; refusing an unverified download",
            entry.id
        ))
    })?;
    let entry_bytes = entry.bytes.ok_or_else(|| {
        AiError::Manifest(format!(
            "model '{}' has no pinned byte length; refusing an unverified download",
            entry.id
        ))
    })?;
    if !source.sha256.eq_ignore_ascii_case(entry_sha) || source.bytes != entry_bytes {
        return Err(AiError::Manifest(format!(
            "model '{}' source pins disagree with its own pins",
            entry.id
        )));
    }
    Ok((entry_sha, entry_bytes))
}

/// A manifest file name must stay inside the models directory.
pub(crate) fn validate_file_name(file: &str) -> Result<(), AiError> {
    let safe = !file.is_empty()
        && file.len() <= 128
        && file.ends_with(".gguf")
        && !file.starts_with('.')
        && !file.contains("..")
        && file.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        });
    if safe {
        Ok(())
    } else {
        Err(AiError::Manifest(format!(
            "model file name '{file}' is not a plain .gguf file name"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("temp dir")
    }

    fn entry_for(bytes: &[u8], with_source: bool) -> ModelEntry {
        let sha256 = {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(bytes);
            digest.iter().fold(String::new(), |mut acc, byte| {
                use std::fmt::Write as _;
                let _ = write!(acc, "{byte:02x}");
                acc
            })
        };
        ModelEntry {
            id: "test-model".to_owned(),
            file: "test-model-q4_k_m.gguf".to_owned(),
            parameters: "1B".to_owned(),
            quantization: "Q4_K_M".to_owned(),
            context_tokens: 4096,
            license: "Apache-2.0".to_owned(),
            license_url: None,
            languages: vec!["en".to_owned()],
            sha256: Some(sha256.clone()),
            bytes: Some(bytes.len() as u64),
            source: with_source.then(|| ModelSource {
                url: "http://127.0.0.1/unused".to_owned(),
                sha256,
                bytes: bytes.len() as u64,
            }),
            notes: String::new(),
        }
    }

    /// One-shot HTTP server. `handler` receives the request head and the
    /// socket, and writes whatever response the test needs.
    async fn serve_once<F>(listener: TcpListener, handler: F) -> String
    where
        F: FnOnce(
                String,
                tokio::net::TcpStream,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
            + Send
            + 'static,
    {
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0u8; 8192];
            let read = socket.read(&mut buffer).await.expect("read");
            let head = String::from_utf8_lossy(&buffer[..read]).to_string();
            handler(head, socket).await;
        });
        format!("http://{addr}/model.gguf")
    }

    async fn run_download(
        url: String,
        entry: &ModelEntry,
        dir: &Path,
    ) -> Result<DownloadOutcome, AiError> {
        let mut entry = entry.clone();
        if let Some(source) = entry.source.as_mut() {
            source.url = url;
        }
        let client = reqwest::Client::new();
        download_model(&client, &entry, dir, false, |_| {}).await
    }

    #[tokio::test]
    async fn fresh_download_is_verified_and_renamed() {
        let bytes = b"gguf-payload-for-the-downloader".to_vec();
        let entry = entry_for(&bytes, true);
        let dir = temp_dir();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |head, mut socket| {
            Box::pin(async move {
                assert!(head.starts_with("GET /model.gguf"));
                assert!(!head.to_lowercase().contains("range:"));
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;

        let outcome = run_download(url, &entry, dir.path())
            .await
            .expect("download");
        assert!(outcome.downloaded);
        assert_eq!(outcome.resumed_from, 0);
        assert_eq!(tokio::fs::read(&outcome.path).await.expect("read"), bytes);
        assert!(!partial_path(dir.path(), &entry).exists());
    }

    #[tokio::test]
    async fn resume_uses_a_range_request_and_keeps_the_prefix() {
        let bytes = b"0123456789abcdefghijklmnopqrstuvwxyz".to_vec();
        let split = 12;
        let entry = entry_for(&bytes, true);
        let dir = temp_dir();
        let part = partial_path(dir.path(), &entry);
        tokio::fs::create_dir_all(dir.path()).await.expect("dir");
        tokio::fs::write(&part, &bytes[..split])
            .await
            .expect("part");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |head, mut socket| {
            Box::pin(async move {
                assert!(
                    head.to_lowercase()
                        .contains(&format!("range: bytes={split}-")),
                    "range header missing: {head}"
                );
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {split}-{}/{}\r\nConnection: close\r\n\r\n",
                    body.len() - split,
                    body.len() - 1,
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body[split..]).await.expect("body");
            })
        })
        .await;

        let outcome = run_download(url, &entry, dir.path())
            .await
            .expect("download");
        assert_eq!(outcome.resumed_from, split as u64);
        assert_eq!(tokio::fs::read(&outcome.path).await.expect("read"), bytes);
    }

    #[tokio::test]
    async fn a_server_that_ignores_range_restarts_the_file() {
        let bytes = b"whole-file-again".to_vec();
        let entry = entry_for(&bytes, true);
        let dir = temp_dir();
        let part = partial_path(dir.path(), &entry);
        tokio::fs::create_dir_all(dir.path()).await.expect("dir");
        tokio::fs::write(&part, b"stale").await.expect("part");

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |_head, mut socket| {
            Box::pin(async move {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;

        let outcome = run_download(url, &entry, dir.path())
            .await
            .expect("download");
        assert_eq!(outcome.resumed_from, 0);
        assert_eq!(tokio::fs::read(&outcome.path).await.expect("read"), bytes);
    }

    #[tokio::test]
    async fn a_corrupt_download_is_deleted() {
        let bytes = b"expected-payload".to_vec();
        let mut entry = entry_for(&bytes, true);
        entry.sha256 = Some("0".repeat(64));
        entry.source.as_mut().expect("source").sha256 = "0".repeat(64);
        let dir = temp_dir();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = b"different-payloa".to_vec();
        let url = serve_once(listener, move |_head, mut socket| {
            Box::pin(async move {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;

        let error = run_download(url, &entry, dir.path())
            .await
            .expect_err("mismatch must fail");
        assert!(error.to_string().contains("failed verification"), "{error}");
        assert!(!partial_path(dir.path(), &entry).exists());
        assert!(!model_path(dir.path(), &entry).exists());
    }

    #[tokio::test]
    async fn an_existing_valid_file_is_not_downloaded_again() {
        let bytes = b"already-here".to_vec();
        let entry = entry_for(&bytes, true);
        let dir = temp_dir();
        tokio::fs::create_dir_all(dir.path()).await.expect("dir");
        tokio::fs::write(model_path(dir.path(), &entry), &bytes)
            .await
            .expect("write");

        let outcome = run_download("http://127.0.0.1:9/never".to_owned(), &entry, dir.path())
            .await
            .expect("existing file");
        assert!(!outcome.downloaded);
        assert_eq!(outcome.bytes, bytes.len() as u64);
    }

    #[test]
    fn file_names_cannot_escape_the_models_directory() {
        for name in [
            "../model.gguf",
            "dir/model.gguf",
            "model.gguf.exe",
            ".hidden.gguf",
        ] {
            assert!(validate_file_name(name).is_err(), "{name} was accepted");
        }
        assert!(validate_file_name("qwen2.5-1.5b-instruct-q4_k_m.gguf").is_ok());
    }

    #[test]
    fn non_apache_licences_need_explicit_acceptance() {
        let mut entry = entry_for(b"x", false);
        assert!(!requires_license_acceptance(&entry));
        entry.license = "Qwen Research License".to_owned();
        assert!(requires_license_acceptance(&entry));
    }
}
