//! Transfer of a signed release artifact.
//!
//! The transport, resume and verification rules live in
//! `devicelab-downloader`, the same crate the model manager uses. This module
//! only adapts a [`Release`] to that interface and translates its errors, so
//! an update artifact and a model file are checked by identical code.

use std::path::{Path, PathBuf};

use crate::{Release, UpdateError};

/// A release artifact that passed its pinned length and hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedArtifact {
    /// Verified file on disk.
    pub path: PathBuf,
    /// Byte length, equal to the signed entry.
    pub bytes: u64,
    /// SHA-256, equal to the signed entry.
    pub sha256: String,
    /// Bytes that were already present when the transfer started.
    pub resumed_from: u64,
    /// False when a valid file already existed and was reused.
    pub downloaded: bool,
}

impl StagedArtifact {
    /// True when this transfer continued an interrupted download.
    #[must_use]
    pub const fn is_resumed(&self) -> bool {
        self.resumed_from > 0
    }
}

/// Download `release` to `destination` and verify it.
///
/// A `.part` file left by an interrupted run is resumed with a range request.
/// An existing file that already matches the signed length and hash is
/// returned untouched. A file that fails verification is removed, so a later
/// attempt cannot install corrupt bytes.
///
/// # Errors
/// Fails on transport or HTTP errors, when the signed entry is malformed, when
/// an existing file conflicts, or when the finished file does not match the
/// signed length or hash.
pub async fn download_release<F>(
    client: &reqwest::Client,
    release: &Release,
    destination: &Path,
    force: bool,
    mut on_progress: F,
) -> Result<StagedArtifact, UpdateError>
where
    F: FnMut(devicelab_downloader::Progress),
{
    let outcome = devicelab_downloader::fetch(
        client,
        devicelab_downloader::Request {
            url: &release.url,
            sha256: &release.sha256,
            bytes: release.bytes,
        },
        destination,
        force,
        &mut on_progress,
    )
    .await
    .map_err(|error| UpdateError::Download(error.to_string()))?;

    Ok(StagedArtifact {
        path: outcome.path,
        bytes: outcome.bytes,
        sha256: outcome.sha256,
        resumed_from: outcome.resumed_from,
        downloaded: outcome.downloaded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Channel;
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn release_for(url: &str, body: &[u8]) -> Release {
        let mut hasher = Sha256::new();
        hasher.update(body);
        Release {
            version: "0.3.0".to_owned(),
            channel: Channel::Stable,
            platform: "linux-aarch64".to_owned(),
            url: url.to_owned(),
            bytes: body.len() as u64,
            sha256: crate::encode_hex(&hasher.finalize()),
            published: "2026-12-08".to_owned(),
            minimum_from: None,
            notes: String::new(),
        }
    }

    /// One-shot HTTP server; `handler` writes the response it wants.
    async fn serve_once<F>(handler: F) -> String
    where
        F: FnOnce(
                String,
                tokio::net::TcpStream,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
            + Send
            + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buffer = vec![0u8; 8192];
            let read = socket.read(&mut buffer).await.expect("read");
            let head = String::from_utf8_lossy(&buffer[..read]).to_string();
            handler(head, socket).await;
        });
        format!("http://{addr}/devicelab.tar.gz")
    }

    #[tokio::test]
    async fn an_interrupted_transfer_is_resumed_from_the_part_file() {
        let body: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let prefix = 250usize;
        let dir = tempfile::tempdir().expect("temp");
        let destination = dir.path().join("devicelab.tar.gz");
        std::fs::write(dir.path().join("devicelab.tar.gz.part"), &body[..prefix]).expect("part");

        let tail = body[prefix..].to_vec();
        let total = body.len();
        let url = serve_once(move |head, mut socket| {
            Box::pin(async move {
                let head = head.to_ascii_lowercase();
                assert!(
                    head.contains(&format!("range: bytes={prefix}-")),
                    "expected a range request, got: {head}"
                );
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\
                     Content-Range: bytes {prefix}-{}/{total}\r\nConnection: close\r\n\r\n",
                    tail.len(),
                    total - 1
                );
                socket.write_all(header.as_bytes()).await.expect("head");
                socket.write_all(&tail).await.expect("body");
            })
        })
        .await;

        let release = release_for(&url, &body);
        let mut progress = Vec::new();
        let artifact = download_release(
            &reqwest::Client::new(),
            &release,
            &destination,
            false,
            |update| progress.push(update),
        )
        .await
        .expect("download");

        assert!(artifact.is_resumed());
        assert_eq!(artifact.resumed_from, prefix as u64);
        assert!(artifact.downloaded);
        assert_eq!(artifact.bytes, total as u64);
        assert_eq!(artifact.sha256, release.sha256);
        assert_eq!(std::fs::read(&artifact.path).expect("read"), body);
        assert_eq!(progress.last().expect("progress").total, total as u64);
    }

    #[tokio::test]
    async fn a_payload_that_fails_verification_is_removed() {
        let pinned = b"the real release".to_vec();
        let served = b"a substituted release".to_vec();
        let dir = tempfile::tempdir().expect("temp");
        let destination = dir.path().join("devicelab.tar.gz");

        let body = served.clone();
        let url = serve_once(move |_, mut socket| {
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

        // Pin the artifact to different bytes than the server sends.
        let release = release_for(&url, &pinned);
        let error = download_release(
            &reqwest::Client::new(),
            &release,
            &destination,
            false,
            |_| {},
        )
        .await
        .expect_err("must refuse");
        assert!(matches!(error, UpdateError::Download(_)));
        assert!(!destination.exists());
        assert!(!dir.path().join("devicelab.tar.gz.part").exists());
    }

    #[tokio::test]
    async fn a_matching_existing_file_is_not_downloaded_again() {
        let body = b"already here".to_vec();
        let dir = tempfile::tempdir().expect("temp");
        let destination = dir.path().join("devicelab.tar.gz");
        std::fs::write(&destination, &body).expect("write");

        let release = release_for("https://updates.example/never-used.tar.gz", &body);
        let artifact = download_release(
            &reqwest::Client::new(),
            &release,
            &destination,
            false,
            |_| {},
        )
        .await
        .expect("reuse");
        assert!(!artifact.downloaded);
        assert_eq!(artifact.bytes, body.len() as u64);
        assert_eq!(std::fs::read(&artifact.path).expect("read"), body);
    }
}
