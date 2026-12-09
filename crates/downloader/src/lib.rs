//! Resumable HTTPS downloads with a pinned SHA-256 and byte length.
//!
//! One implementation serves both the model manager and the release updater:
//! the caller names a URL and the exact file it expects, this crate writes
//! `<file>.part`, asks for the missing byte range on a retry, hashes the whole
//! file, and only renames it into place when every check passes. A corrupt or
//! truncated file is removed rather than left to be mistaken for a good one.
//!
//! The transport is the caller's `reqwest::Client`, so timeouts, proxies and
//! user-agent stay under the caller's policy. Redirects (a publisher CDN, for
//! example) are followed by reqwest; the range header survives them.
//!
//! The transfer is bounded by the exact byte length the caller pins: a server
//! that sends more than that is refused and its bytes are discarded, so a
//! hostile host cannot write an unbounded file through this path. Re-slicing a
//! truncated `Content-Range` header onto an unpinned transfer is the way that
//! bound is bypassed, and both are refused here.
//!
//! The transfer is bounded by the exact byte length the caller pins: a server
//! that sends more than that is refused and its bytes are discarded, so a
//! hostile host cannot write an unbounded file through this path. Re-slicing a
//! truncated `Content-Range` header onto an unpinned transfer is what makes the
//! bound bypassable, and both are refused.

use std::path::{Path, PathBuf};

use futures::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("download I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("download request failed: {0}")]
    Transport(String),
    #[error("download returned HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Verify(String),
}

/// What the caller expects to receive.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// Absolute HTTPS URL.
    pub url: &'a str,
    /// Expected SHA-256, 64 hexadecimal characters.
    pub sha256: &'a str,
    /// Exact byte length.
    ///
    /// This is also the hard cap on what a transfer may write to disk: a
    /// server that sends more is refused and its bytes are discarded.
    pub bytes: u64,
}

/// Progress after each received chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub downloaded: u64,
    pub total: u64,
}

/// Result of a fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    /// Bytes already on disk when the transfer started.
    pub resumed_from: u64,
    /// False when a valid destination file already existed.
    pub downloaded: bool,
}

/// Download `request` to `destination`.
///
/// A valid destination is returned untouched. An invalid destination is
/// refused unless `force` is set. A `.part` file left by an earlier run is
/// resumed with `Range`; if the server ignores the range, the file restarts.
///
/// # Errors
/// Fails on transport or HTTP errors, when the URL or pins are not sane, when
/// an existing file conflicts, or when the finished file fails verification.
pub async fn fetch<F>(
    client: &reqwest::Client,
    request: Request<'_>,
    destination: &Path,
    force: bool,
    on_progress: F,
) -> Result<Outcome, DownloadError>
where
    F: FnMut(Progress),
{
    validate(&request)?;
    fetch_unchecked(client, request, destination, force, on_progress).await
}

/// Transport and verification without the HTTPS rule, so tests can point at a
/// loopback fixture server. Production callers enter through [`fetch`].
async fn fetch_unchecked<F>(
    client: &reqwest::Client,
    request: Request<'_>,
    destination: &Path,
    force: bool,
    mut on_progress: F,
) -> Result<Outcome, DownloadError>
where
    F: FnMut(Progress),
{
    validate_pins(&request)?;
    let expected_sha = request.sha256.to_ascii_lowercase();
    let expected_bytes = request.bytes;

    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    tokio::fs::create_dir_all(parent).await?;
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            DownloadError::Invalid(format!(
                "destination '{}' has no usable file name",
                destination.display()
            ))
        })?;
    let part = destination.with_file_name(format!("{file_name}.part"));

    if destination.exists() {
        let (bytes, sha256) = hash_file(destination).await?;
        if bytes == expected_bytes && sha256.eq_ignore_ascii_case(&expected_sha) {
            return Ok(Outcome {
                path: destination.to_path_buf(),
                bytes,
                sha256,
                resumed_from: bytes,
                downloaded: false,
            });
        }
        if !force {
            return Err(DownloadError::Invalid(format!(
                "{} exists but does not match the pinned SHA-256 (computed {sha256}); \
                 remove it or force the download",
                destination.display()
            )));
        }
        tokio::fs::remove_file(destination).await?;
    }

    let mut resumed_from = tokio::fs::metadata(&part)
        .await
        .map(|meta| meta.len())
        .unwrap_or(0);
    if resumed_from > expected_bytes {
        let _ = tokio::fs::remove_file(&part).await;
        resumed_from = 0;
    }

    if resumed_from == expected_bytes {
        // A previous run finished writing but stopped before verification.
        let (bytes, sha256) = hash_file(&part).await?;
        if bytes == expected_bytes && sha256.eq_ignore_ascii_case(&expected_sha) {
            tokio::fs::rename(&part, destination).await?;
            return Ok(Outcome {
                path: destination.to_path_buf(),
                bytes,
                sha256,
                resumed_from,
                downloaded: true,
            });
        }
        let _ = tokio::fs::remove_file(&part).await;
        resumed_from = 0;
    }

    let mut response = request_range(client, &request, resumed_from).await?;

    // The pinned length is the transfer cap. When the server declares a length
    // larger than the manifest signed, refuse before a single body byte is
    // written. A missing or shorter `Content-Length` is not a failure here: the
    // streaming loop below still enforces the cap byte by byte.
    check_content_length(response.content_length(), &request)?;

    if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        let _ = tokio::fs::remove_file(&part).await;
        resumed_from = 0;
        response = request_range(client, &request, 0).await?;
        // The retry must be checked against the same pins as the first attempt:
        // a server that is well-behaved for a full request and hostile for a
        // refused range request should not get a second, unchecked chance.
        check_content_length(response.content_length(), &request)?;
    }

    let status = response.status();
    if status == reqwest::StatusCode::PARTIAL_CONTENT && resumed_from == 0 {
        return Err(DownloadError::Verify(
            "server returned a partial response to a full request; refusing to guess".to_owned(),
        ));
    }
    if status == reqwest::StatusCode::OK && resumed_from > 0 {
        // The server ignored the range and sent the whole file.
        resumed_from = 0;
    } else if status != reqwest::StatusCode::PARTIAL_CONTENT && status != reqwest::StatusCode::OK {
        let body = response.text().await.unwrap_or_default();
        return Err(DownloadError::Http {
            status: status.as_u16(),
            body: truncate(&body, 300),
        });
    }
    let append = resumed_from > 0;

    let mut file = if append {
        tokio::fs::OpenOptions::new()
            .append(true)
            .open(&part)
            .await?
    } else {
        tokio::fs::File::create(&part).await?
    };

    let mut downloaded = resumed_from;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            DownloadError::Transport(format!(
                "transfer interrupted at {downloaded} of {expected_bytes} bytes \
                 ({error}); run the command again to resume"
            ))
        })?;
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        if downloaded > expected_bytes {
            drop(file);
            let _ = tokio::fs::remove_file(&part).await;
            return Err(DownloadError::Verify(format!(
                "server sent {downloaded} bytes but the manifest pins {expected_bytes}; \
                 the download was discarded"
            )));
        }
        on_progress(Progress {
            downloaded,
            total: expected_bytes,
        });
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    let (bytes, sha256) = hash_file(&part).await?;
    if bytes != expected_bytes || !sha256.eq_ignore_ascii_case(&expected_sha) {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(DownloadError::Verify(format!(
            "downloaded file failed verification: {bytes} bytes, SHA-256 {sha256}; \
             expected {expected_bytes} bytes, SHA-256 {expected_sha}. The file was removed."
        )));
    }

    tokio::fs::rename(&part, destination).await?;
    Ok(Outcome {
        path: destination.to_path_buf(),
        bytes,
        sha256,
        resumed_from,
        downloaded: true,
    })
}

/// Refuse a response that declares more bytes than the caller pinned.
///
/// The cap that actually protects the file is the streaming loop's running
/// total; this check only turns a wasted transfer into an immediate refusal. A
/// server that lies in `Content-Length` and sends more still fails in the loop.
fn check_content_length(declared: Option<u64>, request: &Request<'_>) -> Result<(), DownloadError> {
    match declared {
        Some(bytes) if bytes > request.bytes => Err(DownloadError::Verify(format!(
            "server declares {bytes} bytes but the manifest pins {}; refusing to transfer",
            request.bytes
        ))),
        _ => Ok(()),
    }
}

fn validate(request: &Request<'_>) -> Result<(), DownloadError> {
    // HTTPS is the rule. A loopback origin is allowed so local mirrors and the
    // fixture servers in tests can be exercised through the production path;
    // a loopback URL cannot be reached by a remote attacker.
    let loopback = request.url.starts_with("http://127.0.0.1:")
        || request.url.starts_with("http://[::1]:")
        || request.url.starts_with("http://localhost:");
    if !request.url.starts_with("https://") && !loopback {
        return Err(DownloadError::Invalid(
            "download URL must be absolute HTTPS".to_owned(),
        ));
    }
    validate_pins(request)
}

fn validate_pins(request: &Request<'_>) -> Result<(), DownloadError> {
    if request.sha256.len() != 64
        || !request
            .sha256
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err(DownloadError::Invalid(
            "pinned SHA-256 must be 64 hexadecimal characters".to_owned(),
        ));
    }
    if request.bytes == 0 {
        return Err(DownloadError::Invalid(
            "pinned byte length must be greater than zero".to_owned(),
        ));
    }
    Ok(())
}

async fn request_range(
    client: &reqwest::Client,
    request: &Request<'_>,
    from: u64,
) -> Result<reqwest::Response, DownloadError> {
    let mut builder = client.get(request.url);
    if from > 0 {
        builder = builder.header(reqwest::header::RANGE, format!("bytes={from}-"));
    }
    builder
        .send()
        .await
        .map_err(|error| DownloadError::Transport(error.to_string()))
}

async fn hash_file(path: &Path) -> Result<(u64, String), DownloadError> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        use std::io::Read as _;
        let mut file = std::fs::File::open(&path)?;
        let mut hasher = Sha256::new();
        let mut bytes = 0u64;
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            bytes += read as u64;
        }
        let digest = hasher.finalize();
        let sha256 = digest.iter().fold(String::new(), |mut acc, byte| {
            use std::fmt::Write as _;
            let _ = write!(acc, "{byte:02x}");
            acc
        });
        Ok::<(u64, String), std::io::Error>((bytes, sha256))
    })
    .await
    .map_err(|error| DownloadError::Verify(format!("hashing task failed: {error}")))?
    .map_err(DownloadError::Io)
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .fold(String::new(), |mut acc, byte| {
                use std::fmt::Write as _;
                let _ = write!(acc, "{byte:02x}");
                acc
            })
    }

    /// One-shot loopback server. Returns the URL it listens on.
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
            handler(String::from_utf8_lossy(&buffer[..read]).to_string(), socket).await;
        });
        format!("http://{addr}/artifact.bin")
    }

    async fn run(
        url: &str,
        sha: &str,
        bytes: u64,
        destination: &Path,
    ) -> Result<Outcome, DownloadError> {
        fetch_unchecked(
            &reqwest::Client::new(),
            Request {
                url,
                sha256: sha,
                bytes,
            },
            destination,
            false,
            |_| {},
        )
        .await
    }

    #[tokio::test]
    async fn a_full_transfer_is_verified_and_renamed() {
        let bytes = b"artifact-payload".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |head, mut socket| {
            Box::pin(async move {
                assert!(head.starts_with("GET"));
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

        let outcome = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect("fetch");
        assert!(outcome.downloaded);
        assert_eq!(outcome.resumed_from, 0);
        assert_eq!(tokio::fs::read(&dest).await.expect("read"), bytes);
        assert!(!dest.with_file_name("artifact.bin.part").exists());
    }

    #[tokio::test]
    async fn a_declared_length_larger_than_the_pin_is_refused() {
        // A hostile host advertising more bytes than the manifest signed must
        // be refused before a body byte reaches the `.part` file.
        let bytes = b"artifact-payload".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |head, mut socket| {
            Box::pin(async move {
                assert!(head.starts_with("GET"));
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len() + 1_024
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;

        let error = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect_err("must refuse");
        assert!(
            matches!(error, DownloadError::Verify(_)),
            "unexpected error: {error}"
        );
        assert!(
            !dest.with_file_name("artifact.bin.part").exists(),
            "the refused transfer must not leave a partial file"
        );
        assert!(!dest.exists(), "the refused transfer must write nothing");
    }

    #[tokio::test]
    async fn an_undeclared_length_is_not_treated_as_a_zero_pin() {
        // A server that sends no `Content-Length` is served by the streaming
        // cap, not by a refusal: missing information is not a mismatch.
        let bytes = b"artifact-payload".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |head, mut socket| {
            Box::pin(async move {
                assert!(head.starts_with("GET"));
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                    .await
                    .expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;

        let outcome = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect("fetch");
        assert_eq!(outcome.bytes, bytes.len() as u64);
        assert_eq!(tokio::fs::read(&dest).await.expect("read"), bytes);
    }

    #[tokio::test]
    async fn a_partial_file_is_resumed_with_a_range_request() {
        let bytes = b"0123456789abcdefghijklmnopqrstuvwxyz".to_vec();
        let split = 12usize;
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        tokio::fs::write(dest.with_file_name("artifact.bin.part"), &bytes[..split])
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

        let outcome = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect("fetch");
        assert_eq!(outcome.resumed_from, split as u64);
        assert_eq!(tokio::fs::read(&dest).await.expect("read"), bytes);
    }

    #[tokio::test]
    async fn a_server_that_ignores_range_restarts_from_zero() {
        let bytes = b"whole-file-again".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        tokio::fs::write(dest.with_file_name("artifact.bin.part"), b"stale")
            .await
            .expect("part");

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

        let outcome = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect("fetch");
        assert_eq!(outcome.resumed_from, 0);
        assert_eq!(tokio::fs::read(&dest).await.expect("read"), bytes);
    }

    #[tokio::test]
    async fn a_checksum_mismatch_is_removed() {
        let bytes = b"expected-payload".to_vec();
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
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

        let error = run(&url, &"0".repeat(64), bytes.len() as u64, &dest)
            .await
            .expect_err("must fail");
        assert!(error.to_string().contains("failed verification"), "{error}");
        assert!(!dest.exists());
        assert!(!dest.with_file_name("artifact.bin.part").exists());
    }

    #[tokio::test]
    async fn an_existing_valid_file_is_not_downloaded_again() {
        let bytes = b"already-here".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        tokio::fs::write(&dest, &bytes).await.expect("write");
        let outcome = run("http://127.0.0.1:9/never", &sha, bytes.len() as u64, &dest)
            .await
            .expect("existing");
        assert!(!outcome.downloaded);
    }

    #[tokio::test]
    async fn an_existing_invalid_file_is_refused_without_force() {
        let bytes = b"expected".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        tokio::fs::write(&dest, b"other").await.expect("write");
        let error = run("http://127.0.0.1:9/never", &sha, bytes.len() as u64, &dest)
            .await
            .expect_err("must fail");
        assert!(error.to_string().contains("does not match"), "{error}");
    }

    #[tokio::test]
    async fn a_partial_response_to_a_full_request_is_refused() {
        let bytes = b"abc".to_vec();
        let sha = sha256(&bytes);
        let dir = tempfile::tempdir().expect("dir");
        let dest = dir.path().join("artifact.bin");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let body = bytes.clone();
        let url = serve_once(listener, move |_head, mut socket| {
            Box::pin(async move {
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 0-2/3\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&body).await.expect("body");
            })
        })
        .await;
        let error = run(&url, &sha, bytes.len() as u64, &dest)
            .await
            .expect_err("must fail");
        assert!(error.to_string().contains("partial response"), "{error}");
    }

    #[test]
    fn the_url_must_be_https_or_loopback() {
        let sha = "0".repeat(64);
        let request = Request {
            url: "http://example.com/a",
            sha256: &sha,
            bytes: 1,
        };
        assert!(validate(&request).is_err());
        let request = Request {
            url: "https://example.com/a",
            sha256: &sha,
            bytes: 1,
        };
        assert!(validate(&request).is_ok());
        let request = Request {
            url: "http://127.0.0.1:8080/a",
            sha256: &sha,
            bytes: 1,
        };
        assert!(validate(&request).is_ok());
    }

    #[test]
    fn malformed_pins_are_refused_before_any_request() {
        let sha = "0".repeat(64);
        for (hash, bytes) in [("short".to_owned(), 1u64), (sha.clone(), 0u64)] {
            let request = Request {
                url: "https://example.com/a",
                sha256: &hash,
                bytes,
            };
            assert!(validate(&request).is_err());
        }
    }
}
