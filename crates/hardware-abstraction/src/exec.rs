//! Bounded, argv-based command execution for the platform adapters.
//!
//! Every adapter that needs an operating-system helper goes through
//! [`CommandRunner`]. Two implementations exist:
//!
//! - [`SystemRunner`] executes the hard-coded program and argument list on the
//!   live machine, with a timeout and an output cap.
//! - [`FixtureRunner`] reads captured output from a directory, so parser tests
//!   are deterministic and never execute a host binary.
//!
//! No adapter builds a shell string. Arguments are passed as an array, so a
//! device model containing quotes or semicolons cannot become a command.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::HalError;

/// Hard ceiling on captured stdout/stderr. A misbehaving helper cannot make
/// the inspector allocate without bound.
pub const MAX_CAPTURE_BYTES: usize = 4 * 1024 * 1024;

/// One external read-only probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Stable probe name; fixture directories use it as the file stem.
    pub probe: &'static str,
    pub program: String,
    pub args: Vec<String>,
    pub timeout: Duration,
}

impl CommandSpec {
    #[must_use]
    pub fn new<I, S>(probe: &'static str, program: impl Into<String>, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            probe,
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
            timeout: Duration::from_secs(20),
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// Captured result of one probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code. `None` means the process was terminated by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// True when the runner killed the process because the timeout elapsed.
    pub timed_out: bool,
}

impl CommandOutput {
    #[must_use]
    pub fn success(&self) -> bool {
        !self.timed_out && self.code == Some(0)
    }
}

/// Executes read-only probes. Implementations must never modify the machine.
pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HalError>;
}

/// Live execution with a timeout, an output cap and no shell.
#[derive(Debug, Clone)]
pub struct SystemRunner {
    timeout: Option<Duration>,
}

impl Default for SystemRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemRunner {
    #[must_use]
    pub fn new() -> Self {
        Self { timeout: None }
    }

    /// Override the per-probe timeout. Specs keep their own default.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

impl CommandRunner for SystemRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HalError> {
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        command.env("LC_ALL", "C");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Do not flash a console window for every probe.
            command.creation_flags(0x0800_0000);
        }

        let mut child = command
            .spawn()
            .map_err(|err| HalError::unavailable(&format!("{} ({err})", spec.program)))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let out_reader = std::thread::spawn(move || read_capped(stdout));
        let err_reader = std::thread::spawn(move || read_capped(stderr));

        let timeout = self.timeout.unwrap_or(spec.timeout);
        let started = Instant::now();
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {
                    if started.elapsed() >= timeout {
                        timed_out = true;
                        let _ = child.kill();
                        break child.wait().ok();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(HalError::read_failed(spec.probe, &err));
                }
            }
        };

        let stdout = out_reader.join().unwrap_or_default();
        let stderr = err_reader.join().unwrap_or_default();
        Ok(CommandOutput {
            code: status.and_then(|status| status.code()),
            stdout,
            stderr,
            timed_out,
        })
    }
}

fn read_capped(mut reader: impl Read) -> String {
    let mut buffer = Vec::new();
    let _ = reader
        .by_ref()
        .take(MAX_CAPTURE_BYTES as u64)
        .read_to_end(&mut buffer);
    String::from_utf8_lossy(&buffer).into_owned()
}

/// Reads captured probe output from a directory.
///
/// The fixture for probe `cpu` is the first existing file of `cpu.out`,
/// `cpu.json` or `cpu.txt`. Optional `cpu.stderr` and `cpu.code` files supply
/// the error stream and exit code. A missing fixture is an error, never an
/// empty success.
#[derive(Debug, Clone)]
pub struct FixtureRunner {
    root: PathBuf,
}

impl FixtureRunner {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn read_optional(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(name)).ok()
    }
}

impl CommandRunner for FixtureRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, HalError> {
        let stdout = ["out", "json", "txt"]
            .iter()
            .find_map(|extension| self.read_optional(&format!("{}.{extension}", spec.probe)));
        let Some(stdout) = stdout else {
            return Err(HalError::new(
                devicelab_common::ErrorCode::HardwareUnavailable,
                format!(
                    "fixture for probe '{}' is missing under {}",
                    spec.probe,
                    self.root.display()
                ),
            ));
        };
        let stderr = self
            .read_optional(&format!("{}.stderr", spec.probe))
            .unwrap_or_default();
        let code = self
            .read_optional(&format!("{}.code", spec.probe))
            .and_then(|value| value.trim().parse::<i32>().ok())
            .unwrap_or(0);
        let timed_out = code == 124;
        Ok(CommandOutput {
            code: Some(code),
            stdout,
            stderr,
            timed_out,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_runner_reads_stdout_and_defaults_to_success() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cpu.json"), r#"{"Name":"test"}"#).unwrap();
        let runner = FixtureRunner::new(dir.path());
        let output = runner
            .run(&CommandSpec::new("cpu", "unused", Vec::<String>::new()))
            .unwrap();
        assert!(output.success());
        assert_eq!(output.code, Some(0));
        assert_eq!(output.stdout, r#"{"Name":"test"}"#);
        assert!(output.stderr.is_empty());
    }

    #[test]
    fn fixture_runner_reports_missing_probe_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let runner = FixtureRunner::new(dir.path());
        let error = runner
            .run(&CommandSpec::new("bios", "unused", Vec::<String>::new()))
            .unwrap_err();
        assert!(error.message.contains("bios"), "{}", error.message);
        assert!(error.message.contains("missing"), "{}", error.message);
    }

    #[test]
    fn fixture_runner_honours_exit_code_and_stderr() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("probe.out"), "partial").unwrap();
        std::fs::write(dir.path().join("probe.stderr"), "denied").unwrap();
        std::fs::write(dir.path().join("probe.code"), "5").unwrap();
        let output = FixtureRunner::new(dir.path())
            .run(&CommandSpec::new("probe", "unused", Vec::<String>::new()))
            .unwrap();
        assert!(!output.success());
        assert_eq!(output.code, Some(5));
        assert_eq!(output.stderr, "denied");
    }

    #[cfg(unix)]
    #[test]
    fn system_runner_captures_stdout_without_a_shell() {
        let output = SystemRunner::new()
            .run(&CommandSpec::new("echo", "printf", ["%s", "a;b"]))
            .unwrap();
        assert!(output.success());
        assert_eq!(output.stdout, "a;b");
    }

    #[cfg(unix)]
    #[test]
    fn system_runner_kills_a_probe_that_exceeds_its_timeout() {
        let spec =
            CommandSpec::new("sleep", "sleep", ["5"]).with_timeout(Duration::from_millis(60));
        let output = SystemRunner::new().run(&spec).unwrap();
        assert!(output.timed_out);
        assert!(!output.success());
    }
}
