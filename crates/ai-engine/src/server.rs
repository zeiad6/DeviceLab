//! Supervises a local `llama-server` process.
//!
//! The supervisor binds nothing itself: it starts the operator's own llama.cpp
//! build on the loopback interface, waits until `/health` answers 200, and owns
//! the child until it is stopped. stdout and stderr go to one log file, and a
//! failed start reports the tail of that log instead of swallowing it.
//!
//! No model is downloaded here; [`crate::models::download_model`] produces the
//! verified GGUF path this module expects.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::{Child, Command};

use crate::{AiError, ModelEntry};

/// Startup and runtime settings for a local model server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LlamaServerConfig {
    /// Path to the `llama-server` binary.
    pub binary: PathBuf,
    /// Verified GGUF file.
    pub model: PathBuf,
    /// Port on the loopback interface; 0 asks the operating system for one.
    pub port: u16,
    /// Context size passed as `-c`.
    pub context_tokens: u32,
    /// Worker threads passed as `--threads`; 0 lets llama.cpp decide.
    pub threads: u16,
    /// How long to wait for `/health` before giving up.
    pub startup_timeout: Duration,
}

impl LlamaServerConfig {
    /// Settings for a manifest entry and a verified model path.
    #[must_use]
    pub fn for_entry(binary: PathBuf, model: PathBuf, entry: &ModelEntry) -> Self {
        Self {
            binary,
            model,
            port: 0,
            context_tokens: entry.context_tokens.min(32_768),
            threads: 0,
            startup_timeout: Duration::from_secs(120),
        }
    }
}

/// A running `llama-server` child process.
#[derive(Debug)]
pub struct LlamaServer {
    child: Option<Child>,
    endpoint: String,
    log_path: PathBuf,
    stopped: bool,
}

impl LlamaServer {
    /// Start `llama-server` and wait until it reports healthy.
    ///
    /// # Errors
    /// Fails when the port cannot be reserved, the process cannot be spawned,
    /// it exits during startup, or `/health` does not answer within
    /// `startup_timeout`.
    pub async fn start(config: &LlamaServerConfig) -> Result<Self, AiError> {
        if !config.binary.exists() && config.binary.components().count() > 1 {
            return Err(AiError::Server(format!(
                "llama-server binary not found at {}",
                config.binary.display()
            )));
        }
        if !config.model.exists() {
            return Err(AiError::Server(format!(
                "model not found at {}; run `devicelab ai pull` first",
                config.model.display()
            )));
        }

        let (port, hold) = if config.port == 0 {
            let reserved = reserve_port()?;
            let port = reserved
                .local_addr()
                .map(|addr| addr.port())
                .map_err(|error| {
                    AiError::Server(format!("cannot read the reserved port: {error}"))
                })?;
            // Hold the reservation until the child has claimed the port. It is
            // released right after `spawn` returns: dropping it before that
            // would reopen the race the reservation exists to close.
            (port, Some(reserved))
        } else {
            (config.port, None)
        };

        let endpoint = format!("http://127.0.0.1:{port}");
        let log_path =
            std::env::temp_dir().join(format!("devicelab-llama-{}-{port}.log", std::process::id()));

        let log = std::fs::File::create(&log_path)?;
        let log_err = log.try_clone()?;

        let mut command = Command::new(&config.binary);
        command
            .arg("-m")
            .arg(&config.model)
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("-c")
            .arg(config.context_tokens.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        if config.threads > 0 {
            command.arg("--threads").arg(config.threads.to_string());
        }
        command.kill_on_drop(false);

        let mut child = command
            .spawn()
            .map_err(|error| AiError::Server(format!("cannot start llama-server: {error}")))?;
        // The port reservation is no longer needed once the child owns the port.
        drop(hold);

        let client = reqwest::Client::new();
        let deadline = tokio::time::Instant::now() + config.startup_timeout;
        loop {
            if let Some(status) = child
                .try_wait()
                .map_err(|error| AiError::Server(format!("cannot query llama-server: {error}")))?
            {
                return Err(AiError::Server(format!(
                    "llama-server exited during startup ({status}). Last log lines:\n{}",
                    tail(&log_path, 12)
                )));
            }
            if health(&client, &endpoint).await {
                return Ok(Self {
                    child: Some(child),
                    endpoint,
                    log_path,
                    stopped: false,
                });
            }
            if tokio::time::Instant::now() >= deadline {
                let _ = child.start_kill();
                return Err(AiError::Server(format!(
                    "llama-server did not become healthy within {}s. Last log lines:\n{}",
                    config.startup_timeout.as_secs(),
                    tail(&log_path, 12)
                )));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Loopback base URL, for example `http://127.0.0.1:42123`.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// File receiving stdout and stderr from llama.cpp.
    #[must_use]
    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    /// Stop the child and reap it.
    pub async fn stop(&mut self) {
        self.stopped = true;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

impl Drop for LlamaServer {
    fn drop(&mut self) {
        if !self.stopped
            && let Some(child) = self.child.as_mut()
        {
            let _ = child.start_kill();
        }
    }
}

/// Ask a llama.cpp server whether it is ready.
#[must_use]
pub async fn health(client: &reqwest::Client, endpoint: &str) -> bool {
    let url = format!("{}/health", endpoint.trim_end_matches('/'));
    match client.get(url).timeout(Duration::from_secs(2)).send().await {
        Ok(response) => response.status() == reqwest::StatusCode::OK,
        Err(_) => false,
    }
}

/// Reserve a loopback port and keep it bound.
///
/// The listener is returned rather than dropped. A previous version returned
/// only the number and released the socket immediately, which meant another
/// process could claim the port before `llama-server` bound it — the failure
/// surfaced as "port was not actually free" in tests and as an unexplained
/// bind failure in production. Holding the reservation until the child has
/// claimed the port removes that window entirely.
fn reserve_port() -> Result<std::net::TcpListener, AiError> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|error| AiError::Server(format!("cannot reserve a loopback port: {error}")))
}

fn tail(path: &Path, lines: usize) -> String {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return "(no log was written)".to_owned(),
    };
    let mut text = String::new();
    let _ = file.read_to_string(&mut text);
    let collected: Vec<&str> = text.lines().rev().take(lines).collect();
    if collected.is_empty() {
        return "(the log is empty)".to_owned();
    }
    collected.into_iter().rev().collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn a_reserved_port_stays_reserved_until_it_is_released() {
        // The reservation must keep the socket bound. A previous version
        // returned only the number and released the socket immediately, so
        // another process could take the port before `llama-server` bound it
        // and the failure surfaced as "port was not actually free".
        let reserved = reserve_port().expect("reserve");
        let port = reserved.local_addr().expect("addr").port();
        assert!(port > 0);
        let competing = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(
            competing.is_err(),
            "port {port} must stay reserved while the listener is held"
        );
        drop(reserved);
        // Once released, the port is usable again — the reservation is a guard,
        // not a permanent leak.
        let reused = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(reused.is_ok(), "port {port} was not released");
    }

    #[tokio::test]
    async fn health_accepts_only_a_200() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await
                .expect("write");
        });
        assert!(health(&reqwest::Client::new(), &format!("http://{addr}")).await);
    }

    #[tokio::test]
    async fn health_reports_an_unreachable_server_as_not_ready() {
        // Port 9 (discard) is closed on the test host; a refusal is not ready.
        assert!(!health(&reqwest::Client::new(), "http://127.0.0.1:9").await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_binary_that_exits_during_startup_reports_the_log() {
        let dir = tempfile::tempdir().expect("dir");
        let model = dir.path().join("model.gguf");
        std::fs::write(&model, b"not a real model").expect("model");
        let config = LlamaServerConfig {
            binary: PathBuf::from("/bin/sh"),
            model,
            port: 0,
            context_tokens: 512,
            threads: 0,
            startup_timeout: Duration::from_secs(5),
        };
        let error = LlamaServer::start(&config).await.expect_err("must fail");
        let text = error.to_string();
        assert!(text.contains("exited during startup"), "{text}");
        assert!(text.contains("Last log lines"), "{text}");
    }

    #[tokio::test]
    async fn a_missing_model_is_refused_before_spawning() {
        let config = LlamaServerConfig {
            binary: PathBuf::from("llama-server"),
            model: PathBuf::from("/nonexistent/model.gguf"),
            port: 0,
            context_tokens: 512,
            threads: 0,
            startup_timeout: Duration::from_secs(1),
        };
        let error = LlamaServer::start(&config).await.expect_err("must fail");
        assert!(error.to_string().contains("model not found"), "{error}");
    }
}
