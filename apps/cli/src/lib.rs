//! DeviceLab command line interface.
//!
//! The CLI is a thin layer over the engine crates: it selects a hardware
//! provider (real Linux adapter or the deterministic simulator), runs a plan,
//! scores and analyses the outcomes, writes reports and optionally records
//! everything in the local SQLite database.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::Utc;
use clap::{Parser, Subcommand};
#[cfg(test)]
use devicelab_common::Platform;
use devicelab_common::{
    Component, DeviceClass, EvidenceKind, InspectionMode, TestOutcome, TestStatus, sha256_hex,
    tool_version,
};
use devicelab_database::{
    Database, DbError, DeviceRecord, ReportRecord, RunRecord, TestDefinitionRow,
};
use devicelab_diagnostic_core::{TestDefinition, builtin_tests, definitions, plan};
use devicelab_evidence_engine::EvidenceChain;
use devicelab_hal::{HalError, HardwareProvider, SystemInfo};
use devicelab_intelligence_engine::analyze;
use devicelab_orchestrator::{Orchestrator, RunConfig};
use devicelab_plugin_api::{PluginError, TrustStore};
use devicelab_reporting_engine::{
    Report, ReportError, ReportFormat, ReportInput, VERIFYING_KEY_LEN, VerifyingKey,
    canonical_report_bytes, compute_fingerprint,
};
use devicelab_scoring_engine::assess;
use devicelab_security::{SecurityError, redact_serial, safe_join};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

/// Top-level command line.
#[derive(Debug, Parser)]
#[command(
    name = "devicelab",
    version,
    about = "DeviceLab — hardware diagnostics with evidence-backed verdicts",
    long_about = "Runs read-only hardware diagnostics, separates health from coverage, \
                  and writes reports whose fingerprint can be verified offline. \
                  Use --simulate to run against the deterministic simulator."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Print the hardware inventory as JSON.
    Detect {
        /// Use the deterministic simulator instead of real hardware.
        #[arg(long, value_name = "PROFILE")]
        simulate: Option<String>,
    },
    /// Run a diagnostic inspection and write reports.
    Run {
        /// Use the deterministic simulator instead of real hardware.
        #[arg(long, value_name = "PROFILE")]
        simulate: Option<String>,
        /// Inspection depth: quick, standard or extended.
        #[arg(long, default_value = "standard")]
        mode: String,
        /// Directory for the generated reports.
        #[arg(long, default_value = "devicelab-output")]
        out: PathBuf,
        /// Report format; repeat for several. Supported: json, html, csv, pdf, xlsx.
        #[arg(long = "format", value_name = "FORMAT")]
        formats: Vec<String>,
        /// Store the run in this SQLite database.
        #[arg(long)]
        db: Option<PathBuf>,
        /// Physical inspection checklist recorded by a person, as JSON.
        ///
        /// The software never auto-detects these findings: every area in the
        /// file is `operator-entered`. Areas that are absent are reported as
        /// not inspected, never as intact.
        #[arg(long, value_name = "FILE")]
        inspection: Option<PathBuf>,
    },
    /// Re-render an existing JSON report.
    Report {
        /// Path to a JSON report produced by `devicelab run`.
        file: PathBuf,
        /// Output format: json, html, csv, pdf or xlsx.
        #[arg(long, default_value = "html")]
        format: String,
        /// Write here instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify a report fingerprint and evidence chain.
    Verify {
        /// Path to a JSON report.
        file: PathBuf,
        /// Print a machine-readable result.
        #[arg(long)]
        json: bool,
        /// Publisher signature envelope produced by `devicelab sign-report`.
        ///
        /// When given, authenticity is checked as well as integrity, and the
        /// command fails closed if the envelope does not verify. Without it the
        /// report is reported as unsigned; an unsigned report is never described
        /// as authentic.
        #[arg(long, value_name = "FILE")]
        publisher: Option<PathBuf>,
        /// Publishing key: 64 hex characters, or `@path` to read them from a file.
        #[arg(long, value_name = "HEX|@FILE")]
        publisher_key: Option<String>,
        /// Issuer the envelope must name, e.g. `ZeidexSoft Release Engineering`.
        #[arg(long)]
        issuer: Option<String>,
    },
    /// Sign a report as a publisher.
    SignReport {
        /// Path to a JSON report produced by `devicelab run`.
        report: PathBuf,
        /// Issuer identity recorded in the envelope.
        #[arg(long)]
        issuer: String,
        /// Private signing key: 64 hex characters, or `@path` to read them from
        /// a file written by `devicelab update keygen`.
        #[arg(long, value_name = "HEX|@FILE")]
        signing_key: String,
        /// Write the envelope here instead of alongside the report.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Print a machine-readable result.
        #[arg(long)]
        json: bool,
    },
    /// Export the built-in test catalogue.
    Definitions {
        /// Write the JSON catalogue here instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// List recorded runs from a database.
    Runs {
        /// Path to the SQLite database.
        #[arg(long)]
        db: PathBuf,
        /// Maximum rows to print.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Plugin manifest operations.
    Plugins {
        #[command(subcommand)]
        command: PluginCommands,
    },
    /// Run the reproducible performance benchmark suite.
    Bench {
        /// Use the deterministic simulator instead of real hardware.
        #[arg(long, value_name = "PROFILE")]
        simulate: Option<String>,
        /// Short, low-cost profile for a smoke test.
        #[arg(long)]
        quick: bool,
        /// Enable the storage write test in this scratch directory.
        ///
        /// Writes a temporary file and removes it. Off unless given.
        #[arg(long, value_name = "DIR")]
        storage_dir: Option<PathBuf>,
        /// Write the JSON record here instead of stdout.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// Also store the metrics in this inspection database.
        #[arg(long, value_name = "DB")]
        db: Option<PathBuf>,
    },
    /// Localisation coverage and message inspection.
    L10n {
        #[command(subcommand)]
        command: L10nCommands,
    },
    /// Evidence-grounded diagnostic narratives.
    Ai {
        #[command(subcommand)]
        command: AiCommands,
    },
    /// Signed update manifests: verify, check for a newer release, hash an artifact.
    Update {
        #[command(subcommand)]
        command: UpdateCommands,
    },
    /// Serve the local operator console (read-only HTTP API + UI).
    Serve {
        /// SQLite database written by `devicelab run --db`.
        #[arg(long, default_value = "devicelab.db")]
        db: PathBuf,
        /// Only files inside this directory may be served.
        #[arg(long, default_value = "devicelab-output")]
        reports: PathBuf,
        /// Loopback address to bind.
        #[arg(long, default_value = "127.0.0.1:7717")]
        bind: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AiCommands {
    /// List the models this build knows how to verify.
    Models {
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Verify a local model file against its pinned manifest entry.
    Verify {
        /// Manifest id, for example `qwen2.5-3b-instruct-q4_k_m`.
        id: String,
        /// Path to the GGUF file.
        file: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Print the size and SHA-256 of a model file so it can be pinned.
    Pin {
        /// Path to the GGUF file.
        file: PathBuf,
    },
    /// Download a model and verify its pinned SHA-256 before use.
    Pull {
        /// Manifest id; the default is the Apache-2.0 1.5B model.
        #[arg(default_value = "qwen2.5-1.5b-instruct-q4_k_m")]
        id: String,
        /// Directory for the GGUF file; defaults to the platform data directory.
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Replace an existing file that does not match its pins.
        #[arg(long)]
        force: bool,
        /// Accept a licence that is not Apache-2.0 (printed with its URL).
        #[arg(long)]
        accept_license: bool,
    },
    /// Start llama-server for a downloaded model and keep it in the foreground.
    Serve {
        /// Manifest id; the default is the Apache-2.0 1.5B model.
        #[arg(default_value = "qwen2.5-1.5b-instruct-q4_k_m")]
        id: String,
        /// Directory holding the GGUF file; defaults to the platform data directory.
        #[arg(long)]
        dir: Option<PathBuf>,
        /// llama-server binary; a bare name is looked up on PATH.
        #[arg(long, default_value = "llama-server")]
        binary: PathBuf,
        /// Loopback port; 0 asks the operating system for a free one.
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Worker threads passed to llama.cpp; 0 lets it decide.
        #[arg(long, default_value_t = 0)]
        threads: u16,
        /// Override the context size recorded in the manifest.
        #[arg(long)]
        ctx: Option<u32>,
    },
    /// Compose a narrative from a sealed JSON report.
    Compose {
        /// JSON report produced by `devicelab run`.
        report: PathBuf,
        /// BCP-47 locale; English and Arabic are written natively.
        #[arg(long, default_value = "en")]
        locale: String,
        /// Local OpenAI-compatible endpoint.
        #[arg(long)]
        endpoint: Option<String>,
        /// Model name sent to the endpoint.
        #[arg(long)]
        model: Option<String>,
        /// Skip the model entirely and use the deterministic composer.
        #[arg(long)]
        no_model: bool,
        /// Write the result here instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Seconds to wait for the model before giving up.
        #[arg(long, default_value_t = 900)]
        timeout: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum UpdateCommands {
    /// Verify a detached manifest signature, then summarise the releases.
    Verify {
        /// Manifest JSON file.
        manifest: PathBuf,
        /// Detached Ed25519 signature over the exact manifest bytes (hex).
        #[arg(long)]
        signature: PathBuf,
        /// Public key in hex; defaults to the key pinned in this build.
        #[arg(long, value_name = "HEX")]
        key: Option<String>,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Report whether a newer release exists for this platform.
    ///
    /// Exit codes: 0 up to date, 10 update available, 11 blocked by
    /// `minimum_from` (install an intermediate release first).
    Check {
        /// Manifest JSON file.
        manifest: PathBuf,
        /// Detached Ed25519 signature over the exact manifest bytes (hex).
        #[arg(long)]
        signature: PathBuf,
        /// Public key in hex; defaults to the key pinned in this build.
        #[arg(long, value_name = "HEX")]
        key: Option<String>,
        /// Installed version, for example `0.2.0`.
        #[arg(long)]
        current: String,
        /// Release channel: stable, beta or nightly.
        #[arg(long, default_value = "stable")]
        channel: String,
        /// Platform id; defaults to this build's target.
        #[arg(long)]
        platform: Option<String>,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Verify a downloaded file against its signed manifest entry.
    ///
    /// Exit code 3 means the size or hash does not match.
    VerifyArtifact {
        /// Manifest JSON file.
        manifest: PathBuf,
        /// Detached Ed25519 signature over the exact manifest bytes (hex).
        #[arg(long)]
        signature: PathBuf,
        /// Public key in hex; defaults to the key pinned in this build.
        #[arg(long, value_name = "HEX")]
        key: Option<String>,
        /// Release version to look up, for example `0.3.0`.
        #[arg(long)]
        version: String,
        /// Platform id; defaults to this build's target.
        #[arg(long)]
        platform: Option<String>,
        /// Downloaded artifact to hash.
        #[arg(long)]
        file: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Print the release key this build trusts.
    Trust {
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Generate an offline release key and write its private seed once.
    ///
    /// The seed file is created with owner-only permissions and is never
    /// printed; stdout carries only the public key and its fingerprint.
    Keygen {
        /// Destination for the 64-character hex seed; must not exist yet.
        #[arg(long)]
        out: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Sign a manifest offline with a private key file.
    ///
    /// The key file holds a 32-byte Ed25519 seed as hex. This is a release
    /// step run by the key holder; the key is never written by DeviceLab.
    Sign {
        /// Manifest JSON file to sign.
        manifest: PathBuf,
        /// File holding the private seed (64 hex characters).
        #[arg(long)]
        key_file: PathBuf,
        /// Write the signature here; defaults to `<manifest>.sig`.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Download a signed release artifact, resuming a partial transfer.
    Download {
        /// Manifest JSON file.
        manifest: PathBuf,
        /// Detached Ed25519 signature over the exact manifest bytes (hex).
        #[arg(long)]
        signature: PathBuf,
        /// Public key in hex; defaults to the key pinned in this build.
        #[arg(long, value_name = "HEX")]
        key: Option<String>,
        /// Release version to download, for example `0.3.0`.
        #[arg(long)]
        version: String,
        /// Platform id; defaults to this build's target.
        #[arg(long)]
        platform: Option<String>,
        /// Directory that receives the verified artifact.
        #[arg(long)]
        dir: PathBuf,
        /// Replace an existing file that does not match the signed entry.
        #[arg(long)]
        force: bool,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Install a verified artifact into a portable versioned root.
    Install {
        /// Manifest JSON file.
        manifest: PathBuf,
        /// Detached Ed25519 signature over the exact manifest bytes (hex).
        #[arg(long)]
        signature: PathBuf,
        /// Public key in hex; defaults to the key pinned in this build.
        #[arg(long, value_name = "HEX")]
        key: Option<String>,
        /// Release version the artifact belongs to.
        #[arg(long)]
        version: String,
        /// Platform id; defaults to this build's target.
        #[arg(long)]
        platform: Option<String>,
        /// Archive to install; it is hashed against the signed entry first.
        #[arg(long)]
        archive: PathBuf,
        /// Install root holding versions/, bin/ and install.json.
        #[arg(long)]
        root: PathBuf,
        /// Reinstall the active version or install an older one.
        #[arg(long)]
        force: bool,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Make the previous installed version active again.
    Rollback {
        /// Install root holding versions/, bin/ and install.json.
        #[arg(long)]
        root: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Show the install history of a root.
    History {
        /// Install root holding versions/, bin/ and install.json.
        #[arg(long)]
        root: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum L10nCommands {
    /// Print real coverage for all sixteen locales.
    Check {
        /// Exit non-zero when a locale is below this percentage.
        #[arg(long, default_value_t = 100.0)]
        min_percent: f64,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
    /// Print every canonical message rendered in one locale.
    Dump {
        /// Locale code, for example `ar` or `zh-TW`.
        locale: String,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum PluginCommands {
    /// Verify a manifest signature, API version and entrypoint hash.
    Verify {
        /// Path to the JSON manifest.
        manifest: PathBuf,
        /// Path to the entrypoint file.
        entrypoint: PathBuf,
        /// Trusted Ed25519 public key in hex; repeat for several keys.
        #[arg(long = "key", required = true)]
        keys: Vec<String>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("report error: {0}")]
    Report(#[from] ReportError),
    #[error("database error: {0}")]
    Database(#[from] DbError),
    #[error("security error: {0}")]
    Security(#[from] SecurityError),
    #[error("plugin error: {0}")]
    Plugin(#[from] PluginError),
    #[error("localisation error: {0}")]
    I18n(#[from] devicelab_i18n::I18nError),
    #[error("ai error: {0}")]
    Ai(#[from] devicelab_ai_engine::AiError),
    #[error("api error: {0}")]
    Api(#[from] devicelab_api_server::ApiError),
    #[error("update error: {0}")]
    Update(#[from] devicelab_update_engine::UpdateError),
}

impl CliError {
    #[must_use]
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }
}

/// Entry point used by `main`.
pub async fn main_entry() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(error.exit_code())
        }
    }
}

pub async fn run(cli: Cli) -> Result<i32, CliError> {
    match cli.command {
        Commands::Detect { simulate } => detect(&simulate),
        Commands::Run {
            simulate,
            mode,
            out,
            formats,
            db,
            inspection,
        } => {
            run_inspection(
                &simulate,
                &mode,
                &out,
                &formats,
                db.as_deref(),
                inspection.as_deref(),
            )
            .await
        }
        Commands::Report { file, format, out } => render_report(&file, &format, out.as_deref()),
        Commands::Verify {
            file,
            json,
            publisher,
            publisher_key,
            issuer,
        } => verify_report(
            &file,
            json,
            publisher.as_deref(),
            publisher_key.as_deref(),
            issuer.as_deref(),
        ),
        Commands::SignReport {
            report,
            issuer,
            signing_key,
            out,
            json,
        } => sign_report(&report, &issuer, &signing_key, out.as_deref(), json),
        Commands::Definitions { out } => export_definitions(out.as_deref()),
        Commands::Runs { db, limit } => list_runs(&db, limit),
        Commands::Plugins { command } => match command {
            PluginCommands::Verify {
                manifest,
                entrypoint,
                keys,
            } => verify_plugin(&manifest, &entrypoint, &keys),
        },
        Commands::Bench {
            simulate,
            quick,
            storage_dir,
            out,
            db,
        } => run_bench(&simulate, quick, storage_dir, out.as_deref(), db.as_deref()),
        Commands::L10n { command } => match command {
            L10nCommands::Check { min_percent, json } => l10n_check(min_percent, json),
            L10nCommands::Dump { locale, json } => l10n_dump(&locale, json),
        },
        Commands::Ai { command } => match command {
            AiCommands::Models { json } => ai_models(json),
            AiCommands::Verify { id, file, json } => ai_verify(&id, &file, json),
            AiCommands::Pin { file } => ai_pin(&file),
            AiCommands::Pull {
                id,
                dir,
                force,
                accept_license,
            } => ai_pull(&id, dir.as_deref(), force, accept_license).await,
            AiCommands::Serve {
                id,
                dir,
                binary,
                port,
                threads,
                ctx,
            } => ai_serve(&id, dir.as_deref(), &binary, port, threads, ctx).await,
            AiCommands::Compose {
                report,
                locale,
                endpoint,
                model,
                no_model,
                out,
                timeout,
            } => {
                ai_compose(
                    &report,
                    &locale,
                    endpoint.as_deref(),
                    model.as_deref(),
                    no_model,
                    out.as_deref(),
                    timeout,
                )
                .await
            }
        },
        Commands::Update { command } => match command {
            UpdateCommands::Verify {
                manifest,
                signature,
                key,
                json,
            } => update_verify(&manifest, &signature, key.as_deref(), json),
            UpdateCommands::Check {
                manifest,
                signature,
                key,
                current,
                channel,
                platform,
                json,
            } => update_check(
                &manifest,
                &signature,
                key.as_deref(),
                &current,
                &channel,
                platform.as_deref(),
                json,
            ),
            UpdateCommands::VerifyArtifact {
                manifest,
                signature,
                key,
                version,
                platform,
                file,
                json,
            } => update_verify_artifact(
                &manifest,
                &signature,
                key.as_deref(),
                &version,
                platform.as_deref(),
                &file,
                json,
            ),
            UpdateCommands::Trust { json } => update_trust(json),
            UpdateCommands::Keygen { out, json } => update_keygen(&out, json),
            UpdateCommands::Sign {
                manifest,
                key_file,
                out,
                json,
            } => update_sign(&manifest, &key_file, out.as_deref(), json),
            UpdateCommands::Download {
                manifest,
                signature,
                key,
                version,
                platform,
                dir,
                force,
                json,
            } => {
                update_download(
                    SignedSource {
                        manifest: &manifest,
                        signature: &signature,
                        key: key.as_deref(),
                    },
                    ReleaseRequest {
                        version: &version,
                        platform: platform.as_deref(),
                    },
                    &dir,
                    force,
                    json,
                )
                .await
            }
            UpdateCommands::Install {
                manifest,
                signature,
                key,
                version,
                platform,
                archive,
                root,
                force,
                json,
            } => update_install(
                SignedSource {
                    manifest: &manifest,
                    signature: &signature,
                    key: key.as_deref(),
                },
                ReleaseRequest {
                    version: &version,
                    platform: platform.as_deref(),
                },
                &archive,
                &root,
                force,
                json,
            ),
            UpdateCommands::Rollback { root, json } => update_rollback(&root, json),
            UpdateCommands::History { root, json } => update_history(&root, json),
        },
        Commands::Serve { db, reports, bind } => serve(&db, &reports, &bind).await,
    }
}

async fn serve(db: &Path, reports: &Path, bind: &str) -> Result<i32, CliError> {
    let address: std::net::SocketAddr = bind
        .parse()
        .map_err(|_| CliError::Usage(format!("'{bind}' is not an IP:port address")))?;
    if !address.ip().is_loopback() {
        return Err(CliError::Usage(
            "the console binds to loopback only; it has no authentication".to_owned(),
        ));
    }
    let state = devicelab_api_server::ApiState::open(db, Some(reports.to_path_buf()))?;
    println!("DeviceLab console: http://{address}");
    println!("  database: {}", db.display());
    println!("  reports:  {}", reports.display());
    println!("Press Ctrl+C to stop.");
    devicelab_api_server::serve(state, address).await?;
    Ok(0)
}

fn make_provider(simulate: &Option<String>) -> Result<(Box<dyn HardwareProvider>, bool), CliError> {
    if let Some(name) = simulate {
        let profile = devicelab_hal::mock::MockProfile::parse(name).ok_or_else(|| {
            let available = devicelab_hal::mock::MockProfile::ALL
                .iter()
                .map(|profile| profile.name())
                .collect::<Vec<_>>()
                .join(", ");
            CliError::Usage(format!(
                "unknown simulation profile '{name}'; available: {available}"
            ))
        })?;
        return Ok((
            Box::new(devicelab_hal::mock::MockProvider::new(profile)),
            true,
        ));
    }

    #[cfg(target_os = "linux")]
    {
        Ok((
            Box::new(devicelab_adapter_linux::LinuxProvider::new()),
            false,
        ))
    }
    #[cfg(target_os = "windows")]
    {
        Ok((
            Box::new(devicelab_adapter_windows::WindowsProvider::new()),
            false,
        ))
    }
    #[cfg(target_os = "macos")]
    {
        Ok((
            Box::new(devicelab_adapter_macos::MacOsProvider::new()),
            false,
        ))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Err(CliError::Usage(
            "no hardware adapter is implemented for this build platform yet; use --simulate"
                .to_owned(),
        ))
    }
}

fn parse_mode(value: &str) -> Result<InspectionMode, CliError> {
    match value.to_ascii_lowercase().as_str() {
        "quick" => Ok(InspectionMode::Quick),
        "standard" => Ok(InspectionMode::Standard),
        "extended" => Ok(InspectionMode::Extended),
        other => Err(CliError::Usage(format!(
            "unknown inspection mode '{other}'; expected quick, standard or extended"
        ))),
    }
}

fn parse_formats(values: &[String]) -> Result<Vec<ReportFormat>, CliError> {
    if values.is_empty() {
        return Ok(vec![
            ReportFormat::Json,
            ReportFormat::Html,
            ReportFormat::Csv,
        ]);
    }
    let mut formats = Vec::new();
    for value in values {
        match ReportFormat::parse(value) {
            Some(format) => formats.push(format),
            None => {
                return Err(CliError::Usage(format!(
                    "unknown report format '{value}'; supported: json, html, csv, pdf, xlsx"
                )));
            }
        }
    }
    Ok(formats)
}

fn device_identity(provider: &dyn HardwareProvider, notes: &mut Vec<String>) -> SystemInfo {
    let platform = provider.platform();
    match provider.system() {
        Ok(info) => info,
        Err(error) => {
            notes.push(format!(
                "system identity could not be read ({}: {}); device class and model are unknown",
                error.code.code(),
                error.message
            ));
            SystemInfo {
                platform,
                os: format!("{} (identity unavailable)", platform.as_str()),
                device_class: DeviceClass::Unknown,
                ..SystemInfo::default()
            }
        }
    }
}

fn full_outcomes(outcomes: &[TestOutcome], excluded: &[(String, String)]) -> Vec<TestOutcome> {
    let component_by_id: BTreeMap<&str, Component> = definitions()
        .iter()
        .map(|definition| (definition.id, definition.component))
        .collect();
    let mut all = outcomes.to_vec();
    for (test_id, reason) in excluded {
        if all.iter().any(|outcome| &outcome.test_id == test_id) {
            continue;
        }
        let mut outcome =
            TestOutcome::completed(test_id.clone(), TestStatus::NotTested, 0.0, Utc::now());
        outcome.component = component_by_id
            .get(test_id.as_str())
            .copied()
            .unwrap_or(Component::Other);
        outcome.notes.push(reason.clone());
        all.push(outcome);
    }
    all
}

/// Read an operator-entered physical inspection checklist.
///
/// The checklist is data a person recorded. It is never derived from hardware,
/// so the only honest thing to do when it is absent is to leave it absent.
fn load_physical_inspection(
    path: Option<&Path>,
) -> Result<Option<devicelab_diagnostic_core::PhysicalInspection>, CliError> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(path)?;
    let inspection = devicelab_diagnostic_core::PhysicalInspection::from_json(&text)
        .map_err(|error| CliError::Usage(format!("physical inspection file: {error}")))?;
    Ok(Some(inspection))
}

async fn run_inspection(
    simulate: &Option<String>,
    mode_value: &str,
    out_dir: &Path,
    formats_value: &[String],
    db_path: Option<&Path>,
    inspection_path: Option<&Path>,
) -> Result<i32, CliError> {
    let mode = parse_mode(mode_value)?;
    let formats = parse_formats(formats_value)?;
    let (provider, simulation) = make_provider(simulate)?;
    let physical = load_physical_inspection(inspection_path)?;
    let platform = provider.platform();
    let mut notes = Vec::new();
    if simulation {
        notes.push(
            "SIMULATION: these results come from the deterministic hardware simulator, not from a physical device".to_owned(),
        );
    }
    let device = device_identity(provider.as_ref(), &mut notes);
    let class = device.device_class;

    let tests = builtin_tests();
    let test_plan = plan(&tests, mode, platform);
    if test_plan.tests.is_empty() {
        return Err(CliError::Usage(format!(
            "no test supports the {} platform in {} mode",
            platform.as_str(),
            mode.as_str()
        )));
    }

    let config = RunConfig {
        physical,
        ..RunConfig::default()
    };
    let orchestrator = Orchestrator::new(provider.as_ref(), config);
    let summary = orchestrator
        .execute(test_plan, CancellationToken::new(), None)
        .await;

    let all_outcomes = full_outcomes(&summary.outcomes, &summary.excluded);
    let assessment = assess(&all_outcomes, class);
    let analysis = analyze(&all_outcomes, class);

    let mut report = Report::build(ReportInput {
        device,
        mode,
        outcomes: all_outcomes,
        excluded: summary.excluded.clone(),
        assessment: assessment.clone(),
        analysis,
        simulation,
        started_at: summary.started_at,
        finished_at: summary.finished_at,
        notes,
    });
    report.seal();

    std::fs::create_dir_all(out_dir)?;
    let mut written: Vec<(ReportFormat, PathBuf, String)> = Vec::new();
    for format in formats {
        let content = render_bytes(&report, format)?;
        let filename = format!("{}.{}", report.report_id, format.extension());
        let path = safe_join(out_dir, &filename)?;
        std::fs::write(&path, &content)?;
        written.push((format, path, sha256_hex(&content)));
    }

    if let Some(db_path) = db_path {
        let mut database = Database::open(db_path)?;
        let run_id = uuid::Uuid::new_v4();
        database.save_run(&RunRecord {
            run_id,
            device: DeviceRecord {
                manufacturer: report.device.manufacturer.clone(),
                model: report.device.model.clone(),
                serial_redacted: report.device.serial.as_deref().map(redact_serial),
                platform: platform.as_str().to_owned(),
                device_class: class.as_str().to_owned(),
                os_version: report.device.os.clone(),
            },
            mode: mode.as_str().to_owned(),
            started_at: report.started_at,
            finished_at: report.finished_at,
            cancelled: summary.cancelled,
            aborted_reason: summary.aborted_reason.clone(),
            orchestrator_version: tool_version().to_owned(),
            coverage: summary.coverage(),
            outcomes: report.outcomes.clone(),
        })?;
        database.save_assessment(
            run_id,
            &report.assessment,
            &serde_json::to_string(&report.analysis.findings)?,
        )?;
        for (format, path, hash) in &written {
            database.save_report(&ReportRecord {
                id: report.report_id,
                run_id,
                format: format.extension().to_owned(),
                path: Some(path.display().to_string()),
                sha256: hash.clone(),
                fingerprint: report.fingerprint.clone(),
            })?;
        }
        let catalogue: Vec<TestDefinitionRow> = definitions()
            .iter()
            .map(|definition| row_for(definition))
            .collect();
        database.upsert_test_definitions(&catalogue)?;
        database.record_software_version("devicelab", tool_version())?;
        database.append_audit(
            "cli",
            "run.complete",
            &report.report_id.to_string(),
            &format!(
                "mode={} simulation={simulation} coverage={:.3} fingerprint={}",
                mode.as_str(),
                summary.coverage(),
                report.fingerprint
            ),
        )?;
    }

    print_summary(&report, &written, summary.cancelled);

    Ok(0)
}

/// Render one format to bytes. PDF prefers the Chromium backend so the
/// bilingual edition is produced whenever a browser is available.
fn render_bytes(report: &Report, format: ReportFormat) -> Result<Vec<u8>, CliError> {
    Ok(match format {
        ReportFormat::Json => report.render_json()?.into_bytes(),
        ReportFormat::Html => report.render_html().into_bytes(),
        ReportFormat::Csv => report.render_csv().into_bytes(),
        ReportFormat::Pdf => {
            let (bytes, edition) = report.render_pdf_preferred()?;
            if edition == devicelab_reporting_engine::PdfEdition::English {
                eprintln!(
                    "note: Chromium was not found, so the PDF is the English edition; \
                     install Chromium (or set DEVICELAB_CHROMIUM) for the bilingual edition"
                );
            }
            bytes
        }
        ReportFormat::Xlsx => report.render_xlsx()?,
    })
}

fn print_summary(report: &Report, written: &[(ReportFormat, PathBuf, String)], cancelled: bool) {
    let overall = report
        .assessment
        .overall
        .map_or_else(|| "—".to_owned(), |score| format!("{score:.1}"));
    println!("DeviceLab {}", report.tool_version);
    if report.simulation {
        println!("⚠ محاكاة / SIMULATION — النتائج ليست من جهاز حقيقي (not physical hardware)");
    }
    if cancelled {
        println!("⚠ أُلغيت الجلسة / run cancelled — التغطية جزئية (partial coverage)");
    }
    println!(
        "الجهاز / Device: {} {} · {} · {}",
        report.device.manufacturer.as_deref().unwrap_or("—"),
        report.device.model.as_deref().unwrap_or("—"),
        report.platform.as_str(),
        report.mode.as_str()
    );
    println!(
        "التقييم / Overall: {overall} — {} / {}",
        report.assessment.grade_en, report.assessment.grade_ar
    );
    println!(
        "التغطية / Coverage: {:.1}% · الثقة / Confidence: {:.2}",
        report.assessment.coverage * 100.0,
        report.assessment.confidence
    );
    println!(
        "PASS {} · FAIL {} · WARNING {} · INCONCLUSIVE {} · NOT_AVAILABLE {} · NOT_TESTED {}",
        report.count(TestStatus::Pass),
        report.count(TestStatus::Fail),
        report.count(TestStatus::Warning),
        report.count(TestStatus::Inconclusive),
        report.count(TestStatus::NotAvailable),
        report.count(TestStatus::NotTested)
    );
    if !report.assessment.critical_failures.is_empty() {
        println!(
            "⚠ فشل حرج / critical failures: {}",
            report.assessment.critical_failures.join(", ")
        );
    }
    if !report.assessment.critical_warnings.is_empty() {
        println!(
            "⚠ تحذير حرج / critical warnings: {}",
            report.assessment.critical_warnings.join(", ")
        );
    }
    for (format, path, _) in written {
        println!(
            "{}: {}",
            format.extension().to_ascii_uppercase(),
            path.display()
        );
    }
    println!("Report ID: {}", report.report_id);
    println!("Fingerprint: {}", report.fingerprint);
}

fn row_for(definition: &TestDefinition) -> TestDefinitionRow {
    TestDefinitionRow {
        id: definition.id.to_owned(),
        name_en: definition.name_en.to_owned(),
        name_ar: definition.name_ar.to_owned(),
        component: definition.component.as_str().to_owned(),
        min_mode: definition.min_mode.as_str().to_owned(),
        estimated_ms: definition.estimated_ms,
        timeout_ms: definition.timeout_ms,
        risk: definition.risk.as_str().to_owned(),
        requires_privilege: definition.requires_privilege,
        exclusive: definition.exclusive,
        platforms_json: serde_json::to_string(
            &definition
                .platforms
                .iter()
                .map(|platform| platform.as_str())
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".to_owned()),
        contract_version: devicelab_common::CONTRACT_VERSION,
    }
}

fn detect(simulate: &Option<String>) -> Result<i32, CliError> {
    let (provider, simulation) = make_provider(simulate)?;
    let mut notes = Vec::new();
    let system = device_identity(provider.as_ref(), &mut notes);
    let value = serde_json::json!({
        "simulation": simulation,
        "system": system,
        "cpu": result_value(provider.cpu()),
        "memory": result_value(provider.memory()),
        "storage": result_value(provider.storage()),
        "battery": result_value(provider.battery()),
        "gpu": result_value(provider.gpu()),
        "display": result_value(provider.display()),
        "thermal": result_value(provider.thermal()),
        "network": result_value(provider.network()),
        "audio": result_value(provider.audio()),
        "notes": notes,
    });
    println!("{}", serde_json::to_string_pretty(&value)?);
    Ok(0)
}

fn result_value<T: Serialize>(result: Result<T, HalError>) -> serde_json::Value {
    match result {
        Ok(value) => match serde_json::to_value(value) {
            Ok(value) => {
                serde_json::json!({"ok": true, "data": value})
            }
            Err(error) => serde_json::json!({"ok": false, "error": error.to_string()}),
        },
        Err(error) => serde_json::json!({
            "ok": false,
            "code": error.code.code(),
            "error": error.message,
        }),
    }
}

fn load_report(path: &Path) -> Result<Report, CliError> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

fn render_report(path: &Path, format: &str, out: Option<&Path>) -> Result<i32, CliError> {
    let report = load_report(path)?;
    if !report.verify() {
        eprintln!(
            "error: the report fingerprint does not match its content; refusing to re-render a modified report"
        );
        return Ok(1);
    }
    let format = ReportFormat::parse(format).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown format '{format}'; supported: json, html, csv, pdf, xlsx"
        ))
    })?;
    let content = render_bytes(&report, format)?;
    match out {
        Some(path) => {
            std::fs::write(path, &content)?;
            println!("{}", path.display());
        }
        None if format.is_text() => {
            print!("{}", String::from_utf8_lossy(&content));
        }
        None => {
            return Err(CliError::Usage(format!(
                "{} is a binary format; pass --out <file>",
                format.extension().to_ascii_uppercase()
            )));
        }
    }
    Ok(0)
}

/// Read a key given as hex or as `@path` to a file containing hex.
///
/// The path form is the one an operator should use: a key on a command line
/// ends up in shell history and in process listings.
fn read_key_material(value: &str, what: &str) -> Result<Vec<u8>, CliError> {
    let trimmed = value.trim();
    let hex = if let Some(path) = trimmed.strip_prefix('@') {
        std::fs::read_to_string(path)?
    } else {
        trimmed.to_owned()
    };
    devicelab_update_engine::decode_hex(hex.trim(), what).map_err(CliError::from)
}

fn publisher_verifying_key(value: &str) -> Result<VerifyingKey, CliError> {
    let bytes = read_key_material(value, "publisher key")?;
    let array: [u8; VERIFYING_KEY_LEN] = bytes.try_into().map_err(|_| {
        CliError::Usage(format!(
            "publisher key must be exactly {VERIFYING_KEY_LEN} bytes of hex ({} characters)",
            VERIFYING_KEY_LEN * 2
        ))
    })?;
    VerifyingKey::from_bytes(&array).map_err(|error| {
        CliError::Usage(format!(
            "that is not a valid Ed25519 publishing key: {error}"
        ))
    })
}

fn sign_report(
    path: &Path,
    issuer: &str,
    signing_key: &str,
    out: Option<&Path>,
    as_json: bool,
) -> Result<i32, CliError> {
    use devicelab_reporting_engine::{PublisherSignature, SigningKey};
    let report = load_report(path)?;
    if !report.verify() {
        eprintln!(
            "error: the report fingerprint does not match its content; refusing to sign a modified report"
        );
        return Ok(1);
    }
    let canonical = canonical_report_bytes(&report);
    if canonical.is_empty() {
        eprintln!("error: the report could not be serialised canonically");
        return Ok(1);
    }

    let seed_bytes = read_key_material(signing_key, "private key")?;
    let seed: [u8; 32] = seed_bytes.try_into().map_err(|_| {
        CliError::Usage("private key must be exactly 32 bytes of hex (64 characters)".to_owned())
    })?;
    let key = SigningKey::from_bytes(&seed);
    let signature: PublisherSignature =
        devicelab_reporting_engine::sign_report(&canonical, report.schema, issuer, &key);

    let envelope = signature.to_envelope_json()?;
    let destination = out.map_or_else(
        || {
            let name = path.file_name().map_or_else(
                || "report.json".into(),
                |name| name.to_string_lossy().into_owned(),
            );
            path.with_file_name(format!("{name}.publisher.json"))
        },
        Path::to_path_buf,
    );
    std::fs::write(&destination, format!("{envelope}\n"))?;

    if as_json {
        let value = serde_json::json!({
            "report": path.display().to_string(),
            "envelope": destination.display().to_string(),
            "issuer": signature.issuer,
            "key_id": signature.key_id,
            "schema_version": signature.schema_version,
            "report_hash": signature.report_hash,
            "signed_at": signature.signed_at.to_rfc3339(),
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("report:     {}", path.display());
        println!("envelope:   {}", destination.display());
        println!("issuer:     {}", signature.issuer);
        println!("key id:     {}", signature.key_id);
        println!("schema:     {}", signature.schema_version);
        println!("report sha: {}", signature.report_hash);
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
fn verify_report(
    path: &Path,
    as_json: bool,
    publisher_envelope: Option<&Path>,
    publisher_key: Option<&str>,
    issuer: Option<&str>,
) -> Result<i32, CliError> {
    use devicelab_reporting_engine::PublisherSignature;

    let report = load_report(path)?;
    let fingerprint_ok = report.verify();
    let recomputed = compute_fingerprint(&report);
    let mut chain = EvidenceChain::new();
    for outcome in &report.outcomes {
        for evidence in &outcome.evidence {
            chain.append(evidence.clone());
        }
    }
    let chain_verification = chain.verify();
    let manifest_ok = chain.manifest_hash() == report.evidence_manifest_hash;
    let integrity_ok = fingerprint_ok && chain_verification.valid && manifest_ok;

    // Authenticity is only attempted when the caller asks for it. Without an
    // envelope the report is unsigned, and unsigned is never "authentic".
    let (authentic, publisher_error) = match (publisher_envelope, publisher_key, issuer) {
        (Some(envelope), Some(key), Some(expected_issuer)) => {
            let verifying_key = publisher_verifying_key(key)?;
            let text = std::fs::read_to_string(envelope)?;
            let signature = PublisherSignature::from_envelope_json(&text)?;
            let canonical = canonical_report_bytes(&report);
            let result = devicelab_reporting_engine::verify_report(
                &canonical,
                report.schema,
                expected_issuer,
                Some(&signature),
                &verifying_key,
            );
            match result {
                Ok(()) => (true, None),
                Err(error) => (false, Some(error.to_string())),
            }
        }
        (None, None, None) => (false, None),
        _ => {
            return Err(CliError::Usage(
                "publisher verification needs all three of --publisher, --publisher-key and --issuer".to_owned(),
            ));
        }
    };
    let publisher_checked = publisher_envelope.is_some();
    let valid = integrity_ok && (!publisher_checked || authentic);

    if as_json {
        let mut value = serde_json::json!({
            "valid": valid,
            "report_id": report.report_id,
            "fingerprint_stored": report.fingerprint,
            "fingerprint_recomputed": recomputed,
            "fingerprint_ok": fingerprint_ok,
            "evidence_chain_ok": chain_verification.valid,
            "evidence_manifest_ok": manifest_ok,
            "evidence_records": chain.len(),
            "simulation": report.simulation,
        });
        if publisher_checked {
            value["publisher_checked"] = serde_json::json!(true);
            value["publisher_authentic"] = serde_json::json!(authentic);
        } else {
            value["publisher_checked"] = serde_json::json!(false);
            value["publisher_authentic"] = serde_json::json!(serde_json::Value::Null);
            value["publisher_note"] =
                serde_json::json!("unsigned: no publisher signature was supplied");
        }
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("Report ID: {}", report.report_id);
        println!("fingerprint stored:     {}", report.fingerprint);
        println!("fingerprint recomputed: {recomputed}");
        println!(
            "fingerprint: {}",
            if fingerprint_ok { "VALID" } else { "MISMATCH" }
        );
        println!(
            "evidence chain: {} ({} records)",
            if chain_verification.valid {
                "VALID"
            } else {
                "BROKEN"
            },
            chain.len()
        );
        println!(
            "evidence manifest: {}",
            if manifest_ok { "VALID" } else { "MISMATCH" }
        );
        println!(
            "publisher: {}",
            if !publisher_checked {
                "UNSIGNED (no envelope supplied; not an authenticity claim)".to_owned()
            } else if authentic {
                "AUTHENTIC".to_owned()
            } else {
                format!("REFUSED ({})", publisher_error.unwrap_or_default())
            }
        );
        if report.simulation {
            println!("note: this report was produced by the simulator");
        }
        println!(
            "result: {}",
            if valid { "VERIFIED" } else { "NOT VERIFIED" }
        );
    }
    Ok(i32::from(!valid))
}

fn export_definitions(out: Option<&Path>) -> Result<i32, CliError> {
    let value: Vec<serde_json::Value> = definitions()
        .iter()
        .map(|definition| {
            serde_json::json!({
                "id": definition.id,
                "name_en": definition.name_en,
                "name_ar": definition.name_ar,
                "component": definition.component.as_str(),
                "min_mode": definition.min_mode.as_str(),
                "estimated_ms": definition.estimated_ms,
                "timeout_ms": definition.timeout_ms,
                "risk": definition.risk.as_str(),
                "requires_privilege": definition.requires_privilege,
                "exclusive": definition.exclusive,
                "platforms": definition.platforms.iter().map(|platform| platform.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let json = serde_json::to_string_pretty(&value)?;
    match out {
        Some(path) => {
            std::fs::write(path, json.as_bytes())?;
            println!("{}", path.display());
        }
        None => println!("{json}"),
    }
    Ok(0)
}

fn list_runs(db_path: &Path, limit: u32) -> Result<i32, CliError> {
    let database = Database::open(db_path)?;
    let runs = database.list_runs(limit)?;
    println!(
        "{:<36}  {:<9}  {:<30}  {:>8}  CANCELLED",
        "RUN ID", "MODE", "STARTED (UTC)", "COVERAGE"
    );
    for run in runs {
        println!(
            "{:<36}  {:<9}  {:<30}  {:>7.1}%  {}",
            run.id,
            run.mode,
            run.started_at,
            run.coverage * 100.0,
            if run.cancelled { "yes" } else { "no" }
        );
    }
    Ok(0)
}

fn verify_plugin(
    manifest_path: &Path,
    entrypoint: &Path,
    keys: &[String],
) -> Result<i32, CliError> {
    let manifest_text = std::fs::read_to_string(manifest_path)?;
    let manifest: devicelab_plugin_api::PluginManifest = serde_json::from_str(&manifest_text)?;
    let bytes = std::fs::read(entrypoint)?;
    let store = TrustStore::from_hex_keys(keys)?;
    match store.verify(&manifest, &bytes) {
        Ok(()) => {
            println!(
                "plugin {} {} verified (api {}, {} trusted key(s))",
                manifest.id,
                manifest.version,
                manifest.api_version,
                store.len()
            );
            Ok(0)
        }
        Err(error) => {
            eprintln!("plugin rejected: {error}");
            Ok(1)
        }
    }
}

/// Run the benchmark suite and print or write the JSON record.
fn run_bench(
    simulate: &Option<String>,
    quick: bool,
    storage_dir: Option<PathBuf>,
    out: Option<&Path>,
    db: Option<&Path>,
) -> Result<i32, CliError> {
    use devicelab_benchmark_engine::{BenchConfig, run_all};

    let (provider, simulated) = make_provider(simulate)?;
    let mut config = if quick {
        BenchConfig::quick()
    } else {
        BenchConfig::default()
    };
    config.allow_write = storage_dir.is_some();
    config.storage_dir = storage_dir;
    if config.allow_write && config.storage_bytes == 0 {
        return Err(CliError::Usage("storage size must be positive".to_owned()));
    }

    let cancel = CancellationToken::new();
    let report = run_all(&config, provider.as_ref(), &cancel, simulated);
    let json = serde_json::to_string_pretty(&report)?;

    if let Some(path) = db {
        // Benchmark rows are evidence of a measurement session, so they are
        // only written when the operator asks for persistence.
        let database = devicelab_database::Database::open(path)?;
        let device_id = database.latest_device_id()?;
        let conditions = serde_json::json!({
            "suite": report.bench_version,
            "platform": report.platform,
            "simulation": report.simulation,
            "benchmark_id": report.id.to_string(),
            "started_at": report.started_at.to_rfc3339(),
        });
        let mut stored = 0_usize;
        if let Some(cpu) = &report.cpu {
            for metric in [&cpu.integer_ops, &cpu.float_ops, &cpu.multi_thread_ops] {
                database.save_benchmark(
                    device_id,
                    None,
                    &metric.id,
                    metric.stats.median,
                    &metric.unit,
                    &conditions,
                )?;
                stored += 1;
            }
        }
        if let Some(memory) = &report.memory {
            for metric in [
                &memory.sequential_read,
                &memory.sequential_write,
                &memory.random_latency,
            ] {
                database.save_benchmark(
                    device_id,
                    None,
                    &metric.id,
                    metric.stats.median,
                    &metric.unit,
                    &conditions,
                )?;
                stored += 1;
            }
        }
        if let Some(storage) = &report.storage {
            for metric in [
                &storage.sequential_write,
                &storage.sequential_read,
                &storage.random_read_iops,
                &storage.random_read_p95_us,
            ] {
                database.save_benchmark(
                    device_id,
                    None,
                    &metric.id,
                    metric.stats.median,
                    &metric.unit,
                    &conditions,
                )?;
                stored += 1;
            }
        }
        eprintln!("stored {stored} benchmark metric(s) in {}", path.display());
    }

    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json.as_bytes())?;
        println!(
            "benchmark {} written to {} ({})",
            report.id,
            path.display(),
            if report.aborted.is_some() {
                "aborted"
            } else {
                "complete"
            }
        );
    } else {
        println!("{json}");
    }

    if let Some(reason) = &report.aborted {
        eprintln!("note: the suite stopped early: {reason}");
        return Ok(1);
    }
    Ok(0)
}

/// Print real translation coverage; exit code 3 when the floor is not met.
fn l10n_check(min_percent: f64, as_json: bool) -> Result<i32, CliError> {
    let catalogue = devicelab_i18n::Catalogue::load()?;
    let rows = catalogue.all_coverage();
    let below = rows
        .iter()
        .filter(|row| row.percent + f64::EPSILON < min_percent)
        .count();

    if as_json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        println!(
            "{:<7} {:<18} {:<18} {:<6} {:>4} {:>6} {:>8} {:<8} {:>7}",
            "code", "native", "english", "dir", "keys", "trans.", "missing", "status", "percent"
        );
        for row in &rows {
            println!(
                "{:<7} {:<18} {:<18} {:<6} {:>4} {:>6} {:>8} {:<8} {:>6.1}%",
                row.code,
                row.native_name,
                row.english_name,
                match row.direction {
                    devicelab_i18n::TextDirection::Rtl => "rtl",
                    devicelab_i18n::TextDirection::Ltr => "ltr",
                },
                row.canonical,
                row.translated,
                row.missing,
                match row.status {
                    devicelab_i18n::ReviewStatus::Reviewed => "reviewed",
                    devicelab_i18n::ReviewStatus::Draft => "draft",
                    devicelab_i18n::ReviewStatus::Partial => "partial",
                },
                row.percent
            );
            if !row.unknown_keys.is_empty() {
                println!("  unknown keys: {}", row.unknown_keys.join(", "));
            }
        }
        println!(
            "\n{} locale(s), {} incomplete, floor {min_percent:.1}%",
            rows.len(),
            below
        );
    }

    Ok(if below == 0 { 0 } else { 3 })
}

/// Print the whole canonical catalogue rendered in one locale.
fn l10n_dump(locale: &str, as_json: bool) -> Result<i32, CliError> {
    let catalogue = devicelab_i18n::Catalogue::load()?;
    if !catalogue.is_supported(locale) {
        return Err(CliError::Usage(format!(
            "unknown locale '{locale}'; run `devicelab l10n check` for the list"
        )));
    }
    let messages = catalogue.messages(locale);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&messages)?);
    } else {
        for (key, value) in &messages {
            println!("{key} = {value}");
        }
    }
    Ok(0)
}

/// Print the models this build can verify.
fn ai_models(as_json: bool) -> Result<i32, CliError> {
    let manifest = devicelab_ai_engine::ModelManifest::embedded()?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&manifest)?);
        return Ok(0);
    }
    println!(
        "{:<32} {:<6} {:<8} {:<20} hash pinned",
        "id", "params", "quant", "license"
    );
    for model in &manifest.models {
        println!(
            "{:<32} {:<6} {:<8} {:<20} {}",
            model.id,
            model.parameters,
            model.quantization,
            model.license,
            if model.sha256.is_some() { "yes" } else { "no" }
        );
    }
    println!(
        "\n{} candidate model(s); weights are never shipped with DeviceLab.",
        manifest.models.len()
    );
    Ok(0)
}

/// Verify one model file; exit code 3 means the file does not match.
fn ai_verify(id: &str, file: &Path, as_json: bool) -> Result<i32, CliError> {
    let manifest = devicelab_ai_engine::ModelManifest::embedded()?;
    let entry = manifest.get(id).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown model '{id}'; run `devicelab ai models` for the list"
        ))
    })?;
    let verification = devicelab_ai_engine::verify_model(file, entry)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&verification)?);
    } else {
        println!("model:      {}", verification.id);
        println!("file:       {}", verification.path);
        println!("bytes:      {}", verification.bytes);
        println!("sha256:     {}", verification.sha256);
        println!(
            "size:       {}",
            if verification.size_matches {
                "matches the manifest"
            } else {
                "DOES NOT MATCH the manifest"
            }
        );
        println!(
            "hash:       {}",
            if verification.hash_matches {
                "matches the pinned value"
            } else {
                "DOES NOT MATCH the pinned value"
            }
        );
    }
    Ok(if verification.hash_matches && verification.size_matches {
        0
    } else {
        3
    })
}

/// Print the values an operator must paste into the manifest.
fn ai_pin(file: &Path) -> Result<i32, CliError> {
    let (bytes, sha256) = devicelab_ai_engine::sha256_file(file)?;
    println!("file:   {}", file.display());
    println!("bytes:  {bytes}");
    println!("sha256: {sha256}");
    println!(
        "\nPaste into models/manifest.json after reviewing the publisher:\n\
         \"sha256\": \"{sha256}\", \"bytes\": {bytes}"
    );
    Ok(0)
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Download a model, verify it, and report where it was written.
async fn ai_pull(
    id: &str,
    dir: Option<&Path>,
    force: bool,
    accept_license: bool,
) -> Result<i32, CliError> {
    let manifest = devicelab_ai_engine::ModelManifest::embedded()?;
    let entry = manifest.get(id).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown model '{id}'; run `devicelab ai models` for the list"
        ))
    })?;
    let source = entry.source.as_ref().ok_or_else(|| {
        CliError::Usage(format!(
            "model '{id}' has no download source; install it manually and run `devicelab ai pin`"
        ))
    })?;
    let dir = match dir {
        Some(path) => path.to_path_buf(),
        None => devicelab_ai_engine::models_dir()?,
    };

    if devicelab_ai_engine::requires_license_acceptance(entry) && !accept_license {
        eprintln!("model '{id}' is licensed under {}.", entry.license);
        if let Some(url) = &entry.license_url {
            eprintln!("terms: {url}");
        }
        eprintln!(
            "Read the terms, then re-run with --accept-license to download \
             {} from the publisher.",
            human_bytes(source.bytes)
        );
        return Ok(4);
    }

    println!("model:   {}", entry.id);
    println!(
        "license: {} (weights are not shipped with DeviceLab)",
        entry.license
    );
    println!(
        "file:    {}",
        devicelab_ai_engine::model_path(&dir, entry).display()
    );
    println!(
        "size:    {} ({} bytes)",
        human_bytes(source.bytes),
        source.bytes
    );
    println!("source:  {}", source.url);
    let partial = devicelab_ai_engine::partial_path(&dir, entry);
    if let Ok(meta) = std::fs::metadata(&partial)
        && meta.len() > 0
    {
        println!(
            "resume:  {} of a partial download is already present",
            human_bytes(meta.len())
        );
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("devicelab/{}", tool_version()))
        .connect_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|error| devicelab_ai_engine::AiError::Download(format!("HTTP client: {error}")))?;

    let mut last_step = u64::MAX;
    let outcome = devicelab_ai_engine::download_model(&client, entry, &dir, force, |progress| {
        let percent = progress
            .total
            .filter(|total| *total > 0)
            .map_or(0, |total| progress.downloaded.saturating_mul(100) / total);
        if percent / 2 != last_step / 2 {
            last_step = percent;
            eprint!(
                "\rdownloading {percent}% ({})",
                human_bytes(progress.downloaded)
            );
        }
    })
    .await?;
    eprintln!();

    if outcome.downloaded {
        println!(
            "verified SHA-256 and wrote the model ({} resumed).",
            human_bytes(outcome.resumed_from)
        );
    } else {
        println!("already present and verified; nothing was downloaded.");
    }
    println!("sha256:  {}", outcome.sha256);
    println!("path:    {}", outcome.path.display());
    println!(
        "\nStart the local narrator with:\n  devicelab ai serve --dir {}",
        dir.display()
    );
    Ok(0)
}

/// Start llama-server, print its endpoint, and stop it on Ctrl-C.
async fn ai_serve(
    id: &str,
    dir: Option<&Path>,
    binary: &Path,
    port: u16,
    threads: u16,
    ctx: Option<u32>,
) -> Result<i32, CliError> {
    let manifest = devicelab_ai_engine::ModelManifest::embedded()?;
    let entry = manifest.get(id).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown model '{id}'; run `devicelab ai models` for the list"
        ))
    })?;
    let dir = match dir {
        Some(path) => path.to_path_buf(),
        None => devicelab_ai_engine::models_dir()?,
    };
    let path = devicelab_ai_engine::model_path(&dir, entry);
    if !path.exists() {
        return Err(CliError::Usage(format!(
            "model '{id}' is not installed at {}; run `devicelab ai pull --dir {}` first",
            path.display(),
            dir.display()
        )));
    }
    let verification = devicelab_ai_engine::verify_model(&path, entry)?;
    eprintln!(
        "verified {} ({}); starting {}",
        path.display(),
        human_bytes(verification.bytes),
        binary.display()
    );
    if !(verification.hash_matches && verification.size_matches) {
        return Err(CliError::Usage(format!(
            "{} does not match its pinned SHA-256 (computed {}); download it again",
            path.display(),
            verification.sha256
        )));
    }

    let mut config =
        devicelab_ai_engine::LlamaServerConfig::for_entry(binary.to_path_buf(), path, entry);
    config.port = port;
    config.threads = threads;
    if let Some(ctx) = ctx {
        config.context_tokens = ctx;
    }

    let mut server = devicelab_ai_engine::LlamaServer::start(&config).await?;
    println!("model:    {}", entry.id);
    println!("endpoint: {}", server.endpoint());
    println!("log:      {}", server.log_path().display());
    println!("Press Ctrl-C to stop the server.");
    tokio::signal::ctrl_c().await?;
    server.stop().await;
    println!("server stopped.");
    Ok(0)
}

async fn ai_compose(
    report_path: &Path,
    locale: &str,
    endpoint: Option<&str>,
    model: Option<&str>,
    no_model: bool,
    out: Option<&Path>,
    timeout_secs: u64,
) -> Result<i32, CliError> {
    use devicelab_ai_engine::{Composition, LlmConfig, NarrativeSource, compose, fallback};

    let report = load_report(report_path)?;
    let package = devicelab_ai_engine::EvidencePackage::from_report(&report);

    let composition = if no_model {
        Composition {
            narrative: fallback(&package, locale),
            source: NarrativeSource::DeterministicFallback,
            attempts: 0,
            model: None,
            warnings: vec!["--no-model: the deterministic composer was requested.".to_owned()],
        }
    } else {
        let mut config = LlmConfig::default();
        if let Some(endpoint) = endpoint {
            config.endpoint = endpoint.to_owned();
        }
        if let Some(model) = model {
            config.model = model.to_owned();
        }
        config.timeout_secs = timeout_secs;
        compose(&reqwest::Client::new(), &config, &package, locale).await
    };

    let json = serde_json::to_string_pretty(&composition)?;
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json.as_bytes())?;
        println!(
            "narrative written to {} (source: {})",
            path.display(),
            match composition.source {
                NarrativeSource::Model => "model",
                NarrativeSource::DeterministicFallback => "deterministic fallback",
            }
        );
    } else {
        println!("{json}");
    }
    for warning in &composition.warnings {
        eprintln!("note: {warning}");
    }
    Ok(0)
}

/// Resolve the verification key and parse a signed manifest.
///
/// The signature is checked over the exact file bytes before any JSON is
/// parsed, so a malformed or hostile manifest cannot reach the deserialiser
/// before its publisher is known.
fn load_signed_manifest(
    manifest_path: &Path,
    signature_path: &Path,
    key: Option<&str>,
) -> Result<(devicelab_update_engine::Manifest, String), CliError> {
    let trust = devicelab_update_engine::TrustStore::embedded()?;
    let public_key = match key {
        Some(key) => key.trim().to_owned(),
        None => trust.public_key.clone().ok_or_else(|| {
            CliError::Usage(format!(
                "no release key is pinned in this build (key id '{}'); \
                 pass --key <HEX> for a private channel, or run `devicelab update trust`",
                trust.key_id
            ))
        })?,
    };
    let bytes = std::fs::read(manifest_path)?;
    let signature = std::fs::read_to_string(signature_path)?;
    let manifest = devicelab_update_engine::parse_verified(&bytes, &signature, &public_key)?;
    Ok((manifest, public_key))
}

fn parse_requested_version(value: &str) -> Result<semver::Version, CliError> {
    semver::Version::parse(value.trim())
        .map_err(|error| CliError::Usage(format!("'{value}' is not a semantic version: {error}")))
}

fn platform_or_default(platform: Option<&str>) -> String {
    platform.map_or_else(default_platform, str::to_owned)
}

/// Platform id used by manifests, derived from the target this binary was
/// built for. An operator can always override it with `--platform`.
fn default_platform() -> String {
    let arch = match std::env::consts::ARCH {
        "arm" => "armv7",
        other => other,
    };
    format!("{}-{arch}", std::env::consts::OS)
}

/// Verify a manifest signature and print what it covers.
fn update_verify(
    manifest_path: &Path,
    signature_path: &Path,
    key: Option<&str>,
    as_json: bool,
) -> Result<i32, CliError> {
    let (manifest, public_key) = load_signed_manifest(manifest_path, signature_path, key)?;
    let fingerprint = devicelab_update_engine::key_fingerprint(&public_key)?;

    if as_json {
        let value = serde_json::json!({
            "manifest": manifest_path.display().to_string(),
            "signature": "valid",
            "key_fingerprint": fingerprint,
            "schema": manifest.schema,
            "updated": manifest.updated,
            "releases": manifest.releases.len(),
            "platforms": manifest.platforms(),
            "channels": manifest.channels(),
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("manifest:    {}", manifest_path.display());
        println!("signature:   valid");
        println!("key:         {fingerprint} (sha256 of the public key, first 16 hex)");
        println!("schema:      {}", manifest.schema);
        println!("updated:     {}", manifest.updated);
        println!("releases:    {}", manifest.releases.len());
        println!(
            "platforms:   {}",
            manifest
                .platforms()
                .into_iter()
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "channels:    {}",
            manifest
                .channels()
                .into_iter()
                .map(|channel| channel.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(0)
}

/// Compare the installed version with a signed manifest.
///
/// Exit codes make the command scriptable: 0 up to date, 10 update available,
/// 11 blocked by a `minimum_from` floor.
fn update_check(
    manifest_path: &Path,
    signature_path: &Path,
    key: Option<&str>,
    current: &str,
    channel: &str,
    platform: Option<&str>,
    as_json: bool,
) -> Result<i32, CliError> {
    use devicelab_update_engine::Check;

    let (manifest, _) = load_signed_manifest(manifest_path, signature_path, key)?;
    let channel: devicelab_update_engine::Channel = channel.parse()?;
    let platform = platform_or_default(platform);
    let current = parse_requested_version(current)?;
    let outcome = manifest.check(&current, channel, &platform);
    let (status, release, minimum) = match &outcome {
        Check::UpToDate { latest } => ("up-to-date", *latest, None),
        Check::Available(release) => ("available", Some(*release), None),
        Check::Blocked { release, minimum } => ("blocked", Some(*release), Some(*minimum)),
    };

    if as_json {
        let value = serde_json::json!({
            "current": current.to_string(),
            "channel": channel.to_string(),
            "platform": platform,
            "status": status,
            "release": release,
            "minimum_from": minimum,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("channel:   {channel}");
        println!("platform:  {platform}");
        println!("current:   {current}");
        match release {
            Some(release) => println!("latest:    {} ({})", release.version, release.channel),
            None => println!("latest:    none published for this platform"),
        }
        match &outcome {
            Check::UpToDate { .. } => {
                println!("status:    up to date");
            }
            Check::Available(release) => {
                println!("status:    update available");
                print_release(release);
            }
            Check::Blocked { release, minimum } => {
                println!(
                    "status:    blocked: {} requires at least {minimum} installed; \
                     upgrade through an intermediate release first",
                    release.version
                );
                print_release(release);
            }
        }
    }

    Ok(match outcome {
        Check::UpToDate { .. } => 0,
        Check::Available(_) => 10,
        Check::Blocked { .. } => 11,
    })
}

fn print_release(release: &devicelab_update_engine::Release) {
    println!("url:       {}", release.url);
    println!("bytes:     {}", release.bytes);
    println!("sha256:    {}", release.sha256);
    if !release.notes.is_empty() {
        println!("notes:     {}", release.notes);
    }
}

/// Hash a downloaded artifact and compare it with the signed entry.
///
/// Exit code 3 means the file does not match the manifest.
fn update_verify_artifact(
    manifest_path: &Path,
    signature_path: &Path,
    key: Option<&str>,
    version: &str,
    platform: Option<&str>,
    file: &Path,
    as_json: bool,
) -> Result<i32, CliError> {
    let (manifest, _) = load_signed_manifest(manifest_path, signature_path, key)?;
    let platform = platform_or_default(platform);
    let release = manifest.release(version, &platform).ok_or_else(|| {
        let known: Vec<&str> = manifest
            .releases
            .iter()
            .filter(|release| release.platform == platform)
            .map(|release| release.version.as_str())
            .collect();
        CliError::Usage(format!(
            "manifest has no release '{version}' for {platform}; known versions: {}",
            if known.is_empty() {
                "none".to_owned()
            } else {
                known.join(", ")
            }
        ))
    })?;
    let verification = release.verify_artifact(file)?;

    if as_json {
        println!("{}", serde_json::to_string_pretty(&verification)?);
    } else {
        println!("file:      {}", verification.path);
        println!(
            "bytes:     {} (expected {}) {}",
            verification.bytes,
            verification.expected_bytes,
            if verification.size_matches {
                "OK"
            } else {
                "MISMATCH"
            }
        );
        println!(
            "sha256:    {} (expected {}) {}",
            verification.sha256,
            verification.expected_sha256,
            if verification.hash_matches {
                "OK"
            } else {
                "MISMATCH"
            }
        );
        println!(
            "result:    {}",
            if verification.is_valid() {
                "artifact matches the signed manifest"
            } else {
                "DO NOT INSTALL: the artifact does not match the signed manifest"
            }
        );
    }

    Ok(if verification.is_valid() { 0 } else { 3 })
}

/// Print the key material compiled into this build.
fn update_trust(as_json: bool) -> Result<i32, CliError> {
    let trust = devicelab_update_engine::TrustStore::embedded()?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&trust)?);
    } else {
        println!("key id:     {}", trust.key_id);
        match &trust.public_key {
            Some(key) => {
                println!("public key: {key}");
                println!(
                    "fingerprint: {}",
                    devicelab_update_engine::key_fingerprint(key)?
                );
            }
            None => println!("public key: not pinned"),
        }
        if !trust.notes.is_empty() {
            println!("\n{}", trust.notes);
        }
    }
    Ok(0)
}

/// Create an offline release key. Only the public half is printed; the seed
/// file is written once and never overwritten.
fn update_keygen(path: &Path, as_json: bool) -> Result<i32, CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(CliError::Usage(format!(
            "{} is not a directory; create it before generating a key",
            parent.display()
        )));
    }
    let seed = devicelab_update_engine::generate_seed()?;
    devicelab_update_engine::write_seed_file(path, &seed)?;

    let public_key = devicelab_update_engine::public_key_for(&seed);
    let fingerprint = devicelab_update_engine::key_fingerprint(&public_key)?;

    if as_json {
        let value = serde_json::json!({
            "schema": 1,
            "seed_file": path.display().to_string(),
            "public_key": public_key,
            "fingerprint": fingerprint,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("seed file:   {} (owner-only)", path.display());
        println!("public key:  {public_key}");
        println!("fingerprint: {fingerprint}");
        println!();
        println!("Keep the seed offline and never commit it, then:");
        println!("  1. pin the public key in crates/update-engine/keys/trust.json and rebuild");
        println!("  2. confirm the pinned key with: devicelab update trust");
        println!(
            "  3. sign a release: devicelab update sign <manifest> --key-file {}",
            path.display()
        );
    }
    Ok(0)
}

/// Sign a manifest offline. The manifest is parsed first, so a typo is not
/// signed into a release; the private seed is only read, never printed.
fn update_sign(
    manifest_path: &Path,
    key_file: &Path,
    out: Option<&Path>,
    as_json: bool,
) -> Result<i32, CliError> {
    let bytes = std::fs::read(manifest_path)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|error| CliError::Usage(format!("manifest is not UTF-8: {error}")))?;
    devicelab_update_engine::Manifest::parse(text)?;

    let seed_hex = std::fs::read_to_string(key_file)?;
    let seed_bytes = devicelab_update_engine::decode_hex(&seed_hex, "private key")?;
    let seed: [u8; 32] = seed_bytes.try_into().map_err(|_| {
        CliError::Usage("private key must be exactly 32 bytes of hex (64 characters)".to_owned())
    })?;

    let signature = devicelab_update_engine::sign_manifest(&bytes, &seed);
    let public_key = devicelab_update_engine::public_key_for(&seed);
    let fingerprint = devicelab_update_engine::key_fingerprint(&public_key)?;

    let destination = out.map_or_else(
        || {
            let name = manifest_path.file_name().map_or_else(
                || "manifest.json".into(),
                |name| name.to_string_lossy().into_owned(),
            );
            manifest_path.with_file_name(format!("{name}.sig"))
        },
        Path::to_path_buf,
    );
    std::fs::write(&destination, format!("{signature}\n"))?;

    if as_json {
        let value = serde_json::json!({
            "manifest": manifest_path.display().to_string(),
            "signature_file": destination.display().to_string(),
            "public_key": public_key,
            "key_fingerprint": fingerprint,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("manifest:    {}", manifest_path.display());
        println!("signature:   {}", destination.display());
        println!("public key:  {public_key}");
        println!("fingerprint: {fingerprint}");
        println!(
            "\nPublish the public key out of band. Check the signature with:\n  \
             devicelab update verify {} --signature {} --key {public_key}",
            manifest_path.display(),
            destination.display()
        );
    }
    Ok(0)
}

/// Find one release entry or explain which versions exist for the platform.
fn requested_release<'a>(
    manifest: &'a devicelab_update_engine::Manifest,
    version: &str,
    platform: &str,
) -> Result<&'a devicelab_update_engine::Release, CliError> {
    manifest.release(version, platform).ok_or_else(|| {
        let known: Vec<&str> = manifest
            .releases
            .iter()
            .filter(|release| release.platform == platform)
            .map(|release| release.version.as_str())
            .collect();
        CliError::Usage(format!(
            "manifest has no release '{version}' for {platform}; known versions: {}",
            if known.is_empty() {
                "none".to_owned()
            } else {
                known.join(", ")
            }
        ))
    })
}

/// A manifest path, its detached signature and the key to check it with.
struct SignedSource<'a> {
    manifest: &'a Path,
    signature: &'a Path,
    key: Option<&'a str>,
}

/// Which release of a manifest to act on.
struct ReleaseRequest<'a> {
    version: &'a str,
    platform: Option<&'a str>,
}

/// Download a signed release artifact into a staging directory.
async fn update_download(
    source: SignedSource<'_>,
    request: ReleaseRequest<'_>,
    dir: &Path,
    force: bool,
    as_json: bool,
) -> Result<i32, CliError> {
    let (manifest, _) = load_signed_manifest(source.manifest, source.signature, source.key)?;
    let platform = platform_or_default(request.platform);
    let version = request.version;
    let release = requested_release(&manifest, version, &platform)?;
    std::fs::create_dir_all(dir)?;
    let destination = dir.join(format!("devicelab-{version}-{platform}.tar.gz"));

    let client = reqwest::Client::builder()
        .user_agent(format!("devicelab/{}", tool_version()))
        .connect_timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|error| CliError::Usage(format!("HTTP client: {error}")))?;

    if !as_json {
        println!("version:  {}", release.version);
        println!("platform: {platform}");
        println!("file:     {}", destination.display());
        println!(
            "size:     {} ({} bytes)",
            human_bytes(release.bytes),
            release.bytes
        );
        println!("source:   {}", release.url);
        if let Ok(meta) = std::fs::metadata(destination.with_file_name(format!(
            "{}.part",
            destination
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        ))) && meta.len() > 0
        {
            println!(
                "resume:   {} of a partial download is already present",
                human_bytes(meta.len())
            );
        }
    }

    let mut last_step = u64::MAX;
    let artifact = devicelab_update_engine::download_release(
        &client,
        release,
        &destination,
        force,
        |progress| {
            if as_json {
                return;
            }
            let percent = progress
                .downloaded
                .saturating_mul(100)
                .checked_div(progress.total)
                .unwrap_or(0);
            if percent / 2 != last_step / 2 {
                last_step = percent;
                eprint!(
                    "\rdownloading {percent}% ({})",
                    human_bytes(progress.downloaded)
                );
            }
        },
    )
    .await?;
    if !as_json {
        eprintln!();
    }

    if as_json {
        let value = serde_json::json!({
            "version": release.version,
            "platform": platform,
            "path": artifact.path.display().to_string(),
            "bytes": artifact.bytes,
            "sha256": artifact.sha256,
            "resumed_from": artifact.resumed_from,
            "downloaded": artifact.downloaded,
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else if artifact.downloaded {
        println!(
            "verified SHA-256 and wrote the artifact ({} resumed).",
            human_bytes(artifact.resumed_from)
        );
        println!("sha256:   {}", artifact.sha256);
        println!("path:     {}", artifact.path.display());
    } else {
        println!("already present and verified; nothing was downloaded.");
        println!("sha256:   {}", artifact.sha256);
        println!("path:     {}", artifact.path.display());
    }
    Ok(0)
}

/// Verify a local artifact against the signed entry and install it.
fn update_install(
    source: SignedSource<'_>,
    request: ReleaseRequest<'_>,
    archive: &Path,
    root: &Path,
    force: bool,
    as_json: bool,
) -> Result<i32, CliError> {
    let (manifest, _) = load_signed_manifest(source.manifest, source.signature, source.key)?;
    let platform = platform_or_default(request.platform);
    let release = requested_release(&manifest, request.version, &platform)?;

    let mut installer = devicelab_update_engine::Installer::open(root)?;
    let outcome = installer.install(release, archive, force)?;

    if as_json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!("version:   {}", outcome.version);
        println!("directory: {}", outcome.directory.display());
        println!("binary:    {}", outcome.binary.display());
        println!(
            "previous:  {}",
            outcome.previous.as_deref().unwrap_or("none")
        );
        if outcome.reinstalled {
            println!("note:      the same version was already active and was replaced");
        }
        println!("history:   {}", installer.history_path().display());
        println!(
            "\nRoll back with:\n  devicelab update rollback --root {}",
            root.display()
        );
    }
    Ok(0)
}

fn update_rollback(root: &Path, as_json: bool) -> Result<i32, CliError> {
    let mut installer = devicelab_update_engine::Installer::open(root)?;
    let outcome = installer.rollback()?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&outcome)?);
    } else {
        println!("version:   {}", outcome.version);
        println!("binary:    {}", outcome.binary.display());
        println!(
            "rolled back from: {}",
            outcome.previous.as_deref().unwrap_or("none")
        );
    }
    Ok(0)
}

fn update_history(root: &Path, as_json: bool) -> Result<i32, CliError> {
    let installer = devicelab_update_engine::Installer::open(root)?;
    let history = installer.history();
    if as_json {
        println!("{}", serde_json::to_string_pretty(history)?);
        return Ok(0);
    }
    println!(
        "current:   {}",
        history.current.as_deref().unwrap_or("none")
    );
    println!(
        "previous:  {}",
        history.previous.as_deref().unwrap_or("none")
    );
    if history.events.is_empty() {
        println!("events:    none");
    } else {
        println!("events:");
        for event in &history.events {
            println!(
                "  {}  {:?}  {}  (previous: {})",
                event.at,
                event.kind,
                event.version,
                event.previous.as_deref().unwrap_or("none")
            );
        }
    }
    Ok(0)
}

/// Marker so an evidence kind can be referenced from integration helpers
/// without pulling the HAL into tests.
#[must_use]
pub fn raw_evidence(description: &str, payload: &str) -> devicelab_common::Evidence {
    devicelab_common::evidence_from(EvidenceKind::RawValue, description, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap()
    }

    #[tokio::test]
    async fn the_console_refuses_a_network_bind() {
        let error = serve(Path::new("devicelab.db"), Path::new("."), "0.0.0.0:0")
            .await
            .expect_err("a network bind must be refused");
        match error {
            CliError::Usage(message) => assert!(message.contains("loopback only"), "{message}"),
            other => panic!("expected a usage error, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn simulated_run_writes_verifiable_reports() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("reports");
        let db = dir.path().join("devicelab.db");
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--mode",
            "standard",
            "--out",
            out.to_str().unwrap(),
            "--format",
            "json",
            "--format",
            "html",
            "--format",
            "csv",
            "--db",
            db.to_str().unwrap(),
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);

        let files: Vec<PathBuf> = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(files.len(), 3, "{files:?}");
        let json_path = files
            .iter()
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let report = load_report(json_path).unwrap();
        assert!(report.verify());
        assert!(report.simulation);
        assert!(!report.fingerprint.is_empty());

        let database = Database::open(&db).unwrap();
        assert_eq!(database.count_rows("test_runs").unwrap(), 1);
        assert_eq!(database.count_rows("devices").unwrap(), 1);
        assert_eq!(database.count_rows("health_assessments").unwrap(), 1);
        assert_eq!(database.count_rows("reports").unwrap(), 3);
        assert!(database.verify_audit_chain().unwrap().valid);

        // The stored serial must be redacted, never the raw identity.
        let serial = database.latest_device_serial().unwrap();
        if let Some(serial) = serial {
            assert!(serial.starts_with("****"));
        }
    }

    /// A signed report verifies as authentic, and an unsigned one is reported
    /// as unsigned rather than as authentic.
    #[tokio::test]
    async fn an_operator_checklist_changes_the_verdict_and_names_its_source() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("reports");
        let checklist = dir.path().join("inspection.json");
        std::fs::write(
            &checklist,
            r#"{"inspected_by":"a technician","items":[
                 {"area":"liquid_indicators","finding":"liquid_evidence"},
                 {"area":"enclosure","finding":"intact"}]}"#,
        )
        .unwrap();

        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            out.to_str().unwrap(),
            "--format",
            "json",
            "--inspection",
            checklist.to_str().unwrap(),
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let json_path = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let report = load_report(&json_path).unwrap();
        let physical = report
            .outcomes
            .iter()
            .find(|outcome| outcome.test_id == "physical.inspection")
            .expect("the checklist test must run");
        assert_eq!(physical.status, TestStatus::Fail);
        // Every measurement in this outcome must be attributed to a person.
        for measurement in &physical.measurements {
            assert_eq!(measurement.source, "operator-entered", "{measurement:?}");
        }
        assert!(
            physical
                .notes
                .iter()
                .any(|note| note.contains("a technician")),
            "{:?}",
            physical.notes
        );
    }

    #[tokio::test]
    async fn a_malformed_checklist_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, r#"{"items":[{"area":"chassis","finding":"intact"}]}"#).unwrap();
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            dir.path().join("out").to_str().unwrap(),
            "--format",
            "json",
            "--inspection",
            bad.to_str().unwrap(),
        ]);
        let error = run(cli).await.expect_err("an unknown area must be refused");
        assert!(
            error.to_string().contains("physical inspection file"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn sign_report_then_verify_authenticates_it() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("reports");
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            out.to_str().unwrap(),
            "--format",
            "json",
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let json_path = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .unwrap();

        // A throwaway key, never committed: 32 bytes of hex, the format
        // `devicelab update keygen` writes.
        let key_file = dir.path().join("publisher.key");
        std::fs::write(&key_file, "11".repeat(32)).unwrap();
        let issuer = "ZeidexSoft Release Engineering";

        let sign = parse(&[
            "devicelab",
            "sign-report",
            json_path.to_str().unwrap(),
            "--issuer",
            issuer,
            "--signing-key",
            &format!("@{}", key_file.display()),
            "--json",
        ]);
        assert_eq!(run(sign).await.unwrap(), 0);

        let envelope = json_path.with_file_name(format!(
            "{}.publisher.json",
            json_path.file_name().unwrap().to_string_lossy()
        ));
        assert!(envelope.exists(), "the envelope must be written");
        let envelope_text = std::fs::read_to_string(&envelope).unwrap();
        assert!(envelope_text.contains("key_id"), "{envelope_text}");

        // The public half: derive it from the same seed the way the engine does,
        // so the test never needs a second key file.
        let public = devicelab_update_engine::public_key_for(&{
            let mut seed = [0u8; 32];
            seed.copy_from_slice(&[0x11u8; 32]);
            seed
        });

        let good = parse(&[
            "devicelab",
            "verify",
            json_path.to_str().unwrap(),
            "--publisher",
            envelope.to_str().unwrap(),
            "--publisher-key",
            &public,
            "--issuer",
            issuer,
            "--json",
        ]);
        assert_eq!(run(good).await.unwrap(), 0);

        // A different issuer must be refused, even with the right key.
        let wrong_issuer = parse(&[
            "devicelab",
            "verify",
            json_path.to_str().unwrap(),
            "--publisher",
            envelope.to_str().unwrap(),
            "--publisher-key",
            &public,
            "--issuer",
            "Someone Else",
            "--json",
        ]);
        assert_eq!(run(wrong_issuer).await.unwrap(), 1);

        // A different key must be refused too.
        let wrong_key = parse(&[
            "devicelab",
            "verify",
            json_path.to_str().unwrap(),
            "--publisher",
            envelope.to_str().unwrap(),
            "--publisher-key",
            &devicelab_update_engine::public_key_for(&{
                let mut seed = [0u8; 32];
                seed.copy_from_slice(&[0x22u8; 32]);
                seed
            }),
            "--issuer",
            issuer,
            "--json",
        ]);
        assert_eq!(run(wrong_key).await.unwrap(), 1);

        // Without an envelope the report is unsigned, and unsigned is not a
        // failure of integrity: the command still succeeds on integrity alone.
        let unsigned = parse(&["devicelab", "verify", json_path.to_str().unwrap(), "--json"]);
        assert_eq!(run(unsigned).await.unwrap(), 0);

        // A modified report must not be signed at all.
        let report_text = std::fs::read_to_string(&json_path).unwrap();
        let mut tampered: serde_json::Value = serde_json::from_str(&report_text).unwrap();
        if let Some(object) = tampered.as_object_mut() {
            object.insert("fingerprint".to_owned(), serde_json::json!("deadbeef"));
        }
        let tampered_path = dir.path().join("tampered.json");
        std::fs::write(
            &tampered_path,
            serde_json::to_string_pretty(&tampered).unwrap(),
        )
        .unwrap();
        let refuse = parse(&[
            "devicelab",
            "sign-report",
            tampered_path.to_str().unwrap(),
            "--issuer",
            issuer,
            "--signing-key",
            &format!("@{}", key_file.display()),
        ]);
        assert_eq!(run(refuse).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn verify_detects_a_modified_report() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("reports");
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            out.to_str().unwrap(),
            "--format",
            "json",
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let json_path = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let original = std::fs::read_to_string(&json_path).unwrap();
        assert!(original.contains("PASS"));
        std::fs::write(&json_path, original.replacen("PASS", "FAIL", 1)).unwrap();

        let verify = parse(&["devicelab", "verify", json_path.to_str().unwrap()]);
        assert_eq!(run(verify).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn definitions_export_contains_every_builtin_test() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("definitions.json");
        let cli = parse(&["devicelab", "definitions", "--out", path.to_str().unwrap()]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value.as_array().unwrap().len(), definitions().len());
        assert!(
            value
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "battery.health")
        );
    }

    #[tokio::test]
    async fn pdf_and_xlsx_are_written_and_unknown_formats_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            dir.path().to_str().unwrap(),
            "--format",
            "pdf",
            "--format",
            "xlsx",
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);

        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        let pdf = entries
            .iter()
            .find(|path| path.extension().is_some_and(|extension| extension == "pdf"))
            .expect("a PDF was written");
        let xlsx = entries
            .iter()
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "xlsx")
            })
            .expect("an XLSX workbook was written");
        let pdf_bytes = std::fs::read(pdf).unwrap();
        let xlsx_bytes = std::fs::read(xlsx).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        assert!(pdf_bytes.len() > 1000);
        // XLSX is a ZIP container.
        assert_eq!(&xlsx_bytes[..2], b"PK");
        assert!(xlsx_bytes.len() > 1000);

        let invalid = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "healthy-laptop",
            "--out",
            dir.path().to_str().unwrap(),
            "--format",
            "docx",
        ]);
        let error = run(invalid).await.unwrap_err();
        assert!(matches!(error, CliError::Usage(_)));
        assert!(error.to_string().contains("unknown report format"));
    }

    #[tokio::test]
    async fn desktop_profile_does_not_invent_a_battery() {
        let dir = tempfile::tempdir().unwrap();
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "desktop",
            "--out",
            dir.path().to_str().unwrap(),
            "--format",
            "json",
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let json_path = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .unwrap();
        let report = load_report(&json_path).unwrap();
        let battery: Vec<&TestOutcome> = report
            .outcomes
            .iter()
            .filter(|outcome| outcome.component == Component::Battery)
            .collect();
        assert!(!battery.is_empty());
        assert!(
            battery
                .iter()
                .all(|outcome| outcome.status != TestStatus::Pass)
        );
    }

    #[tokio::test]
    async fn runs_command_lists_the_saved_run() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("devicelab.db");
        let cli = parse(&[
            "devicelab",
            "run",
            "--simulate",
            "worn-phone",
            "--out",
            dir.path().join("reports").to_str().unwrap(),
            "--format",
            "json",
            "--db",
            db.to_str().unwrap(),
        ]);
        assert_eq!(run(cli).await.unwrap(), 0);
        let list = parse(&["devicelab", "runs", "--db", db.to_str().unwrap()]);
        assert_eq!(run(list).await.unwrap(), 0);
    }

    #[test]
    fn raw_evidence_helper_hashes_payload() {
        let evidence = raw_evidence("x", "payload");
        assert_eq!(evidence.kind, EvidenceKind::RawValue);
        assert_eq!(evidence.sha256, sha256_hex(b"payload"));
    }

    // --- signed updates -------------------------------------------------

    fn sign_update_manifest(source: &str) -> (String, String) {
        use ed25519_dalek::Signer;
        let signing = ed25519_dalek::SigningKey::from_bytes(&[11u8; 32]);
        let signature =
            devicelab_update_engine::encode_hex(&signing.sign(source.as_bytes()).to_bytes());
        let public = devicelab_update_engine::encode_hex(signing.verifying_key().as_bytes());
        (signature, public)
    }

    fn update_manifest_source(sha256: &str, bytes: u64, releases: &[(&str, &str)]) -> String {
        let entries: Vec<serde_json::Value> = releases
            .iter()
            .map(|(version, channel)| {
                serde_json::json!({
                    "version": version,
                    "channel": channel,
                    "platform": "linux-aarch64",
                    "url": format!("https://updates.example/{version}.tar.gz"),
                    "bytes": bytes,
                    "sha256": sha256,
                })
            })
            .collect();
        serde_json::json!({
            "schema": 1,
            "updated": "2026-12-07",
            "releases": entries,
        })
        .to_string()
    }

    fn write_signed_manifest(dir: &Path, source: &str) -> (PathBuf, PathBuf, String) {
        let (signature, public) = sign_update_manifest(source);
        let manifest = dir.join("update.json");
        let sig = dir.join("update.json.sig");
        std::fs::write(&manifest, source).unwrap();
        std::fs::write(&sig, signature).unwrap();
        (manifest, sig, public)
    }

    #[tokio::test]
    async fn update_check_is_scriptable_and_channel_aware() {
        let dir = tempfile::tempdir().unwrap();
        let source = update_manifest_source(
            &"a".repeat(64),
            1024,
            &[("0.2.1", "stable"), ("0.3.0", "stable"), ("0.4.0", "beta")],
        );
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        let manifest = manifest.to_str().unwrap();
        let signature = signature.to_str().unwrap();

        // Stable client on 0.2.0: 0.4.0 is beta and must be invisible.
        let available = parse(&[
            "devicelab",
            "update",
            "check",
            manifest,
            "--signature",
            signature,
            "--key",
            &public,
            "--current",
            "0.2.0",
            "--platform",
            "linux-aarch64",
        ]);
        assert_eq!(run(available).await.unwrap(), 10);

        let beta = parse(&[
            "devicelab",
            "update",
            "check",
            manifest,
            "--signature",
            signature,
            "--key",
            &public,
            "--current",
            "0.3.0",
            "--channel",
            "beta",
            "--platform",
            "linux-aarch64",
        ]);
        assert_eq!(run(beta).await.unwrap(), 10);

        let current = parse(&[
            "devicelab",
            "update",
            "check",
            manifest,
            "--signature",
            signature,
            "--key",
            &public,
            "--current",
            "0.3.0",
            "--platform",
            "linux-aarch64",
        ]);
        assert_eq!(run(current).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn update_check_reports_a_blocked_jump() {
        let dir = tempfile::tempdir().unwrap();
        let source = serde_json::json!({
            "schema": 1,
            "releases": [{
                "version": "0.4.0",
                "channel": "stable",
                "platform": "linux-aarch64",
                "url": "https://updates.example/0.4.0.tar.gz",
                "bytes": 1024,
                "sha256": "b".repeat(64),
                "minimum_from": "0.2.0",
            }],
        })
        .to_string();
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        let blocked = parse(&[
            "devicelab",
            "update",
            "check",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--key",
            &public,
            "--current",
            "0.1.0",
            "--platform",
            "linux-aarch64",
        ]);
        assert_eq!(run(blocked).await.unwrap(), 11);
    }

    #[tokio::test]
    async fn update_verification_rejects_a_modified_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let source = update_manifest_source(&"c".repeat(64), 512, &[("0.3.0", "stable")]);
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        std::fs::write(&manifest, source.replace("0.3.0", "0.3.1")).unwrap();

        let verify = parse(&[
            "devicelab",
            "update",
            "verify",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--key",
            &public,
        ]);
        let error = run(verify).await.unwrap_err();
        assert!(matches!(
            error,
            CliError::Update(devicelab_update_engine::UpdateError::InvalidSignature(_))
        ));
    }

    #[tokio::test]
    async fn update_requires_a_key_when_none_is_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let source = update_manifest_source(&"d".repeat(64), 512, &[("0.3.0", "stable")]);
        let (manifest, signature, _public) = write_signed_manifest(dir.path(), &source);
        let check = parse(&[
            "devicelab",
            "update",
            "check",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--current",
            "0.2.0",
        ]);
        let error = run(check).await.unwrap_err();
        assert!(matches!(error, CliError::Usage(_)));
        assert!(error.to_string().contains("no release key is pinned"));
    }

    #[tokio::test]
    async fn update_artifact_must_match_the_signed_hash() {
        let dir = tempfile::tempdir().unwrap();
        let content = b"devicelab release artifact";
        let digest = sha256_hex(content);
        let source = update_manifest_source(&digest, content.len() as u64, &[("0.3.0", "stable")]);
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        let artifact = dir.path().join("artifact.tar.gz");
        std::fs::write(&artifact, content).unwrap();

        let verify = parse(&[
            "devicelab",
            "update",
            "verify-artifact",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--key",
            &public,
            "--version",
            "0.3.0",
            "--platform",
            "linux-aarch64",
            "--file",
            artifact.to_str().unwrap(),
        ]);
        assert_eq!(run(verify).await.unwrap(), 0);

        // Same length, different content: only the hash can catch this.
        let mut tampered = content.to_vec();
        let last = tampered.len() - 1;
        tampered[last] = b'T';
        std::fs::write(&artifact, &tampered).unwrap();
        let verify = parse(&[
            "devicelab",
            "update",
            "verify-artifact",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--key",
            &public,
            "--version",
            "0.3.0",
            "--platform",
            "linux-aarch64",
            "--file",
            artifact.to_str().unwrap(),
        ]);
        assert_eq!(run(verify).await.unwrap(), 3);
    }

    #[tokio::test]
    async fn update_trust_reports_the_embedded_state() {
        let trust = parse(&["devicelab", "update", "trust", "--json"]);
        assert_eq!(run(trust).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn update_keygen_writes_one_owner_only_seed_that_can_sign() {
        let dir = tempfile::tempdir().unwrap();
        let seed_file = dir.path().join("release.seed");

        let keygen = parse(&[
            "devicelab",
            "update",
            "keygen",
            "--out",
            seed_file.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(run(keygen).await.unwrap(), 0);

        let text = std::fs::read_to_string(&seed_file).unwrap();
        let seed: [u8; 32] = devicelab_update_engine::decode_hex(&text, "seed")
            .unwrap()
            .try_into()
            .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&seed_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // A second run must refuse and leave the first key byte-identical.
        let again = parse(&[
            "devicelab",
            "update",
            "keygen",
            "--out",
            seed_file.to_str().unwrap(),
        ]);
        assert!(matches!(
            run(again).await,
            Err(CliError::Update(
                devicelab_update_engine::UpdateError::KeyFile(_)
            ))
        ));
        assert_eq!(std::fs::read_to_string(&seed_file).unwrap(), text);

        let source = update_manifest_source(&"b".repeat(64), 2048, &[("0.3.0", "stable")]);
        let manifest = dir.path().join("update.json");
        std::fs::write(&manifest, &source).unwrap();
        let sign = parse(&[
            "devicelab",
            "update",
            "sign",
            manifest.to_str().unwrap(),
            "--key-file",
            seed_file.to_str().unwrap(),
        ]);
        assert_eq!(run(sign).await.unwrap(), 0);

        let signature = std::fs::read_to_string(dir.path().join("update.json.sig")).unwrap();
        devicelab_update_engine::verify_manifest(
            source.as_bytes(),
            signature.trim(),
            &devicelab_update_engine::public_key_for(&seed),
        )
        .unwrap();
    }

    #[tokio::test]
    async fn update_keygen_rejects_a_missing_parent_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing/release.seed");
        let keygen = parse(&[
            "devicelab",
            "update",
            "keygen",
            "--out",
            path.to_str().unwrap(),
        ]);
        assert!(matches!(run(keygen).await, Err(CliError::Usage(_))));
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn update_sign_writes_a_signature_the_verifier_accepts() {
        let dir = tempfile::tempdir().unwrap();
        let source = update_manifest_source(&"b".repeat(64), 2048, &[("0.3.0", "stable")]);
        let manifest = dir.path().join("update.json");
        std::fs::write(&manifest, &source).unwrap();
        let key_file = dir.path().join("release.key");
        std::fs::write(&key_file, "0b".repeat(32)).unwrap();

        let sign = parse(&[
            "devicelab",
            "update",
            "sign",
            manifest.to_str().unwrap(),
            "--key-file",
            key_file.to_str().unwrap(),
        ]);
        assert_eq!(run(sign).await.unwrap(), 0);

        let signature_path = dir.path().join("update.json.sig");
        let signature = std::fs::read_to_string(&signature_path).unwrap();
        let public = devicelab_update_engine::public_key_for(&[11u8; 32]);
        devicelab_update_engine::verify_manifest(source.as_bytes(), signature.trim(), &public)
            .unwrap();
    }

    #[tokio::test]
    async fn update_sign_rejects_a_key_of_the_wrong_length() {
        let dir = tempfile::tempdir().unwrap();
        let source = update_manifest_source(&"b".repeat(64), 2048, &[("0.3.0", "stable")]);
        let manifest = dir.path().join("update.json");
        std::fs::write(&manifest, &source).unwrap();
        let key_file = dir.path().join("short.key");
        std::fs::write(&key_file, "0b0b").unwrap();
        let sign = parse(&[
            "devicelab",
            "update",
            "sign",
            manifest.to_str().unwrap(),
            "--key-file",
            key_file.to_str().unwrap(),
        ]);
        assert!(matches!(run(sign).await, Err(CliError::Usage(_))));
        assert!(!dir.path().join("update.json.sig").exists());
    }

    // --- portable install ----------------------------------------------

    /// Write a real release tarball and return its path, length and hash.
    fn release_tarball(dir: &Path, name: &str, binary: &[u8]) -> (PathBuf, u64, String) {
        let path = dir.join(name);
        let file = std::fs::File::create(&path).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(binary.len() as u64);
        builder
            .append_data(&mut header, "devicelab", binary)
            .unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let digest = sha256_hex(&bytes);
        (path, bytes.len() as u64, digest)
    }

    fn install_manifest(releases: &[(&str, &str, u64, &str)]) -> String {
        let entries: Vec<serde_json::Value> = releases
            .iter()
            .map(|(version, platform, bytes, sha256)| {
                serde_json::json!({
                    "version": version,
                    "channel": "stable",
                    "platform": platform,
                    "url": format!("https://updates.example/{version}-{platform}.tar.gz"),
                    "bytes": bytes,
                    "sha256": sha256,
                })
            })
            .collect();
        serde_json::json!({
            "schema": 1,
            "updated": "2026-12-08",
            "releases": entries,
        })
        .to_string()
    }

    #[tokio::test]
    async fn update_install_history_and_rollback_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let (old_archive, old_bytes, old_sha) =
            release_tarball(dir.path(), "0.3.0.tar.gz", b"binary-three");
        let (new_archive, new_bytes, new_sha) =
            release_tarball(dir.path(), "0.4.0.tar.gz", b"binary-four");
        let source = install_manifest(&[
            ("0.3.0", "linux-aarch64", old_bytes, &old_sha),
            ("0.4.0", "linux-aarch64", new_bytes, &new_sha),
        ]);
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        let root = dir.path().join("root");

        for (version, archive) in [("0.3.0", &old_archive), ("0.4.0", &new_archive)] {
            let install = parse(&[
                "devicelab",
                "update",
                "install",
                manifest.to_str().unwrap(),
                "--signature",
                signature.to_str().unwrap(),
                "--key",
                &public,
                "--version",
                version,
                "--platform",
                "linux-aarch64",
                "--archive",
                archive.to_str().unwrap(),
                "--root",
                root.to_str().unwrap(),
            ]);
            assert_eq!(run(install).await.unwrap(), 0);
        }
        assert_eq!(
            std::fs::read(root.join("versions/0.4.0/devicelab")).unwrap(),
            b"binary-four"
        );

        let history = parse(&[
            "devicelab",
            "update",
            "history",
            "--root",
            root.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(run(history).await.unwrap(), 0);
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("install.json")).unwrap())
                .unwrap();
        assert_eq!(stored["current"], "0.4.0");
        assert_eq!(stored["previous"], "0.3.0");
        assert_eq!(stored["events"].as_array().unwrap().len(), 2);

        let rollback = parse(&[
            "devicelab",
            "update",
            "rollback",
            "--root",
            root.to_str().unwrap(),
        ]);
        assert_eq!(run(rollback).await.unwrap(), 0);
        let stored: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("install.json")).unwrap())
                .unwrap();
        assert_eq!(stored["current"], "0.3.0");
        assert_eq!(stored["previous"], "0.4.0");
    }

    #[tokio::test]
    async fn update_install_refuses_a_tampered_artifact() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, bytes, _sha) = release_tarball(dir.path(), "0.3.0.tar.gz", b"binary");
        let source = install_manifest(&[("0.3.0", "linux-aarch64", bytes, &"e".repeat(64))]);
        let (manifest, signature, public) = write_signed_manifest(dir.path(), &source);
        let root = dir.path().join("root");
        let install = parse(&[
            "devicelab",
            "update",
            "install",
            manifest.to_str().unwrap(),
            "--signature",
            signature.to_str().unwrap(),
            "--key",
            &public,
            "--version",
            "0.3.0",
            "--platform",
            "linux-aarch64",
            "--archive",
            archive.to_str().unwrap(),
            "--root",
            root.to_str().unwrap(),
        ]);
        let error = run(install).await.unwrap_err();
        assert!(matches!(
            error,
            CliError::Update(devicelab_update_engine::UpdateError::Install(_))
        ));
        assert!(!root.join("install.json").exists());
    }

    #[test]
    fn platform_is_reported() {
        let (provider, simulation) = make_provider(&Some("desktop".to_owned())).unwrap();
        assert!(simulation);
        assert_eq!(provider.platform(), Platform::Linux);
    }
}
