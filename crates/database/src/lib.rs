//! SQLite persistence.
//!
//! The schema is versioned with `PRAGMA user_version` and upgraded in place;
//! previous inspection data is never dropped. Anonymous benchmark rows are kept
//! separate from user records (`users` is unused in the community build).
//!
//! Test results, measurements and evidence are inserted in one transaction per
//! run, so a crash cannot leave a half-written inspection.

use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use devicelab_common::{TestOutcome, sha256_hex};
use devicelab_scoring_engine::Assessment;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

/// Current schema version written to `PRAGMA user_version`.
///
/// v2 split the `reports` primary key into `(report_id, format)`: one report
/// identity can produce several renditions (JSON, HTML, CSV), each with its
/// own file hash.
pub const SCHEMA_VERSION: u32 = 2;

/// The fifteen tables required by the specification.
pub const REQUIRED_TABLES: [&str; 15] = [
    "devices",
    "device_components",
    "test_definitions",
    "test_runs",
    "test_results",
    "measurements",
    "health_assessments",
    "benchmark_records",
    "reference_profiles",
    "reports",
    "evidence_files",
    "users",
    "settings",
    "audit_logs",
    "software_versions",
];

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS devices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    manufacturer TEXT,
    model TEXT,
    serial_redacted TEXT,
    platform TEXT NOT NULL,
    device_class TEXT NOT NULL,
    os_version TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS device_components (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    component TEXT NOT NULL,
    name TEXT,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS test_definitions (
    id TEXT PRIMARY KEY,
    name_en TEXT NOT NULL,
    name_ar TEXT NOT NULL,
    component TEXT NOT NULL,
    min_mode TEXT NOT NULL,
    estimated_ms INTEGER NOT NULL,
    timeout_ms INTEGER NOT NULL,
    risk TEXT NOT NULL,
    requires_privilege INTEGER NOT NULL,
    exclusive INTEGER NOT NULL,
    platforms_json TEXT NOT NULL,
    contract_version INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS test_runs (
    id TEXT PRIMARY KEY,
    device_id INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    mode TEXT NOT NULL,
    started_at TEXT NOT NULL,
    finished_at TEXT NOT NULL,
    cancelled INTEGER NOT NULL,
    aborted_reason TEXT,
    orchestrator_version TEXT NOT NULL,
    coverage REAL NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS test_results (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    test_id TEXT NOT NULL,
    component TEXT NOT NULL,
    status TEXT NOT NULL,
    confidence REAL NOT NULL,
    duration_ms INTEGER NOT NULL,
    started_at TEXT NOT NULL,
    finished_at TEXT NOT NULL,
    error_code TEXT,
    error_message TEXT,
    notes_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_test_results_run ON test_results(run_id);

CREATE TABLE IF NOT EXISTS measurements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    result_id INTEGER NOT NULL REFERENCES test_results(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    value REAL NOT NULL,
    unit TEXT NOT NULL,
    source TEXT NOT NULL,
    captured_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS health_assessments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    overall_score REAL,
    grade TEXT NOT NULL,
    coverage REAL NOT NULL,
    confidence REAL NOT NULL,
    critical_failures_json TEXT NOT NULL,
    components_json TEXT NOT NULL,
    findings_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS benchmark_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id INTEGER REFERENCES devices(id) ON DELETE SET NULL,
    run_id TEXT REFERENCES test_runs(id) ON DELETE SET NULL,
    benchmark TEXT NOT NULL,
    score REAL NOT NULL,
    unit TEXT NOT NULL,
    conditions_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS reference_profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    device_class TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS reports (
    id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    path TEXT,
    sha256 TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS evidence_files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    result_id INTEGER NOT NULL REFERENCES test_results(id) ON DELETE CASCADE,
    evidence_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    description TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    bytes_len INTEGER NOT NULL,
    path TEXT,
    payload TEXT,
    captured_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    display_name TEXT,
    role TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    at TEXT NOT NULL,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    subject TEXT NOT NULL,
    detail TEXT NOT NULL,
    prev_hash TEXT NOT NULL,
    entry_hash TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS software_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    component TEXT NOT NULL,
    version TEXT NOT NULL,
    installed_at TEXT NOT NULL
);
"#;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialisation error: {0}")]
    Serialise(#[from] serde_json::Error),
    #[error("unknown table requested: {0}")]
    UnknownTable(String),
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn iso(value: &DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// v2: one row per rendition instead of one row per report identity.
const SCHEMA_V2: &str = r#"
ALTER TABLE reports RENAME TO reports_v1;
CREATE TABLE IF NOT EXISTS reports (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id TEXT NOT NULL,
    run_id TEXT NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    format TEXT NOT NULL,
    path TEXT,
    sha256 TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (report_id, format)
);
INSERT INTO reports (report_id, run_id, format, path, sha256, fingerprint, created_at)
    SELECT id, run_id, format, path, sha256, fingerprint, created_at FROM reports_v1;
DROP TABLE reports_v1;
"#;

/// Device identity as stored. Serial numbers are redacted before insert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceRecord {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial_redacted: Option<String>,
    pub platform: String,
    pub device_class: String,
    pub os_version: String,
}

/// Everything persisted for one orchestrated run.
#[derive(Debug, Clone, Serialize)]
pub struct RunRecord {
    pub run_id: Uuid,
    pub device: DeviceRecord,
    pub mode: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub cancelled: bool,
    pub aborted_reason: Option<String>,
    pub orchestrator_version: String,
    pub coverage: f64,
    pub outcomes: Vec<TestOutcome>,
}

/// Report metadata stored next to the report file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportRecord {
    pub id: Uuid,
    pub run_id: Uuid,
    pub format: String,
    pub path: Option<String>,
    pub sha256: String,
    pub fingerprint: String,
}

/// Row for the test catalogue export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestDefinitionRow {
    pub id: String,
    pub name_en: String,
    pub name_ar: String,
    pub component: String,
    pub min_mode: String,
    pub estimated_ms: u64,
    pub timeout_ms: u64,
    pub risk: String,
    pub requires_privilege: bool,
    pub exclusive: bool,
    pub platforms_json: String,
    pub contract_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub subject: String,
    pub detail: String,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditVerification {
    pub valid: bool,
    pub checked: usize,
    pub broken_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunRow {
    pub id: String,
    pub mode: String,
    pub started_at: String,
    pub coverage: f64,
    pub cancelled: bool,
    /// Test results stored for this run, whatever their status.
    pub results: i64,
    /// Results that failed, warned or were inconclusive. Gaps such as
    /// `NOT_AVAILABLE` and `NOT_TESTED` are coverage, not findings, and are
    /// therefore excluded.
    pub issues: i64,
}

/// Device identity joined onto a stored run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredDevice {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial_redacted: Option<String>,
    pub platform: String,
    pub device_class: String,
    pub os_version: String,
}

/// One measurement as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeasurementRow {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
    pub captured_at: String,
}

/// One evidence record as stored, with its payload hash re-checked on read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EvidenceRow {
    pub evidence_id: String,
    pub kind: String,
    pub description: String,
    pub sha256: String,
    pub bytes_len: i64,
    pub path: Option<String>,
    pub has_payload: bool,
    /// True when the stored payload still hashes to `sha256`. A row without a
    /// payload cannot be verified and reports `None`, never `true`.
    pub payload_valid: Option<bool>,
    pub captured_at: String,
}

/// One test result with its measurements and evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResultRow {
    pub id: i64,
    pub test_id: String,
    pub component: String,
    pub status: String,
    pub confidence: f64,
    pub duration_ms: i64,
    pub started_at: String,
    pub finished_at: String,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub notes: Vec<String>,
    pub measurements: Vec<MeasurementRow>,
    pub evidence: Vec<EvidenceRow>,
}

/// The stored assessment for a run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssessmentRow {
    pub overall: Option<f64>,
    pub grade: String,
    pub coverage: f64,
    pub confidence: f64,
    pub critical_failures: Vec<String>,
    pub components: serde_json::Value,
    pub findings: serde_json::Value,
    pub created_at: String,
}

/// Everything the console needs for one inspection, read from the database.
#[derive(Debug, Clone, Serialize)]
pub struct RunDetail {
    pub id: String,
    pub device: StoredDevice,
    pub mode: String,
    pub started_at: String,
    pub finished_at: String,
    pub cancelled: bool,
    pub aborted_reason: Option<String>,
    pub orchestrator_version: String,
    pub coverage: f64,
    pub results: Vec<ResultRow>,
    pub assessment: Option<AssessmentRow>,
    pub reports: Vec<StoredReport>,
}

/// One anonymous benchmark record.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchmarkRow {
    pub benchmark: String,
    pub score: f64,
    pub unit: String,
    pub conditions: serde_json::Value,
    pub created_at: String,
}

/// A stored report rendition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoredReport {
    pub report_id: String,
    pub run_id: String,
    pub format: String,
    pub path: Option<String>,
    pub sha256: String,
    pub fingerprint: String,
    pub created_at: String,
}

fn row_to_stored_report(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredReport> {
    Ok(StoredReport {
        report_id: row.get(0)?,
        run_id: row.get(1)?,
        format: row.get(2)?,
        path: row.get(3)?,
        sha256: row.get(4)?,
        fingerprint: row.get(5)?,
        created_at: row.get(6)?,
    })
}

/// A handle to the local inspection database.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open or create a database file and apply migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    /// Ephemeral database, used by tests and demos.
    pub fn open_in_memory() -> Result<Self, DbError> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self, DbError> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let database = Self { conn };
        database.migrate()?;
        Ok(database)
    }

    fn migrate(&self) -> Result<(), DbError> {
        let version: u32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            self.conn.execute_batch(SCHEMA_V1)?;
        }
        if version < 2 {
            self.conn.execute_batch(SCHEMA_V2)?;
        }
        if version < SCHEMA_VERSION {
            self.conn
                .execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<u32, DbError> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    pub fn table_names(&self) -> Result<Vec<String>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut names = Vec::new();
        for row in rows {
            names.push(row?);
        }
        Ok(names)
    }

    pub fn count_rows(&self, table: &str) -> Result<i64, DbError> {
        if !REQUIRED_TABLES.contains(&table) {
            return Err(DbError::UnknownTable(table.to_owned()));
        }
        Ok(self
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?)
    }

    /// Persist a run, its outcomes, measurements and evidence atomically.
    pub fn save_run(&mut self, run: &RunRecord) -> Result<(), DbError> {
        let transaction = self.conn.transaction()?;
        let created_at = now_iso();
        transaction.execute(
            "INSERT INTO devices (manufacturer, model, serial_redacted, platform, device_class, os_version, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                run.device.manufacturer,
                run.device.model,
                run.device.serial_redacted,
                run.device.platform,
                run.device.device_class,
                run.device.os_version,
                created_at,
            ],
        )?;
        let device_id = transaction.last_insert_rowid();

        transaction.execute(
            "INSERT INTO test_runs (id, device_id, mode, started_at, finished_at, cancelled, aborted_reason, orchestrator_version, coverage, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                run.run_id.to_string(),
                device_id,
                run.mode,
                iso(&run.started_at),
                iso(&run.finished_at),
                i64::from(run.cancelled),
                run.aborted_reason,
                run.orchestrator_version,
                run.coverage,
                created_at,
            ],
        )?;

        for outcome in &run.outcomes {
            let notes_json = serde_json::to_string(&outcome.notes)?;
            transaction.execute(
                "INSERT INTO test_results (run_id, test_id, component, status, confidence, duration_ms, started_at, finished_at, error_code, error_message, notes_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    run.run_id.to_string(),
                    outcome.test_id,
                    outcome.component.as_str(),
                    outcome.status.as_str(),
                    outcome.confidence,
                    i64::try_from(outcome.duration_ms).unwrap_or(i64::MAX),
                    iso(&outcome.started_at),
                    iso(&outcome.finished_at),
                    outcome.error.as_ref().map(|error| error.code.code()),
                    outcome.error.as_ref().map(|error| error.message.clone()),
                    notes_json,
                ],
            )?;
            let result_id = transaction.last_insert_rowid();

            for measurement in &outcome.measurements {
                transaction.execute(
                    "INSERT INTO measurements (result_id, name, value, unit, source, captured_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        result_id,
                        measurement.name,
                        measurement.value,
                        measurement.unit,
                        measurement.source,
                        iso(&measurement.captured_at),
                    ],
                )?;
            }

            for evidence in &outcome.evidence {
                transaction.execute(
                    "INSERT INTO evidence_files (result_id, evidence_id, kind, description, sha256, bytes_len, path, payload, captured_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        result_id,
                        evidence.id.to_string(),
                        evidence.kind.as_str(),
                        evidence.description,
                        evidence.sha256,
                        evidence.bytes_len as i64,
                        evidence.path,
                        evidence.payload,
                        iso(&evidence.captured_at),
                    ],
                )?;
            }
        }

        transaction.commit()?;
        Ok(())
    }

    /// Store the assessment and the serialised findings for a run.
    pub fn save_assessment(
        &self,
        run_id: Uuid,
        assessment: &Assessment,
        findings_json: &str,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO health_assessments (run_id, overall_score, grade, coverage, confidence, critical_failures_json, components_json, findings_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                run_id.to_string(),
                assessment.overall,
                format!("{:?}", assessment.grade),
                assessment.coverage,
                assessment.confidence,
                serde_json::to_string(&assessment.critical_failures)?,
                serde_json::to_string(&assessment.components)?,
                findings_json,
                now_iso(),
            ],
        )?;
        Ok(())
    }

    pub fn save_report(&self, report: &ReportRecord) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO reports (report_id, run_id, format, path, sha256, fingerprint, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(report_id, format) DO UPDATE SET
               path = excluded.path,
               sha256 = excluded.sha256,
               fingerprint = excluded.fingerprint,
               created_at = excluded.created_at",
            params![
                report.id.to_string(),
                report.run_id.to_string(),
                report.format,
                report.path,
                report.sha256,
                report.fingerprint,
                now_iso(),
            ],
        )?;
        Ok(())
    }

    /// Insert or update the test catalogue.
    pub fn upsert_test_definitions(
        &self,
        definitions: &[TestDefinitionRow],
    ) -> Result<usize, DbError> {
        let mut count = 0;
        for definition in definitions {
            self.conn.execute(
                "INSERT INTO test_definitions (id, name_en, name_ar, component, min_mode, estimated_ms, timeout_ms, risk, requires_privilege, exclusive, platforms_json, contract_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET
                   name_en = excluded.name_en, name_ar = excluded.name_ar,
                   component = excluded.component, min_mode = excluded.min_mode,
                   estimated_ms = excluded.estimated_ms, timeout_ms = excluded.timeout_ms,
                   risk = excluded.risk, requires_privilege = excluded.requires_privilege,
                   exclusive = excluded.exclusive, platforms_json = excluded.platforms_json,
                   contract_version = excluded.contract_version",
                params![
                    definition.id,
                    definition.name_en,
                    definition.name_ar,
                    definition.component,
                    definition.min_mode,
                    definition.estimated_ms as i64,
                    definition.timeout_ms as i64,
                    definition.risk,
                    i64::from(definition.requires_privilege),
                    i64::from(definition.exclusive),
                    definition.platforms_json,
                    definition.contract_version,
                ],
            )?;
            count += 1;
        }
        Ok(count)
    }

    pub fn latest_device_serial(&self) -> Result<Option<String>, DbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT serial_redacted FROM devices ORDER BY id DESC LIMIT 1",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now_iso()],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, DbError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn list_runs(&self, limit: u32) -> Result<Vec<RunRow>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT r.id, r.mode, r.started_at, r.coverage, r.cancelled, \
                    (SELECT COUNT(*) FROM test_results t WHERE t.run_id = r.id), \
                    (SELECT COUNT(*) FROM test_results t WHERE t.run_id = r.id \
                       AND t.status IN ('FAIL', 'WARNING', 'INCONCLUSIVE')) \
             FROM test_runs r ORDER BY r.started_at DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([i64::from(limit)], |row| {
            Ok(RunRow {
                id: row.get(0)?,
                mode: row.get(1)?,
                started_at: row.get(2)?,
                coverage: row.get(3)?,
                cancelled: row.get::<_, i64>(4)? != 0,
                results: row.get(5)?,
                issues: row.get(6)?,
            })
        })?;
        let mut runs = Vec::new();
        for row in rows {
            runs.push(row?);
        }
        Ok(runs)
    }

    /// Report renditions stored for one run, newest first.
    pub fn list_reports(&self, run_id: &str) -> Result<Vec<StoredReport>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT report_id, run_id, format, path, sha256, fingerprint, created_at \
             FROM reports WHERE run_id = ?1 ORDER BY format",
        )?;
        let rows = statement.query_map([run_id], row_to_stored_report)?;
        let mut reports = Vec::new();
        for row in rows {
            reports.push(row?);
        }
        Ok(reports)
    }

    /// One rendition by identity and format.
    pub fn find_report(
        &self,
        report_id: &str,
        format: &str,
    ) -> Result<Option<StoredReport>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT report_id, run_id, format, path, sha256, fingerprint, created_at \
             FROM reports WHERE report_id = ?1 AND format = ?2",
        )?;
        let mut rows = statement.query_map(params![report_id, format], row_to_stored_report)?;
        rows.next().transpose().map_err(DbError::from)
    }

    /// Full detail for one run: identity, results, measurements, evidence,
    /// assessment and renditions. Returns `None` for an unknown run id.
    pub fn run_detail(&self, run_id: &str) -> Result<Option<RunDetail>, DbError> {
        let header = self
            .conn
            .query_row(
                "SELECT r.id, d.manufacturer, d.model, d.serial_redacted, d.platform, \
                        d.device_class, d.os_version, r.mode, r.started_at, r.finished_at, \
                        r.cancelled, r.aborted_reason, r.orchestrator_version, r.coverage \
                 FROM test_runs r JOIN devices d ON d.id = r.device_id WHERE r.id = ?1",
                [run_id],
                |row| {
                    Ok(RunDetail {
                        id: row.get(0)?,
                        device: StoredDevice {
                            manufacturer: row.get(1)?,
                            model: row.get(2)?,
                            serial_redacted: row.get(3)?,
                            platform: row.get(4)?,
                            device_class: row.get(5)?,
                            os_version: row.get(6)?,
                        },
                        mode: row.get(7)?,
                        started_at: row.get(8)?,
                        finished_at: row.get(9)?,
                        cancelled: row.get::<_, i64>(10)? != 0,
                        aborted_reason: row.get(11)?,
                        orchestrator_version: row.get(12)?,
                        coverage: row.get(13)?,
                        results: Vec::new(),
                        assessment: None,
                        reports: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut detail) = header else {
            return Ok(None);
        };
        detail.results = self.run_results(run_id)?;
        detail.assessment = self.run_assessment(run_id)?;
        detail.reports = self.list_reports(run_id)?;
        Ok(Some(detail))
    }

    fn run_results(&self, run_id: &str) -> Result<Vec<ResultRow>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT id, test_id, component, status, confidence, duration_ms, started_at, \
                    finished_at, error_code, error_message, notes_json \
             FROM test_results WHERE run_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([run_id], |row| {
            let notes_json: String = row.get(10)?;
            Ok(ResultRow {
                id: row.get(0)?,
                test_id: row.get(1)?,
                component: row.get(2)?,
                status: row.get(3)?,
                confidence: row.get(4)?,
                duration_ms: row.get(5)?,
                started_at: row.get(6)?,
                finished_at: row.get(7)?,
                error_code: row.get(8)?,
                error_message: row.get(9)?,
                notes: serde_json::from_str(&notes_json).unwrap_or_default(),
                measurements: Vec::new(),
                evidence: Vec::new(),
            })
        })?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        for result in &mut results {
            result.measurements = self.result_measurements(result.id)?;
            result.evidence = self.result_evidence(result.id)?;
        }
        Ok(results)
    }

    fn result_measurements(&self, result_id: i64) -> Result<Vec<MeasurementRow>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT name, value, unit, source, captured_at FROM measurements \
             WHERE result_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([result_id], |row| {
            Ok(MeasurementRow {
                name: row.get(0)?,
                value: row.get(1)?,
                unit: row.get(2)?,
                source: row.get(3)?,
                captured_at: row.get(4)?,
            })
        })?;
        let mut measurements = Vec::new();
        for row in rows {
            measurements.push(row?);
        }
        Ok(measurements)
    }

    fn result_evidence(&self, result_id: i64) -> Result<Vec<EvidenceRow>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT evidence_id, kind, description, sha256, bytes_len, path, payload, captured_at \
             FROM evidence_files WHERE result_id = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([result_id], |row| {
            let payload: Option<String> = row.get(6)?;
            let sha256: String = row.get(3)?;
            Ok(EvidenceRow {
                evidence_id: row.get(0)?,
                kind: row.get(1)?,
                description: row.get(2)?,
                sha256: sha256.clone(),
                bytes_len: row.get(4)?,
                path: row.get(5)?,
                has_payload: payload.is_some(),
                payload_valid: payload
                    .as_deref()
                    .map(|body| sha256_hex(body.as_bytes()) == sha256),
                captured_at: row.get(7)?,
            })
        })?;
        let mut evidence = Vec::new();
        for row in rows {
            evidence.push(row?);
        }
        Ok(evidence)
    }

    fn run_assessment(&self, run_id: &str) -> Result<Option<AssessmentRow>, DbError> {
        let row = self
            .conn
            .query_row(
                "SELECT overall_score, grade, coverage, confidence, critical_failures_json, \
                        components_json, findings_json, created_at \
                 FROM health_assessments WHERE run_id = ?1 ORDER BY id DESC LIMIT 1",
                [run_id],
                |row| {
                    let critical: String = row.get(4)?;
                    let components: String = row.get(5)?;
                    let findings: String = row.get(6)?;
                    Ok(AssessmentRow {
                        overall: row.get(0)?,
                        grade: row.get(1)?,
                        coverage: row.get(2)?,
                        confidence: row.get(3)?,
                        critical_failures: serde_json::from_str(&critical).unwrap_or_default(),
                        components: serde_json::from_str(&components)
                            .unwrap_or(serde_json::Value::Null),
                        findings: serde_json::from_str(&findings)
                            .unwrap_or(serde_json::Value::Null),
                        created_at: row.get(7)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Most recent anonymous benchmark records.
    pub fn list_benchmarks(&self, limit: u32) -> Result<Vec<BenchmarkRow>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT benchmark, score, unit, conditions_json, created_at \
             FROM benchmark_records ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([i64::from(limit)], |row| {
            let conditions: String = row.get(3)?;
            Ok(BenchmarkRow {
                benchmark: row.get(0)?,
                score: row.get(1)?,
                unit: row.get(2)?,
                conditions: serde_json::from_str(&conditions).unwrap_or(serde_json::Value::Null),
                created_at: row.get(4)?,
            })
        })?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    /// Row id of the most recently stored device, used to attach benchmark
    /// records to the device that was inspected.
    pub fn latest_device_id(&self) -> Result<Option<i64>, DbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM devices ORDER BY id DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Persist one benchmark metric. `conditions` records the measurement
    /// context (threads, buffer size, suite version) so two scores are never
    /// compared without it.
    pub fn save_benchmark(
        &self,
        device_id: Option<i64>,
        run_id: Option<&str>,
        benchmark: &str,
        score: f64,
        unit: &str,
        conditions: &serde_json::Value,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO benchmark_records (device_id, run_id, benchmark, score, unit, conditions_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                device_id,
                run_id,
                benchmark,
                score,
                unit,
                serde_json::to_string(conditions)?,
                now_iso(),
            ],
        )?;
        Ok(())
    }

    pub fn record_software_version(&self, component: &str, version: &str) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO software_versions (component, version, installed_at) VALUES (?1, ?2, ?3)",
            params![component, version, now_iso()],
        )?;
        Ok(())
    }

    fn last_audit_hash(&self) -> Result<String, DbError> {
        Ok(self
            .conn
            .query_row(
                "SELECT entry_hash FROM audit_logs ORDER BY rowid DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| "0".repeat(64)))
    }

    /// Append an audit entry, chaining it to the previous entry's hash.
    pub fn append_audit(
        &mut self,
        actor: &str,
        action: &str,
        subject: &str,
        detail: &str,
    ) -> Result<AuditEntry, DbError> {
        let prev_hash = self.last_audit_hash()?;
        let at = now_iso();
        let entry_hash =
            sha256_hex(format!("{prev_hash}|{at}|{actor}|{action}|{subject}|{detail}").as_bytes());
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO audit_logs (id, at, actor, action, subject, detail, prev_hash, entry_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                at,
                actor,
                action,
                subject,
                detail,
                prev_hash,
                entry_hash,
            ],
        )?;
        Ok(AuditEntry {
            id,
            at: Utc::now(),
            actor: actor.to_owned(),
            action: action.to_owned(),
            subject: subject.to_owned(),
            detail: detail.to_owned(),
            prev_hash,
            entry_hash,
        })
    }

    /// Recompute the audit chain from the database.
    pub fn verify_audit_chain(&self) -> Result<AuditVerification, DbError> {
        let mut statement = self
            .conn
            .prepare("SELECT id, at, actor, action, subject, detail, prev_hash, entry_hash FROM audit_logs ORDER BY rowid")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut expected_prev = "0".repeat(64);
        let mut checked = 0;
        for row in rows {
            let (id, at, actor, action, subject, detail, prev_hash, entry_hash) = row?;
            if prev_hash != expected_prev {
                return Ok(AuditVerification {
                    valid: false,
                    checked,
                    broken_at: Some(id),
                });
            }
            let recomputed = sha256_hex(
                format!("{prev_hash}|{at}|{actor}|{action}|{subject}|{detail}").as_bytes(),
            );
            if recomputed != entry_hash {
                return Ok(AuditVerification {
                    valid: false,
                    checked,
                    broken_at: Some(id),
                });
            }
            expected_prev = entry_hash;
            checked += 1;
        }
        Ok(AuditVerification {
            valid: true,
            checked,
            broken_at: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::{Component, EvidenceKind, TestStatus};

    fn sample_run() -> RunRecord {
        let mut cpu = TestOutcome::completed("cpu.identify", TestStatus::Pass, 1.0, Utc::now());
        cpu.component = Component::Cpu;
        cpu.measurements.push(devicelab_common::Measurement::new(
            "logical_cores",
            8.0,
            "count",
            "hal.cpu",
        ));
        cpu.evidence.push(devicelab_common::evidence_from(
            EvidenceKind::RawValue,
            "cpu",
            "{\"cores\":8}",
        ));
        RunRecord {
            run_id: Uuid::new_v4(),
            device: DeviceRecord {
                manufacturer: Some("SimVendor".into()),
                model: Some("SimBook".into()),
                serial_redacted: Some("****2345".into()),
                platform: "LINUX".into(),
                device_class: "LAPTOP".into(),
                os_version: "Linux".into(),
            },
            mode: "STANDARD".into(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            cancelled: false,
            aborted_reason: None,
            orchestrator_version: "0.1.0".into(),
            coverage: 0.75,
            outcomes: vec![cpu],
        }
    }

    #[test]
    fn schema_contains_exactly_the_required_tables() {
        let database = Database::open_in_memory().unwrap();
        assert_eq!(database.schema_version().unwrap(), SCHEMA_VERSION);
        let tables = database.table_names().unwrap();
        for required in REQUIRED_TABLES {
            assert!(tables.contains(&required.to_owned()), "missing {required}");
        }
        assert_eq!(tables.len(), REQUIRED_TABLES.len(), "{tables:?}");
    }

    #[test]
    fn run_results_and_evidence_are_persisted() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        assert_eq!(database.count_rows("devices").unwrap(), 1);
        assert_eq!(database.count_rows("test_runs").unwrap(), 1);
        assert_eq!(database.count_rows("test_results").unwrap(), 1);
        assert_eq!(database.count_rows("measurements").unwrap(), 1);
        assert_eq!(database.count_rows("evidence_files").unwrap(), 1);
    }

    #[test]
    fn assessment_and_report_are_linked_to_the_run() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        let assessment =
            devicelab_scoring_engine::assess(&run.outcomes, devicelab_common::DeviceClass::Laptop);
        database
            .save_assessment(run.run_id, &assessment, "[]")
            .unwrap();
        database
            .save_report(&ReportRecord {
                id: Uuid::new_v4(),
                run_id: run.run_id,
                format: "json".into(),
                path: Some("report.json".into()),
                sha256: "a".repeat(64),
                fingerprint: "b".repeat(64),
            })
            .unwrap();
        assert_eq!(database.count_rows("health_assessments").unwrap(), 1);
        assert_eq!(database.count_rows("reports").unwrap(), 1);
        assert_eq!(database.list_runs(10).unwrap().len(), 1);
    }

    #[test]
    fn run_rows_count_results_and_issues_separately() {
        let mut database = Database::open_in_memory().unwrap();
        let mut run = sample_run();
        let mut battery =
            TestOutcome::completed("battery.health", TestStatus::Warning, 0.8, Utc::now());
        battery.component = Component::Battery;
        let mut gpu =
            TestOutcome::completed("gpu.identity", TestStatus::NotAvailable, 1.0, Utc::now());
        gpu.component = Component::Gpu;
        run.outcomes.push(battery);
        run.outcomes.push(gpu);
        database.save_run(&run).unwrap();

        let rows = database.list_runs(1).unwrap();
        assert_eq!(rows.len(), 1);
        // PASS + WARNING + NOT_AVAILABLE are all stored results…
        assert_eq!(rows[0].results, 3);
        // …but an unavailable test is a coverage gap, not a finding.
        assert_eq!(rows[0].issues, 1);
    }

    #[test]
    fn migrations_are_idempotent_and_keep_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devicelab.db");
        {
            let database = Database::open(&path).unwrap();
            database.set_setting("language", "ar").unwrap();
        }
        {
            let database = Database::open(&path).unwrap();
            assert_eq!(database.schema_version().unwrap(), SCHEMA_VERSION);
            assert_eq!(
                database.get_setting("language").unwrap().as_deref(),
                Some("ar")
            );
        }
    }

    #[test]
    fn test_definition_upsert_is_idempotent() {
        let database = Database::open_in_memory().unwrap();
        let row = TestDefinitionRow {
            id: "cpu.identify".into(),
            name_en: "CPU identification".into(),
            name_ar: "تعرّف المعالج".into(),
            component: "CPU".into(),
            min_mode: "QUICK".into(),
            estimated_ms: 80,
            timeout_ms: 2_000,
            risk: "SAFE".into(),
            requires_privilege: false,
            exclusive: false,
            platforms_json: "[]".into(),
            contract_version: 1,
        };
        database
            .upsert_test_definitions(std::slice::from_ref(&row))
            .unwrap();
        let mut updated = row.clone();
        updated.name_en = "CPU identification v2".into();
        database.upsert_test_definitions(&[updated]).unwrap();
        assert_eq!(database.count_rows("test_definitions").unwrap(), 1);
        let name: String = database
            .conn
            .query_row("SELECT name_en FROM test_definitions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(name, "CPU identification v2");
    }

    #[test]
    fn audit_chain_detects_tampering() {
        let mut database = Database::open_in_memory().unwrap();
        database
            .append_audit("cli", "run.start", "run-1", "standard inspection")
            .unwrap();
        database
            .append_audit("cli", "report.write", "run-1", "report.html")
            .unwrap();
        let verification = database.verify_audit_chain().unwrap();
        assert!(verification.valid);
        assert_eq!(verification.checked, 2);

        database
            .conn
            .execute(
                "UPDATE audit_logs SET detail = 'edited' WHERE rowid = 1",
                [],
            )
            .unwrap();
        assert!(!database.verify_audit_chain().unwrap().valid);
    }

    #[test]
    fn run_detail_reads_results_measurements_evidence_and_assessment() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        let assessment =
            devicelab_scoring_engine::assess(&run.outcomes, devicelab_common::DeviceClass::Laptop);
        database
            .save_assessment(run.run_id, &assessment, "[]")
            .unwrap();
        database
            .save_report(&ReportRecord {
                id: Uuid::new_v4(),
                run_id: run.run_id,
                format: "json".into(),
                path: Some("report.json".into()),
                sha256: "a".repeat(64),
                fingerprint: "b".repeat(64),
            })
            .unwrap();

        let detail = database
            .run_detail(&run.run_id.to_string())
            .unwrap()
            .expect("stored run");
        assert_eq!(detail.device.model.as_deref(), Some("SimBook"));
        assert_eq!(detail.mode, "STANDARD");
        assert_eq!(detail.results.len(), 1);
        let result = &detail.results[0];
        assert_eq!(result.test_id, "cpu.identify");
        assert_eq!(result.status, "PASS");
        assert_eq!(result.measurements.len(), 1);
        assert!((result.measurements[0].value - 8.0).abs() < f64::EPSILON);
        assert_eq!(result.evidence.len(), 1);
        assert_eq!(result.evidence[0].payload_valid, Some(true));
        assert!(detail.assessment.is_some());
        assert_eq!(detail.reports.len(), 1);
    }

    #[test]
    fn tampered_evidence_payload_is_reported_invalid() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        database
            .conn
            .execute(
                "UPDATE evidence_files SET payload = '{\"cores\":16}' WHERE rowid = 1",
                [],
            )
            .unwrap();
        let detail = database
            .run_detail(&run.run_id.to_string())
            .unwrap()
            .unwrap();
        assert_eq!(detail.results[0].evidence[0].payload_valid, Some(false));
    }

    #[test]
    fn unknown_run_detail_is_none() {
        let database = Database::open_in_memory().unwrap();
        assert!(database.run_detail("no-such-run").unwrap().is_none());
    }

    #[test]
    fn benchmark_records_round_trip() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        let device_id = database.latest_device_id().unwrap();
        assert!(device_id.is_some());
        database
            .save_benchmark(
                device_id,
                None,
                "cpu.integer",
                1234.5,
                "Mops/s",
                &serde_json::json!({"threads": 4, "suite": "1.0.0"}),
            )
            .unwrap();
        let records = database.list_benchmarks(10).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].benchmark, "cpu.integer");
        assert!((records[0].score - 1234.5).abs() < f64::EPSILON);
        assert_eq!(records[0].conditions["threads"], 4);
    }

    #[test]
    fn deleting_a_run_cascades_to_results() {
        let mut database = Database::open_in_memory().unwrap();
        let run = sample_run();
        database.save_run(&run).unwrap();
        database
            .conn
            .execute(
                "DELETE FROM test_runs WHERE id = ?1",
                [run.run_id.to_string()],
            )
            .unwrap();
        assert_eq!(database.count_rows("test_results").unwrap(), 0);
        assert_eq!(database.count_rows("evidence_files").unwrap(), 0);
    }

    #[test]
    fn unknown_table_count_is_rejected() {
        let database = Database::open_in_memory().unwrap();
        assert!(matches!(
            database.count_rows("users; DROP TABLE devices"),
            Err(DbError::UnknownTable(_))
        ));
    }
}
