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
use axum::http::{HeaderValue, Request, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use devicelab_database::{Database, DbError, RunRow, StoredReport};
use devicelab_i18n::{Catalogue, Coverage, TextDirection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::compression::CompressionLayer;

/// Version of the HTTP contract.
pub const API_VERSION: u32 = 1;

/// The whole UI is one file so the binary has no runtime asset directory.
pub const UI_HTML: &str = include_str!("../ui/index.html");

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; \
     font-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'none'";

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
    #[error("the database lock was poisoned by a previous panic")]
    LockPoisoned,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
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
        .route("/api/runs/{run_id}/reports", get(run_reports))
        .route("/api/reports/{report_id}/{format}", get(report_file))
        .route("/api/definitions", get(definitions))
        .route("/api/locales", get(locales))
        .route("/api/i18n/{locale}", get(i18n))
        .fallback(spa)
        .layer(middleware::from_fn(security_headers))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// Serve until the process is stopped.
///
/// # Errors
/// Fails when the address cannot be bound.
pub async fn serve(state: ApiState, address: std::net::SocketAddr) -> Result<(), ApiError> {
    let listener = tokio::net::TcpListener::bind(address).await?;
    axum::serve(listener, router(state)).await?;
    Ok(())
}

async fn security_headers(request: Request<Body>, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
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
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        UI_HTML,
    )
        .into_response()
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
    if run_id.len() > 64
        || !run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(ApiError::BadRequest("malformed run id".to_owned()));
    }
    Ok(Json(state.lock()?.list_reports(&run_id)?))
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
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_str(content_type)
                    .unwrap_or(HeaderValue::from_static("application/octet-stream")),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!("inline; filename=\"{name}\""))
                    .unwrap_or(HeaderValue::from_static("inline")),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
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
    async fn security_headers_are_present() {
        let (state, _dir) = state();
        let response = router(state)
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(
            response
                .headers()
                .contains_key(header::CONTENT_SECURITY_POLICY)
        );
        assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
    }
}
