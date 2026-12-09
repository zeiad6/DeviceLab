//! Local HTTP API and the embedded operator UI.
//!
//! The server is read-only by design: inspections are started from the CLI, and
//! this process exposes what the database already holds. It binds to loopback
//! by default, serves a single self-contained HTML page, and refuses to read a
//! report file that is not inside the configured report directory — the
//! database path column is data, not a capability.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use devicelab_database::{BenchmarkRow, Database, DbError, RunDetail, RunRow, StoredReport};
use devicelab_i18n::{Catalogue, Coverage, TextDirection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::compression::CompressionLayer;

/// Version of the HTTP contract.
pub const API_VERSION: u32 = 1;

/// The console is three embedded files so the binary needs no asset directory.
pub const UI_HTML: &str = include_str!("../ui/index.html");
pub const UI_CSS: &str = include_str!("../ui/app.css");
pub const UI_JS: &str = include_str!("../ui/app.js");
pub const BRAND_MARK: &str = include_str!("../../../assets/branding/mark.svg");
pub const BRAND_FAVICON: &str = include_str!("../../../assets/branding/favicon.svg");

/// No inline script or style is allowed: the console externalises both, so a
/// stored device string can never become executable markup.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self'; img-src 'self' data:; connect-src 'self'; \
     font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; \
     frame-ancestors 'none'";

/// Policy for stored report HTML, which is less trusted than the console.
///
/// A report is a file on disk: an operator, another tool, or a bug in the
/// writer could place hand-crafted HTML in the reports directory. The
/// `sandbox` directive gives it an opaque origin and blocks script, forms and
/// navigation, so such a file can be read but not run against the console's
/// origin. Inline style stays allowed because the writer embeds its own
/// stylesheet; images and fonts are limited to `data:` for the same reason.
const REPORT_CONTENT_SECURITY_POLICY: &str = "sandbox; default-src 'none'; \
     style-src 'unsafe-inline'; img-src data:; font-src data:; \
     base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("database: {0}")]
    Database(#[from] DbError),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
    #[error("localisation: {0}")]
    I18n(#[from] devicelab_i18n::I18nError),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("refused: {0}")]
    Forbidden(String),
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error(
        "refusing to bind {0}: the console has no authentication and is \
         loopback-only"
    )]
    NonLoopback(std::net::SocketAddr),
    #[error("the database lock was poisoned by a previous panic")]
    LockPoisoned,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::BadRequest(_) | Self::NonLoopback(_) => StatusCode::BAD_REQUEST,
            Self::Database(_) | Self::Io(_) | Self::I18n(_) | Self::LockPoisoned => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let message = match self {
            // SQL text and filesystem paths stay in the log, not in the reply.
            Self::Database(_) => "database error".to_owned(),
            Self::Io(_) => "file error".to_owned(),
            other => other.to_string(),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

struct Inner {
    db: Mutex<Database>,
    /// Rendered messages per locale. Fluent's bundle is not `Sync`, so the
    /// server materialises strings once at startup instead of sharing it.
    messages: BTreeMap<String, BTreeMap<String, String>>,
    directions: BTreeMap<String, TextDirection>,
    locales: Vec<Coverage>,
    reports_dir: Option<PathBuf>,
    started: Instant,
    db_label: String,
    capabilities: Capabilities,
}

/// Which optional external helpers this build can actually invoke. Reported by
/// the console so a missing tool is a visible gap rather than a silent failure.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Capabilities {
    pub smartctl: bool,
    pub chromium: bool,
    pub llama_server: bool,
    pub pdf_native: bool,
    pub real_hardware: bool,
}

fn find_in_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(name);
        candidate.is_file()
    })
}

impl Capabilities {
    /// Probe the environment once. This reads `PATH` only; it never executes a
    /// helper to decide whether the helper exists.
    fn probe() -> Self {
        Self {
            smartctl: find_in_path("smartctl"),
            chromium: find_in_path("chromium")
                || find_in_path("chromium-browser")
                || find_in_path("google-chrome")
                || find_in_path("google-chrome-stable"),
            llama_server: find_in_path("llama-server") || find_in_path("llama-server.exe"),
            // The native PDF writer is compiled in, so this is a build fact.
            pdf_native: true,
            real_hardware: cfg!(target_os = "linux"),
        }
    }
}

/// Shared server state. Cheap to clone; the database is behind one mutex
/// because `rusqlite::Connection` is not `Sync`.
#[derive(Clone)]
pub struct ApiState {
    inner: Arc<Inner>,
}

impl ApiState {
    /// # Errors
    /// Fails when the embedded locale catalogue does not parse.
    pub fn new(
        db: Database,
        db_label: impl Into<String>,
        reports_dir: Option<PathBuf>,
    ) -> Result<Self, ApiError> {
        let catalogue = Catalogue::load()?;
        let locales = catalogue.all_coverage();
        let mut messages = BTreeMap::new();
        let mut directions = BTreeMap::new();
        for locale in &locales {
            messages.insert(locale.code.clone(), catalogue.messages(&locale.code));
            directions.insert(locale.code.clone(), locale.direction);
        }
        Ok(Self {
            inner: Arc::new(Inner {
                db: Mutex::new(db),
                messages,
                directions,
                locales,
                reports_dir,
                started: Instant::now(),
                db_label: db_label.into(),
                capabilities: Capabilities::probe(),
            }),
        })
    }

    /// Open a database file and prepare the state.
    ///
    /// # Errors
    /// Fails when the database cannot be opened or migrated.
    pub fn open(path: impl AsRef<Path>, reports_dir: Option<PathBuf>) -> Result<Self, ApiError> {
        let path = path.as_ref();
        let db = Database::open(path)?;
        Self::new(db, path.display().to_string(), reports_dir)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Database>, ApiError> {
        self.inner.db.lock().map_err(|_| ApiError::LockPoisoned)
    }
}

pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/summary", get(summary))
        .route("/api/runs", get(runs))
        .route("/api/runs/{run_id}", get(run_detail))
        .route("/api/runs/{run_id}/reports", get(run_reports))
        .route("/api/benchmarks", get(benchmarks))
        .route("/api/system", get(system))
        .route("/api/reports/{report_id}/{format}", get(report_file))
        .route("/api/definitions", get(definitions))
        .route("/api/locales", get(locales))
        .route("/api/i18n/{locale}", get(i18n))
        .route("/app.css", get(stylesheet))
        .route("/app.js", get(script))
        .route("/brand/mark.svg", get(mark))
        .route("/brand/favicon.svg", get(favicon))
        .fallback(spa)
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// Serve until the process is stopped.
///
/// # Errors
/// Fails when the address cannot be bound.
/// Binds the console and serves until the process ends.
///
/// The console has no authentication, so this refuses anything that is not a
/// loopback address. The check lives here rather than only in the CLI so a
/// library caller cannot expose the read-only API to a network; the CLI keeps
/// its own guard for a clearer message before a listener is attempted.
pub async fn serve(state: ApiState, address: std::net::SocketAddr) -> Result<(), ApiError> {
    if !address.ip().is_loopback() {
        return Err(ApiError::NonLoopback(address));
    }
    let listener = tokio::net::TcpListener::bind(address).await?;
    let app = router(state).layer(middleware::from_fn(move |request, next| async move {
        local_request_guard(request, next, address).await
    }));
    axum::serve(listener, app).await?;
    Ok(())
}

async fn local_request_guard(
    request: Request<Body>,
    next: Next,
    address: std::net::SocketAddr,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !host_allowed(host, address) {
        return (StatusCode::FORBIDDEN, "invalid host").into_response();
    }
    if let Some(origin_value) = request.headers().get(header::ORIGIN) {
        let origin = origin_value.to_str().unwrap_or("");
        if !origin_allowed(origin, address) {
            return (StatusCode::FORBIDDEN, "invalid origin").into_response();
        }
    }
    next.run(request).await
}

fn host_allowed(host: &str, address: std::net::SocketAddr) -> bool {
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    let port = address.port();
    let mut allowed = vec![
        "127.0.0.1".to_owned(),
        "localhost".to_owned(),
        "[::1]".to_owned(),
        "::1".to_owned(),
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        format!("::1:{port}"),
    ];
    let ip = address.ip().to_string();
    if address.ip().is_ipv4() {
        allowed.push(ip.clone());
        allowed.push(format!("{ip}:{port}"));
    } else {
        let bracketed = format!("[{ip}]");
        allowed.push(bracketed.clone());
        allowed.push(format!("{bracketed}:{port}"));
    }
    allowed.iter().any(|candidate| candidate == &host)
}

fn origin_allowed(origin: &str, address: std::net::SocketAddr) -> bool {
    let origin = origin.trim().to_ascii_lowercase();
    let port = address.port();
    let mut allowed = vec![
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        format!("http://[::1]:{port}"),
    ];
    if port == 80 {
        allowed.extend([
            "http://127.0.0.1".to_owned(),
            "http://localhost".to_owned(),
            "http://[::1]".to_owned(),
        ]);
    }
    let ip = address.ip().to_string();
    if address.ip().is_ipv4() {
        allowed.push(format!("http://{ip}:{port}"));
    } else {
        allowed.push(format!("http://[{ip}]:{port}"));
    }
    allowed.iter().any(|candidate| candidate == &origin)
}

async fn security_headers(request: Request<Body>, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(CONTENT_SECURITY_POLICY));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response
}

async fn spa(uri: Uri) -> Response {
    if uri.path().starts_with("/api/") {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "unknown endpoint" })),
        )
            .into_response();
    }
    asset(UI_HTML, "text/html; charset=utf-8")
}

/// One embedded asset with an explicit type. `no-store` keeps a rebuilt binary
/// from serving the previous console out of a browser cache.
fn asset(body: &'static str, content_type: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        body,
    )
        .into_response()
}

async fn stylesheet() -> Response {
    asset(UI_CSS, "text/css; charset=utf-8")
}

async fn script() -> Response {
    asset(UI_JS, "text/javascript; charset=utf-8")
}

async fn mark() -> Response {
    asset(BRAND_MARK, "image/svg+xml")
}

async fn favicon() -> Response {
    asset(BRAND_FAVICON, "image/svg+xml")
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct Health {
    product: &'static str,
    version: &'static str,
    api: u32,
    status: &'static str,
    uptime_secs: u64,
    database: String,
    schema_version: Option<u32>,
    reports_dir: Option<String>,
}

async fn health(State(state): State<ApiState>) -> Result<Json<Health>, ApiError> {
    let schema_version = {
        let db = state.lock()?;
        db.schema_version().ok()
    };
    Ok(Json(Health {
        product: "DeviceLab",
        version: env!("CARGO_PKG_VERSION"),
        api: API_VERSION,
        status: "ok",
        uptime_secs: state.inner.started.elapsed().as_secs(),
        database: state.inner.db_label.clone(),
        schema_version,
        reports_dir: state
            .inner
            .reports_dir
            .as_ref()
            .map(|path| path.display().to_string()),
    }))
}

#[derive(Debug, Serialize)]
struct TableCount {
    table: &'static str,
    rows: i64,
}

#[derive(Debug, Serialize)]
struct Summary {
    product: &'static str,
    version: &'static str,
    tables: Vec<TableCount>,
    latest_run: Option<RunRow>,
    audit_valid: Option<bool>,
    locales: usize,
    tests: usize,
}

async fn summary(State(state): State<ApiState>) -> Result<Json<Summary>, ApiError> {
    let tables = {
        let db = state.lock()?;
        let mut counts = Vec::new();
        for table in [
            "devices",
            "test_runs",
            "test_results",
            "measurements",
            "health_assessments",
            "reports",
            "audit_logs",
            "benchmark_records",
        ] {
            counts.push(TableCount {
                table,
                rows: db.count_rows(table)?,
            });
        }
        let latest_run = db.list_runs(1)?.into_iter().next();
        let audit_valid = db.verify_audit_chain().ok().map(|report| report.valid);
        (counts, latest_run, audit_valid)
    };
    Ok(Json(Summary {
        product: "DeviceLab",
        version: env!("CARGO_PKG_VERSION"),
        tables: tables.0,
        latest_run: tables.1,
        audit_valid: tables.2,
        locales: state.inner.locales.len(),
        tests: devicelab_diagnostic_core::definitions().len(),
    }))
}

#[derive(Debug, Deserialize)]
struct RunQuery {
    limit: Option<u32>,
}

async fn runs(
    State(state): State<ApiState>,
    query: Result<Query<RunQuery>, QueryRejection>,
) -> Result<Json<Vec<RunRow>>, ApiError> {
    let limit = query
        .map(|Query(query)| query.limit.unwrap_or(20).clamp(1, 200))
        .map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let runs = state.lock()?.list_runs(limit)?;
    Ok(Json(runs))
}

async fn run_reports(
    State(state): State<ApiState>,
    UrlPath(run_id): UrlPath<String>,
) -> Result<Json<Vec<StoredReport>>, ApiError> {
    if !valid_run_id(&run_id) {
        return Err(ApiError::BadRequest("malformed run id".to_owned()));
    }
    Ok(Json(state.lock()?.list_reports(&run_id)?))
}

fn valid_run_id(run_id: &str) -> bool {
    run_id.len() <= 64
        && !run_id.is_empty()
        && run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

async fn run_detail(
    State(state): State<ApiState>,
    UrlPath(run_id): UrlPath<String>,
) -> Result<Json<RunDetail>, ApiError> {
    if !valid_run_id(&run_id) {
        return Err(ApiError::BadRequest("malformed run id".to_owned()));
    }
    let detail = state
        .lock()?
        .run_detail(&run_id)?
        .ok_or_else(|| ApiError::NotFound("no such run".to_owned()))?;
    Ok(Json(detail))
}

#[derive(Debug, Deserialize)]
struct BenchmarkQuery {
    limit: Option<u32>,
}

async fn benchmarks(
    State(state): State<ApiState>,
    query: Result<Query<BenchmarkQuery>, QueryRejection>,
) -> Result<Json<Vec<BenchmarkRow>>, ApiError> {
    let limit = query
        .map(|Query(query)| query.limit.unwrap_or(50).clamp(1, 500))
        .map_err(|error| ApiError::BadRequest(error.body_text()))?;
    Ok(Json(state.lock()?.list_benchmarks(limit)?))
}

#[derive(Debug, Serialize)]
struct PlatformSupport {
    code: &'static str,
    adapter: bool,
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct SystemInfo {
    product: &'static str,
    version: &'static str,
    api: u32,
    developer: &'static str,
    website: &'static str,
    licence: &'static str,
    os: &'static str,
    arch: &'static str,
    build_profile: &'static str,
    capabilities: Capabilities,
    platforms: Vec<PlatformSupport>,
    tests: usize,
    locales: usize,
}

async fn system(State(state): State<ApiState>) -> Json<SystemInfo> {
    Json(SystemInfo {
        product: "DeviceLab",
        version: env!("CARGO_PKG_VERSION"),
        api: API_VERSION,
        developer: "ZeidexSoft",
        website: "https://zeidexsoft.com",
        licence: "Apache-2.0",
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        build_profile: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        capabilities: state.inner.capabilities,
        platforms: vec![
            PlatformSupport {
                code: "LINUX",
                adapter: cfg!(target_os = "linux"),
                status: if cfg!(target_os = "linux") {
                    "verified_on_this_host"
                } else {
                    "compiled_out"
                },
            },
            PlatformSupport {
                code: "WINDOWS",
                adapter: cfg!(target_os = "windows"),
                status: if cfg!(target_os = "windows") {
                    "adapter_present"
                } else {
                    "compiled_out"
                },
            },
            PlatformSupport {
                code: "MACOS",
                adapter: cfg!(target_os = "macos"),
                status: if cfg!(target_os = "macos") {
                    "adapter_present"
                } else {
                    "compiled_out"
                },
            },
        ],
        tests: devicelab_diagnostic_core::definitions().len(),
        locales: state.inner.locales.len(),
    })
}

async fn report_file(
    State(state): State<ApiState>,
    UrlPath((report_id, format)): UrlPath<(String, String)>,
) -> Result<Response, ApiError> {
    let content_type = match format.as_str() {
        "json" => "application/json",
        "html" => "text/html; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "pdf" => "application/pdf",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => return Err(ApiError::BadRequest("unsupported format".to_owned())),
    };
    let report = state
        .lock()?
        .find_report(&report_id, &format)?
        .ok_or_else(|| ApiError::NotFound("no such report rendition".to_owned()))?;
    let stored = report
        .path
        .ok_or_else(|| ApiError::NotFound("the rendition has no file".to_owned()))?;
    let root = state.inner.reports_dir.as_ref().ok_or_else(|| {
        ApiError::Forbidden("no report directory is configured on this server".to_owned())
    })?;
    let root = std::fs::canonicalize(root)?;
    let file = std::fs::canonicalize(&stored)?;
    if !file.starts_with(&root) {
        return Err(ApiError::Forbidden(
            "the stored path is outside the configured report directory".to_owned(),
        ));
    }
    let bytes = tokio::fs::read(&file).await?;
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("report");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("inline; filename=\"{name}\""))
            .unwrap_or(HeaderValue::from_static("inline")),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if format == "html" {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(REPORT_CONTENT_SECURITY_POLICY),
        );
    }
    Ok((StatusCode::OK, headers, bytes).into_response())
}

async fn definitions() -> Json<serde_json::Value> {
    Json(json!(devicelab_diagnostic_core::definitions()))
}

#[derive(Debug, Serialize)]
struct LocalePayload {
    code: String,
    direction: TextDirection,
    coverage: Option<Coverage>,
    messages: std::collections::BTreeMap<String, String>,
}

async fn locales(State(state): State<ApiState>) -> Json<Vec<Coverage>> {
    Json(state.inner.locales.clone())
}

async fn i18n(
    State(state): State<ApiState>,
    UrlPath(locale): UrlPath<String>,
) -> Result<Json<LocalePayload>, ApiError> {
    let messages = state
        .inner
        .messages
        .get(&locale)
        .ok_or_else(|| ApiError::NotFound(format!("unknown locale '{locale}'")))?;
    let direction = state
        .inner
        .directions
        .get(&locale)
        .copied()
        .unwrap_or(TextDirection::Ltr);
    let coverage = state
        .inner
        .locales
        .iter()
        .find(|candidate| candidate.code == locale)
        .cloned();
    Ok(Json(LocalePayload {
        code: locale,
        direction,
        coverage,
        messages: messages.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use devicelab_common::{Platform, TestOutcome};
    use devicelab_database::{DeviceRecord, ReportRecord, RunRecord};
    use tower::ServiceExt;
    use uuid::Uuid;

    fn state() -> (ApiState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let state = ApiState::new(db, "memory", Some(dir.path().to_path_buf())).unwrap();
        (state, dir)
    }

    fn seeded_state() -> (ApiState, tempfile::TempDir, Uuid) {
        let (state, dir) = state();
        let run_id = Uuid::new_v4();
        let now = chrono::Utc::now();
        let record = RunRecord {
            run_id,
            device: DeviceRecord {
                manufacturer: Some("Test".to_owned()),
                model: Some("Laptop".to_owned()),
                serial_redacted: None,
                platform: Platform::Linux.as_str().to_owned(),
                device_class: "laptop".to_owned(),
                os_version: "test".to_owned(),
            },
            mode: "standard".to_owned(),
            started_at: now,
            finished_at: now,
            cancelled: false,
            aborted_reason: None,
            orchestrator_version: "test".to_owned(),
            coverage: 0.5,
            outcomes: Vec::<TestOutcome>::new(),
        };
        state.lock().unwrap().save_run(&record).unwrap();
        (state, dir, run_id)
    }

    async fn get(state: &ApiState, uri: &str) -> (StatusCode, String) {
        let response = router(state.clone())
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn the_ui_is_served_at_the_root() {
        let (state, _dir) = state();
        let (status, body) = get(&state, "/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("DeviceLab"));
        assert!(body.contains("<!doctype html") || body.contains("<!DOCTYPE html"));
    }

    #[tokio::test]
    async fn unknown_api_paths_are_json_404() {
        let (state, _dir) = state();
        let (status, body) = get(&state, "/api/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("unknown endpoint"));
    }

    #[tokio::test]
    async fn health_reports_the_schema_and_version() {
        let (state, _dir) = state();
        let (status, body) = get(&state, "/api/health").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"api\":1"));
        assert!(body.contains("\"product\":\"DeviceLab\""));
        assert!(body.contains("schema_version"));
    }

    #[tokio::test]
    async fn summary_counts_real_rows() {
        let (state, _dir, _run) = seeded_state();
        let (status, body) = get(&state, "/api/summary").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        let runs = value["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["table"] == "test_runs")
            .unwrap();
        assert_eq!(runs["rows"], 1);
        assert!(value["latest_run"]["id"].is_string());
        // Per-run counters come from the database, not from the UI inventing them.
        assert!(value["latest_run"]["results"].is_i64());
        assert!(value["latest_run"]["issues"].is_i64());
        assert_eq!(value["locales"], 16);
    }

    #[tokio::test]
    async fn runs_respects_the_limit_parameter() {
        let (state, _dir, _run) = seeded_state();
        let (status, body) = get(&state, "/api/runs?limit=1").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value.as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn arabic_direction_and_messages_are_served() {
        let (state, _dir) = state();
        let (status, body) = get(&state, "/api/i18n/ar").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["direction"], "rtl");
        assert!(
            value["messages"]["nav-dashboard"]
                .as_str()
                .unwrap()
                .chars()
                .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
        );
    }

    #[tokio::test]
    async fn unknown_locales_are_404() {
        let (state, _dir) = state();
        let (status, _) = get(&state, "/api/i18n/xx").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn the_catalogue_is_served() {
        let (state, _dir) = state();
        let (status, body) = get(&state, "/api/definitions").await;
        assert_eq!(status, StatusCode::OK);
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(value.as_array().unwrap().len() >= 15);
    }

    #[tokio::test]
    async fn a_report_outside_the_root_is_refused() {
        let (state, dir, run_id) = seeded_state();
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("secret.json");
        std::fs::write(&file, b"{}").unwrap();
        let report_id = Uuid::new_v4();
        state
            .lock()
            .unwrap()
            .save_report(&ReportRecord {
                id: report_id,
                run_id,
                format: "json".to_owned(),
                path: Some(file.display().to_string()),
                sha256: "0".repeat(64),
                fingerprint: "0".repeat(64),
            })
            .unwrap();
        let (status, body) = get(&state, &format!("/api/reports/{report_id}/json")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(!dir.path().join("secret.json").exists());
    }

    #[tokio::test]
    async fn a_report_inside_the_root_is_served_with_its_type() {
        let (state, dir, run_id) = seeded_state();
        let file = dir.path().join("report.json");
        std::fs::write(&file, br#"{"schema":1}"#).unwrap();
        let report_id = Uuid::new_v4();
        state
            .lock()
            .unwrap()
            .save_report(&ReportRecord {
                id: report_id,
                run_id,
                format: "json".to_owned(),
                path: Some(file.display().to_string()),
                sha256: "0".repeat(64),
                fingerprint: "0".repeat(64),
            })
            .unwrap();
        let response = router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/reports/{report_id}/json"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(&body[..], br#"{"schema":1}"#);
    }

    #[tokio::test]
    async fn report_html_is_served_under_a_sandbox_policy() {
        let (state, dir, run_id) = seeded_state();
        let file = dir.path().join("report.html");
        std::fs::write(
            &file,
            b"<!doctype html><style>body{color:#111}</style><script>document.title='pwned'</script>",
        )
        .unwrap();
        let report_id = Uuid::new_v4();
        state
            .lock()
            .unwrap()
            .save_report(&ReportRecord {
                id: report_id,
                run_id,
                format: "html".to_owned(),
                path: Some(file.display().to_string()),
                sha256: "0".repeat(64),
                fingerprint: "0".repeat(64),
            })
            .unwrap();

        let response = router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/api/reports/{report_id}/html"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        assert!(policy.starts_with("sandbox;"), "{policy}");
        assert!(
            !policy.contains("script-src"),
            "stored HTML must not be granted a script source: {policy}"
        );
        assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[tokio::test]
    async fn serve_refuses_to_bind_a_network_address() {
        let (state, _dir) = state();
        for bind in ["0.0.0.0:0", "[::]:0"] {
            let address: std::net::SocketAddr = bind.parse().unwrap();
            let error = serve(state.clone(), address)
                .await
                .expect_err("a non-loopback bind must be refused");
            match error {
                ApiError::NonLoopback(got) => assert_eq!(got, address),
                other => panic!("expected NonLoopback for {bind}, got {other:?}"),
            }
        }
        let message = ApiError::NonLoopback("0.0.0.0:8080".parse().unwrap()).to_string();
        assert!(message.contains("loopback-only"), "{message}");
    }

    #[test]
    fn local_request_guard_accepts_only_loopback_hosts_and_origins() {
        let address: std::net::SocketAddr = "127.0.0.1:7717".parse().unwrap();
        for host in [
            "127.0.0.1",
            "localhost",
            "LOCALHOST:7717",
            "127.0.0.1:7717",
            "[::1]:7717",
        ] {
            assert!(
                host_allowed(host, address),
                "host should be allowed: {host}"
            );
        }
        for host in [
            "evil.example",
            "evil.example:7717",
            "127.0.0.1:7718",
            "localhost.evil.example",
            "localhost.evil.example:7717",
            "",
        ] {
            assert!(
                !host_allowed(host, address),
                "host should be rejected: {host}"
            );
        }
        assert!(origin_allowed("http://127.0.0.1:7717", address));
        assert!(origin_allowed("http://localhost:7717", address));
        assert!(!origin_allowed("https://evil.example", address));
        assert!(!origin_allowed(
            "http://127.0.0.1.evil.example:7717",
            address
        ));
        assert!(!origin_allowed("http://127.0.0.1:7718", address));
        assert!(!origin_allowed("null", address));
    }

    #[tokio::test]
    async fn security_headers_are_present() {
        let (state, _dir) = state();
        let response = router(state)
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        assert!(policy.contains("script-src 'self'"), "{policy}");
        assert!(
            !policy.contains("unsafe-inline"),
            "the console needs no inline exemption: {policy}"
        );
        assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
    }
}
