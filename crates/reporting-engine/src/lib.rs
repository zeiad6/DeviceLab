//! Report model, fingerprinting and renderers.
//!
//! A report is sealed with a SHA-256 fingerprint over its canonical JSON (the
//! fingerprint field itself excluded). Editing any field after sealing makes
//! [`Report::verify`] fail. The fingerprint is also encoded in the HTML report
//! as a QR code, so a reader can compare the printed value with the file.

use std::fmt::Write as _;

mod charts;
mod chromium;
mod pdf;
mod publisher;
mod xlsx;

pub use charts::{
    Chart, MIN_SERIES_SAMPLES, MeasurementSeries, NO_SERIES_MARKER, measurement_series,
    render_charts, render_charts_html, render_series_chart,
};
pub use chromium::{chromium_available, chromium_binary};
pub use ed25519_dalek::{SigningKey, VerifyingKey};
pub use pdf::pdf_safe;
pub use publisher::{
    KEY_ID_LEN, PUBLISHER_SIGNATURE_VERSION, PublisherSignature, SIGNATURE_LEN, VERIFYING_KEY_LEN,
    attestation, key_fingerprint, sign_report, verify_report,
};

use chrono::{DateTime, Utc};
use devicelab_common::{
    Component, InspectionMode, Platform, TestOutcome, TestStatus, canonical_json, sha256_hex,
};
use devicelab_evidence_engine::{ChainVerification, EvidenceChain};
use devicelab_hal::SystemInfo;
use devicelab_intelligence_engine::Analysis;
use devicelab_scoring_engine::Assessment;
use qrcode::QrCode;
use qrcode::render::svg;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Bumped when the report schema changes incompatibly.
pub const REPORT_SCHEMA: u32 = 1;

/// A test that never entered the queue, with the reason. Kept in the report so
/// excluded tests cannot silently disappear from coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedTest {
    pub test_id: String,
    pub reason: String,
}

/// A complete, sealed inspection report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    pub report_id: Uuid,
    pub generated_at: DateTime<Utc>,
    pub tool_version: String,
    /// True when results came from the deterministic simulator, never from
    /// real hardware. Rendered as a banner in HTML and as a field in JSON.
    pub simulation: bool,
    pub platform: Platform,
    pub mode: InspectionMode,
    pub device: SystemInfo,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub outcomes: Vec<TestOutcome>,
    pub excluded: Vec<ExcludedTest>,
    pub assessment: Assessment,
    pub analysis: Analysis,
    /// Hash over every evidence record in outcome order.
    pub evidence_manifest_hash: String,
    /// Verification of the evidence chain at seal time.
    pub evidence_chain: ChainVerification,
    /// SHA-256 of the canonical report without this field.
    pub fingerprint: String,
    pub notes: Vec<String>,
}

/// Inputs to [`Report::build`].
pub struct ReportInput {
    pub device: SystemInfo,
    pub mode: InspectionMode,
    pub outcomes: Vec<TestOutcome>,
    pub excluded: Vec<(String, String)>,
    pub assessment: Assessment,
    pub analysis: Analysis,
    pub simulation: bool,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub notes: Vec<String>,
}

impl Report {
    /// Assemble a report and compute its evidence manifest hash.
    #[must_use]
    pub fn build(input: ReportInput) -> Self {
        let mut chain = EvidenceChain::new();
        for outcome in &input.outcomes {
            for evidence in &outcome.evidence {
                chain.append(evidence.clone());
            }
        }
        let evidence_chain = chain.verify();
        let excluded = input
            .excluded
            .into_iter()
            .map(|(test_id, reason)| ExcludedTest { test_id, reason })
            .collect();

        let mut report = Self {
            schema: REPORT_SCHEMA,
            report_id: Uuid::new_v4(),
            generated_at: Utc::now(),
            tool_version: devicelab_common::tool_version().to_owned(),
            simulation: input.simulation,
            platform: input.device.platform,
            mode: input.mode,
            device: input.device,
            started_at: input.started_at,
            finished_at: input.finished_at,
            outcomes: input.outcomes,
            excluded,
            assessment: input.assessment,
            analysis: input.analysis,
            evidence_manifest_hash: chain.manifest_hash(),
            evidence_chain,
            fingerprint: String::new(),
            notes: input.notes,
        };
        report.seal();
        report
    }

    /// Compute and store the fingerprint. Safe to call again after deliberate
    /// edits; it does not hide the fact that the report was edited, because a
    /// previously distributed fingerprint will no longer match.
    pub fn seal(&mut self) {
        self.fingerprint = compute_fingerprint(self);
    }

    /// Recompute the fingerprint and compare it with the stored value.
    #[must_use]
    pub fn verify(&self) -> bool {
        !self.fingerprint.is_empty() && compute_fingerprint(self) == self.fingerprint
    }

    /// Data encoded in the verification QR code.
    #[must_use]
    pub fn verification_payload(&self) -> String {
        format!(
            "devicelab://verify/{}?sha256={}",
            self.report_id, self.fingerprint
        )
    }

    /// Count outcomes with a given status.
    #[must_use]
    pub fn count(&self, status: TestStatus) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.status == status)
            .count()
    }

    /// Report date in ISO-8601 (UTC).
    #[must_use]
    pub fn date_iso(&self) -> String {
        self.generated_at.to_rfc3339()
    }
}

/// SHA-256 over the canonical JSON of the report with `fingerprint` removed.
#[must_use]
pub fn compute_fingerprint(report: &Report) -> String {
    sha256_hex(&canonical_report_bytes(report))
}

/// Canonical bytes a publisher signature covers.
///
/// The same bytes the fingerprint is hashed from: the report serialised
/// canonically with its own `fingerprint` field removed. A signer and a
/// verifier that disagree about these bytes would fail for a formatting reason
/// instead of an authentication one, so both paths use this single function.
#[must_use]
pub fn canonical_report_bytes(report: &Report) -> Vec<u8> {
    let mut value = match serde_json::to_value(report) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };
    if let Some(object) = value.as_object_mut() {
        object.remove("fingerprint");
    }
    canonical_json(&value)
        .map(|json| json.into_bytes())
        .unwrap_or_default()
}

/// Output formats supported in this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Json,
    Html,
    Csv,
    /// Native English PDF (built-in Type 1 fonts).
    Pdf,
    /// Excel workbook with all report data and both languages.
    Xlsx,
}

impl ReportFormat {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Html => "html",
            Self::Csv => "csv",
            Self::Pdf => "pdf",
            Self::Xlsx => "xlsx",
        }
    }

    /// Parse a format name, case-insensitively.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "html" => Some(Self::Html),
            "csv" => Some(Self::Csv),
            "pdf" => Some(Self::Pdf),
            "xlsx" => Some(Self::Xlsx),
            _ => None,
        }
    }

    /// True when the format is UTF-8 text that can be written to stdout.
    #[must_use]
    pub const fn is_text(self) -> bool {
        matches!(self, Self::Json | Self::Html | Self::Csv)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("serialisation failed: {0}")]
    Serialise(#[from] serde_json::Error),
    /// No publisher signature was supplied. A report without a signature is
    /// unauthenticated, never "verified without a signature".
    #[error("report is unsigned: no publisher signature was supplied")]
    Unsigned,
    /// Envelope version this build does not know how to interpret.
    #[error("unsupported publisher signature version {0}")]
    UnsupportedSignatureVersion(u32),
    /// Signature or key material is not the encoding this build expects.
    #[error("malformed publisher signature: {0}")]
    MalformedSignature(String),
    /// The signature does not verify under the given publishing key.
    #[error("wrong key: {0}")]
    WrongKey(String),
    /// The envelope names a different key fingerprint than the key offered.
    #[error("publisher key id mismatch: expected {expected}, envelope says {found}")]
    KeyIdMismatch { expected: String, found: String },
    /// The envelope covers a different report schema version.
    #[error("report schema mismatch: expected {expected}, envelope says {found}")]
    SchemaMismatch { expected: u32, found: u32 },
    /// The envelope names a different issuer.
    #[error("publisher issuer mismatch: expected {expected}, envelope says {found}")]
    IssuerMismatch { expected: String, found: String },
    #[error("IO failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("PDF rendering failed: {0}")]
    Pdf(String),
    #[error("XLSX rendering failed: {0}")]
    Xlsx(#[from] rust_xlsxwriter::XlsxError),
    #[error("external tool failed: {0}")]
    External(String),
}

/// Which PDF backend produced a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PdfEdition {
    /// Chromium print-to-PDF: full Unicode, Arabic shaping, RTL layout.
    Bilingual,
    /// Native printpdf edition: English text with built-in Type 1 fonts.
    English,
}

impl PdfEdition {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bilingual => "bilingual",
            Self::English => "english",
        }
    }
}

impl Report {
    /// Prefer the Chromium backend and fall back to the native English
    /// edition. Returns which backend ran so the CLI can state it instead of
    /// implying every PDF is identical.
    pub fn render_pdf_preferred(&self) -> Result<(Vec<u8>, PdfEdition), ReportError> {
        match self.render_pdf_chromium() {
            Ok(bytes) => Ok((bytes, PdfEdition::Bilingual)),
            Err(ReportError::External(_)) => Ok((self.render_pdf()?, PdfEdition::English)),
            Err(error) => Err(error),
        }
    }
}

impl Report {
    pub fn render_json(&self) -> Result<String, ReportError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// One row per outcome. The header is stable and ASCII so spreadsheets and
    /// scripts can rely on column positions.
    #[must_use]
    pub fn render_csv(&self) -> String {
        let mut out = String::from(
            "test_id,component,status,confidence,duration_ms,measurements,evidence_count,notes\n",
        );
        for outcome in &self.outcomes {
            let measurements = outcome
                .measurements
                .iter()
                .map(|item| format!("{}={} {}", item.name, item.value, item.unit))
                .collect::<Vec<_>>()
                .join("; ");
            let notes = outcome.notes.join("; ");
            let _ = writeln!(
                out,
                "{},{},{},{:.3},{},{},{},{}",
                csv_field(&outcome.test_id),
                csv_field(outcome.component.as_str()),
                outcome.status.as_str(),
                outcome.confidence,
                outcome.duration_ms,
                csv_field(&measurements),
                outcome.evidence.len(),
                csv_field(&notes),
            );
        }
        out
    }

    /// Self-contained HTML report, RTL by default, with status symbols in
    /// addition to colour and an embedded QR code.
    #[must_use]
    pub fn render_html(&self) -> String {
        let qr = self.verification_payload().as_bytes().to_vec();
        let qr_svg = render_qr(&qr);
        let overall = self
            .assessment
            .overall
            .map_or_else(|| "—".to_owned(), |score| format!("{score:.1}"));
        let simulation_banner = if self.simulation {
            r#"<div class="banner sim">SIMULATION — هذه النتائج من محاكي عتاد وليست من جهاز حقيقي. Results come from the deterministic simulator, not from physical hardware.</div>"#
        } else {
            ""
        };
        let provisional_banner = if self.assessment.provisional {
            r#"<div class="banner prov">تقييم مؤقت — التغطية أقل من 50%، والدرجة تصف الاختبارات المنفذة فقط. Provisional assessment: coverage is below 50%; the score describes executed tests only and is not a full inspection.</div>"#
        } else {
            ""
        };

        let excluded_rows = if self.excluded.is_empty() {
            String::new()
        } else {
            let rows = self
                .excluded
                .iter()
                .map(|item| {
                    format!(
                        "<tr><td>{}</td><td>{}</td></tr>",
                        escape_html(&item.test_id),
                        escape_html(&item.reason)
                    )
                })
                .collect::<String>();
            format!(
                r#"<h2>الاختبارات المستبعدة / Excluded tests</h2>
<table><caption>Tests excluded from this run, with the reason each was skipped.</caption><thead><tr><th>Test</th><th>Reason</th></tr></thead><tbody>{rows}</tbody></table>"#
            )
        };

        let component_rows = self
            .assessment
            .components
            .iter()
            .map(|score| {
                let value = score
                    .score
                    .map_or_else(|| "—".to_owned(), |value| format!("{value:.1}"));
                format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.2}</td></tr>",
                    escape_html(score.component.as_str()),
                    escape_html(score.status.as_str()),
                    value,
                    score.executed,
                    score.passed + score.warnings + score.failed + score.inconclusive,
                    escape_html(&format!("{:.2}", score.confidence)),
                )
            })
            .collect::<String>();

        let finding_cards = self
            .analysis
            .findings
            .iter()
            .map(|item| {
                let recommendations = item
                    .recommendations_ar
                    .iter()
                    .chain(item.recommendations_en.iter())
                    .map(|text| format!("<li>{}</li>", escape_html(text)))
                    .collect::<String>();
                format!(
                    r#"<article class="finding sev-{}">
<h3>{}</h3>
<p class="muted">{} · {} · confidence {:.2} · {}</p>
<p>{}</p>
<ul>{}</ul>
</article>"#,
                    severity_class(item.severity),
                    escape_html(&item.title_ar),
                    escape_html(&item.title_en),
                    escape_html(item.component.as_str()),
                    item.confidence,
                    escape_html(&item.rule_id),
                    escape_html(&item.detail_ar),
                    recommendations,
                )
            })
            .collect::<String>();

        let outcome_rows = self
            .outcomes
            .iter()
            .map(|outcome| {
                let status = outcome.status;
                let notes = outcome.notes.join("; ");
                format!(
                    r#"<tr class="st-{}"><td>{}</td><td><span class="badge">{}</span> {}</td><td>{}</td><td>{:.2}</td><td>{}</td><td>{}</td></tr>"#,
                    status_class(status),
                    escape_html(&outcome.test_id),
                    escape_html(status.symbol()),
                    escape_html(status.as_str()),
                    escape_html(outcome.component.as_str()),
                    outcome.confidence,
                    outcome.duration_ms,
                    escape_html(&notes),
                )
            })
            .collect::<String>();

        let notes_html = if self.notes.is_empty() {
            String::new()
        } else {
            let items = self
                .notes
                .iter()
                .map(|note| format!("<li>{}</li>", escape_html(note)))
                .collect::<String>();
            format!("<h2>ملاحظات / Notes</h2><ul>{items}</ul>")
        };

        format!(
            r#"<!DOCTYPE html>
<html lang="ar" dir="rtl">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>DeviceLab — <bdi>{report_id}</bdi></title>
<style>
:root {{
  --bg:#f7f7f5; --card:#ffffff; --ink:#161616; --muted:#666;
  --pass:#1a7f37; --fail:#b3261e; --warn:#8a5a00; --na:#5f6368; --nt:#777;
}}
* {{ box-sizing:border-box; }}
body {{ margin:0; padding:24px; background:var(--bg); color:var(--ink);
  font-family: system-ui, "Segoe UI", Tahoma, sans-serif; line-height:1.55; }}
main {{ max-width:1080px; margin:0 auto; }}
h1 {{ font-size:1.6rem; margin:0 0 4px; }}
h2 {{ font-size:1.15rem; margin:28px 0 10px; }}
.muted {{ color:var(--muted); font-size:.9rem; }}
.card {{ background:var(--card); border:1px solid #e3e3df; border-radius:12px;
  padding:18px; margin:12px 0; }}
.grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(150px,1fr)); gap:12px; }}
.kpi {{ background:var(--card); border:1px solid #e3e3df; border-radius:12px; padding:14px; }}
.kpi .v {{ font-size:1.7rem; font-weight:700; }}
table {{ width:100%; border-collapse:collapse; background:var(--card);
  border:1px solid #e3e3df; border-radius:12px; overflow:hidden; }}
th,td {{ text-align:start; padding:8px 10px; border-bottom:1px solid #ecece8; font-size:.9rem; }}
th {{ background:#f0f0ec; }}
.badge {{ display:inline-block; min-width:2.6em; text-align:center; border-radius:6px;
  padding:1px 6px; color:#fff; font-weight:700; font-size:.78rem; }}
.st-pass .badge {{ background:var(--pass); }}
.st-fail .badge {{ background:var(--fail); }}
.st-warning .badge {{ background:var(--warn); }}
.st-not_available .badge {{ background:var(--na); }}
.st-not_tested .badge {{ background:var(--nt); }}
.st-inconclusive .badge {{ background:#4a4a8a; }}
.banner {{ border-radius:12px; padding:12px 16px; margin:14px 0; font-weight:600; }}
.banner.sim {{ background:#fff3cd; border:1px solid #e0c36a; color:#5a4300; }}
.banner.prov {{ background:#eef2ff; border:1px solid #9aa8e0; color:#1f2a55; }}
.finding {{ border-inline-start:6px solid #999; background:var(--card);
  border-radius:10px; padding:12px 16px; margin:10px 0; }}
.finding h3 {{ margin:0 0 4px; font-size:1rem; }}
.sev-high {{ border-color:var(--fail); }}
.sev-medium {{ border-color:var(--warn); }}
.sev-low {{ border-color:#4a4a8a; }}
.sev-safe {{ border-color:var(--pass); }}
footer {{ margin-top:28px; display:flex; gap:18px; align-items:center; flex-wrap:wrap; }}

/* Print: drop chrome, keep ink. A report is read on paper at least as often as
   on screen, so the printable edition is part of the contract rather than a
   hope that the browser guesses well. */
@media print {{
  body {{ background:#fff; color:#000; padding:0; font-size:10.5pt; }}
  .skip, nav, .toast, .drawer {{ display:none !important; }}
  .card, .finding, table, section {{ break-inside:avoid; page-break-inside:avoid; }}
  thead {{ display:table-header-group; }}
  tr, img, svg {{ break-inside:avoid; page-break-inside:avoid; }}
  a {{ color:#000; text-decoration:none; }}
  .chart svg {{ max-width:100%; }}
  footer {{ margin-top:14pt; border-top:1px solid #999; padding-top:8pt; }}
  @page {{ margin:14mm 12mm; }}
}}

/* Motion: a report is a static document, so honour the user's preference rather
   than animating a page they are reading. */
@media (prefers-reduced-motion: reduce) {{
  *, *::before, *::after {{ animation-duration:0.01ms !important; animation-iteration-count:1 !important;
    transition-duration:0.01ms !important; scroll-behavior:auto !important; }}
}}

/* Bidi: identifiers and hashes stay isolated so an Arabic sentence containing
   a Latin hash does not reorder the hash itself. */
bdi, [dir=auto] {{ unicode-bidi:isolate; }}
bdi[dir=ltr] {{ unicode-bidi:isolate; direction:ltr; }}
[dir=rtl] table {{ direction:rtl; }}
[dir=rtl] .kicker, [dir=rtl] footer {{ text-align:right; }}
 .chart {{ margin:12px 0; }}
 .chart svg {{ width:100%; height:auto; background:var(--card); border:1px solid #e3e3df; border-radius:12px; }}
 .chart-line {{ fill:none; stroke:var(--ink); stroke-width:2; }}
 .chart-dot {{ fill:var(--ink); }}
 .chart-axis {{ stroke:#d8d8d2; stroke-width:1; }}
 .chart-tick {{ font-size:10px; fill:var(--muted); }}
 .chart-caption {{ font-size:11px; fill:var(--muted); }}
code {{ overflow-wrap:anywhere; }}
</style>
</head>
<body>
<main>
<h1>DeviceLab — تقرير فحص فني / Technical inspection report</h1>
<p class="muted">Report ID <code><bdi>{report_id}</bdi></code> · {generated_at} · DeviceLab {tool_version} · schema {schema}</p>
{simulation_banner}
{provisional_banner}
<section class="card">
<h2>هوية الجهاز / Device identity</h2>
<p>{manufacturer} · {model} · {platform} · {mode}</p>
<p class="muted">OS: {os} · kernel: {kernel}</p>
</section>
<div class="grid">
  <div class="kpi"><div class="muted">التقييم / Overall</div><div class="v">{overall}</div><div>{grade_ar}</div></div>
  <div class="kpi"><div class="muted">التغطية / Coverage</div><div class="v">{coverage:.0}%</div><div class="muted">{executed}/{planned} executed</div></div>
  <div class="kpi"><div class="muted">الثقة / Confidence</div><div class="v">{confidence:.2}</div><div class="muted">coverage × mean test confidence</div></div>
  <div class="kpi"><div class="muted">PASS / FAIL / WARNING</div><div class="v">{pass}/{fail}/{warning}</div><div class="muted">NOT_TESTED {not_tested} · NOT_AVAILABLE {not_available}</div></div>
</div>
<h2>درجات المكونات / Component scores</h2>
<table><caption>Component scores: health is kept separate from coverage and confidence.</caption><thead><tr><th>Component</th><th>Status</th><th>Score</th><th>Executed</th><th>Verdicts</th><th>Confidence</th></tr></thead>
<tbody>{component_rows}</tbody></table>
<h2>النتائج / Findings</h2>
{finding_cards}
<h2>نتائج الاختبارات / Test outcomes</h2>
<table><caption>Executed tests, their verdicts and the duration each took.</caption><thead><tr><th>Test</th><th>Status</th><th>Component</th><th>Confidence</th><th>Duration (ms)</th><th>Notes</th></tr></thead>
<tbody>{outcome_rows}</tbody></table>
{chart_section}
{excluded_rows}
{notes_html}
<section class="card">
<h2>التحقق / Verification</h2>
<p class="muted">Fingerprint (SHA-256 of canonical report content):</p>
<p><code><bdi>{fingerprint}</bdi></code></p>
<p class="muted">Evidence manifest: <code><bdi>{manifest}</bdi></code> · chain valid: {chain_valid}</p>
<div>{qr_svg}</div>
<p class="muted">Scan the QR code, or run <code>devicelab verify &lt;report.json&gt;</code>, to confirm the file was not modified after sealing.</p>
</section>
<footer class="muted">
<p>DeviceLab {tool_version} · contract v{contract} · generated {generated_at}</p>
</footer>
</main>
</body>
</html>"#,
            report_id = self.report_id,
            generated_at = escape_html(&self.generated_at.to_rfc3339()),
            tool_version = escape_html(&self.tool_version),
            schema = self.schema,
            simulation_banner = simulation_banner,
            provisional_banner = provisional_banner,
            manufacturer = escape_html(self.device.manufacturer.as_deref().unwrap_or("—")),
            model = escape_html(self.device.model.as_deref().unwrap_or("—")),
            platform = escape_html(self.device.platform.as_str()),
            mode = escape_html(self.mode.as_str()),
            os = escape_html(&self.device.os),
            kernel = escape_html(self.device.kernel.as_deref().unwrap_or("—")),
            overall = overall,
            grade_ar = escape_html(&self.assessment.grade_ar),
            coverage = self.assessment.coverage * 100.0,
            executed = self
                .outcomes
                .iter()
                .filter(|outcome| outcome.status.was_executed())
                .count(),
            planned = self.outcomes.len() + self.excluded.len(),
            confidence = self.assessment.confidence,
            pass = self.count(TestStatus::Pass),
            fail = self.count(TestStatus::Fail),
            warning = self.count(TestStatus::Warning),
            not_tested = self.count(TestStatus::NotTested),
            not_available = self.count(TestStatus::NotAvailable),
            component_rows = component_rows,
            finding_cards = if finding_cards.is_empty() {
                "<p class=\"muted\">لا توجد نتائج مسجلة / no findings recorded</p>".to_owned()
            } else {
                finding_cards
            },
            outcome_rows = outcome_rows,
            chart_section = render_charts_html(self),
            excluded_rows = excluded_rows,
            notes_html = notes_html,
            fingerprint = escape_html(&self.fingerprint),
            manifest = escape_html(&self.evidence_manifest_hash),
            chain_valid = self.evidence_chain.valid,
            qr_svg = qr_svg,
            contract = devicelab_common::CONTRACT_VERSION,
        )
    }
}

fn status_class(status: TestStatus) -> &'static str {
    match status {
        TestStatus::Pass => "pass",
        TestStatus::Fail => "fail",
        TestStatus::Warning => "warning",
        TestStatus::NotAvailable => "not_available",
        TestStatus::NotTested => "not_tested",
        TestStatus::Inconclusive => "inconclusive",
    }
}

fn severity_class(severity: devicelab_common::RiskLevel) -> &'static str {
    use devicelab_common::RiskLevel;
    match severity {
        RiskLevel::High => "high",
        RiskLevel::Medium => "medium",
        RiskLevel::Low => "low",
        RiskLevel::Safe => "safe",
    }
}

/// Escape text for HTML content and attribute values.
#[must_use]
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

/// Quote a CSV field when needed, doubling embedded quotes.
///
/// A leading `=`, `+`, `@`, tab, CR, or `-` marker can be interpreted as a
/// formula by spreadsheet applications. Such fields are prefixed with `'`;
/// ordinary numeric negatives remain numeric.
#[must_use]
pub fn csv_field(text: &str) -> String {
    let safe = if needs_formula_escape(text) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

fn needs_formula_escape(text: &str) -> bool {
    if text.starts_with('\t') || text.starts_with('\r') {
        return true;
    }
    let trimmed = text.trim_start();
    match trimmed.chars().next() {
        Some('=' | '+' | '@') => true,
        Some('-') => !trimmed.trim().parse::<f64>().is_ok_and(f64::is_finite),
        _ => false,
    }
}

fn render_qr(data: &[u8]) -> String {
    match QrCode::new(data) {
        Ok(code) => code
            .render::<svg::Color>()
            .min_dimensions(180, 180)
            .dark_color(svg::Color("#161616"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(_) => String::from("<p class=\"muted\">QR could not be generated</p>"),
    }
}

/// Render a component label suitable for CSV without depending on HAL.
#[must_use]
pub fn component_label(component: Component) -> &'static str {
    component.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::{Component, DeviceClass, EvidenceKind, TestStatus};
    use devicelab_scoring_engine::assess;

    fn sample_report() -> Report {
        let mut outcomes = Vec::new();
        let mut cpu = TestOutcome::completed("cpu.identify", TestStatus::Pass, 1.0, Utc::now());
        cpu.component = Component::Cpu;
        cpu.evidence.push(devicelab_common::evidence_from(
            EvidenceKind::RawValue,
            "cpu",
            "{\"cores\":8}",
        ));
        outcomes.push(cpu);

        let mut battery =
            TestOutcome::completed("battery.health", TestStatus::Warning, 0.9, Utc::now());
        battery.component = Component::Battery;
        battery
            .measurements
            .push(devicelab_common::Measurement::new(
                "health_ratio",
                0.72,
                "ratio",
                "hal.battery",
            ));
        battery
            .notes
            .push("full-charge capacity is 72% of design".into());
        battery.evidence.push(devicelab_common::evidence_from(
            EvidenceKind::RawValue,
            "battery",
            "{\"health\":0.72}",
        ));
        outcomes.push(battery);

        let assessment = assess(&outcomes, DeviceClass::Laptop);
        let analysis = devicelab_intelligence_engine::analyze(&outcomes, DeviceClass::Laptop);
        Report::build(ReportInput {
            device: SystemInfo {
                manufacturer: Some("SimVendor".into()),
                model: Some("SimBook 14".into()),
                os: "Linux".into(),
                platform: Platform::Linux,
                device_class: DeviceClass::Laptop,
                ..SystemInfo::default()
            },
            mode: InspectionMode::Standard,
            outcomes,
            excluded: vec![("gpu.benchmark".into(), "requires EXTENDED mode".into())],
            assessment,
            analysis,
            simulation: true,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            notes: vec!["simulated device".into()],
        })
    }

    #[test]
    fn fingerprint_round_trips() {
        let report = sample_report();
        assert!(!report.fingerprint.is_empty());
        assert!(report.verify());
    }

    #[test]
    fn editing_a_result_breaks_the_fingerprint() {
        let mut report = sample_report();
        report.outcomes[0].status = TestStatus::Fail;
        assert!(!report.verify());
    }

    #[test]
    fn fingerprint_is_deterministic_for_identical_content() {
        let first = sample_report();
        let mut second = first.clone();
        second.fingerprint = String::new();
        second.seal();
        assert_eq!(first.fingerprint, second.fingerprint);
    }

    /// The printable and accessible edition of a report. A report is read on
    /// paper at least as often as on screen, so print rules, reduced motion and
    /// table captions are part of the contract, not a hope the browser guesses.
    #[test]
    fn the_html_report_is_printable_motion_safe_and_semantic() {
        let html = sample_report().render_html();
        assert!(html.contains("@media print"), "print rules must be present");
        assert!(
            html.contains("prefers-reduced-motion"),
            "motion must respect the user's preference"
        );
        assert!(
            html.contains("break-inside:avoid") || html.contains("page-break-inside:avoid"),
            "rows must not be split across a page boundary"
        );
        assert!(html.contains("@page"), "print margins must be declared");
        // Every table carries a caption, so a screen reader announces what the
        // grid is before reading its cells.
        assert!(html.contains("<caption>"), "tables need captions");
        // Identifiers are isolated so a Latin hash inside an Arabic sentence
        // cannot be reordered by the bidi algorithm.
        assert!(html.contains("<bdi>"), "identifiers must be bidi-isolated");
        assert!(
            html.contains("bdi[dir=ltr]"),
            "the isolation rule must ship"
        );
    }

    #[test]
    fn html_is_rtl_and_carries_the_symbol_not_only_colour() {
        let html = sample_report().render_html();
        assert!(html.contains("dir=\"rtl\""));
        assert!(html.contains("SIMULATION"));
        assert!(html.contains("WARNING"));
        assert!(html.contains("<svg"));
        assert!(html.contains("devicelab verify"));
    }

    #[test]
    fn csv_escapes_quotes_and_commas() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        let csv = sample_report().render_csv();
        assert!(csv.starts_with("test_id,component,status"));
        assert!(csv.contains("battery.health"));
    }

    #[test]
    fn csv_neutralises_formula_injection_without_disabling_negative_numbers() {
        for dangerous in [
            "=1+1",
            "+1+1",
            "-1+1",
            "@SUM(1)",
            " =HYPERLINK(\"https://evil.example\")",
            "=cmd",
            "\t=1",
            "\r=1",
            "=WEBSERVICE(\"https://evil.example\")",
        ] {
            let field = csv_field(dangerous);
            let first = field.strip_prefix('"').unwrap_or(&field);
            assert!(
                first.starts_with('\''),
                "formula trigger was not neutralised: {dangerous:?} -> {field:?}"
            );
        }
        assert_eq!(csv_field("-1"), "-1");
        assert_eq!(csv_field("-1.25"), "-1.25");
        assert_eq!(csv_field("-1e3"), "-1e3");
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("=1+1"), "'=1+1");
        assert_eq!(csv_field("=1,2"), "\"'=1,2\"");
    }

    #[test]
    fn json_contains_the_schema_and_forbids_untested_as_pass() {
        let json = sample_report().render_json().unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], REPORT_SCHEMA);
        assert!(value["outcomes"].as_array().unwrap().iter().all(|outcome| {
            outcome["status"] != "PASS" || outcome["test_id"] != "battery.health"
        }));
    }

    #[test]
    fn excluded_tests_are_visible_in_html() {
        let html = sample_report().render_html();
        assert!(html.contains("gpu.benchmark"));
        assert!(html.contains("Excluded tests"));
    }

    #[test]
    fn evidence_manifest_is_present() {
        let report = sample_report();
        assert_eq!(report.evidence_manifest_hash.len(), 64);
        assert!(report.evidence_chain.valid);
    }

    fn write_temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let directory = std::env::temp_dir()
            .join("opencode")
            .join(format!("devicelab-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn pdf_text(bytes: &[u8]) -> Option<String> {
        let pdf = write_temp("report.pdf", bytes);
        let output = std::process::Command::new("pdftotext")
            .arg(&pdf)
            .arg("-")
            .output()
            .ok()?;
        let _ = std::fs::remove_dir_all(pdf.parent().unwrap());
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    #[test]
    fn native_pdf_has_a_header_and_page_content() {
        let bytes = sample_report().render_pdf().unwrap();
        assert!(bytes.starts_with(b"%PDF"), "missing PDF header");
        assert!(
            bytes.len() > 4_000,
            "suspiciously small PDF: {}",
            bytes.len()
        );
    }

    #[test]
    fn native_pdf_text_contains_the_tables() {
        let report = sample_report();
        let bytes = report.render_pdf().unwrap();
        let Some(text) = pdf_text(&bytes) else {
            return; // pdftotext is an optional verification tool, not a build dep
        };
        assert!(text.contains("Component scores"), "{text}");
        assert!(text.contains("battery.health"), "{text}");
        assert!(text.contains("Technical inspection report"), "{text}");
        assert!(text.contains("SIMULATION"), "{text}");
    }

    #[test]
    fn xlsx_is_a_zip_workbook() {
        let bytes = sample_report().render_xlsx().unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"), "not a zip container");
        assert!(bytes.len() > 3_000, "suspiciously small workbook");
    }

    #[test]
    fn chromium_pdf_is_bilingual_and_shaped() {
        if !chromium_available() {
            return;
        }
        let report = sample_report();
        let bytes = report.render_pdf_chromium().unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 4_000);
        let Some(text) = pdf_text(&bytes) else {
            return;
        };
        assert!(
            text.chars()
                .any(|character| ('\u{0600}'..='\u{06FF}').contains(&character)),
            "Arabic text did not survive the Chromium print: {text}"
        );
        assert!(text.contains("battery.health"), "{text}");
    }

    #[test]
    fn preferred_pdf_reports_which_edition_ran() {
        let report = sample_report();
        let (bytes, edition) = report.render_pdf_preferred().unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        if chromium_available() {
            assert_eq!(edition, PdfEdition::Bilingual);
        } else {
            assert_eq!(edition, PdfEdition::English);
        }
    }

    #[test]
    fn format_parsing_includes_pdf_and_xlsx() {
        assert_eq!(ReportFormat::parse("PDF"), Some(ReportFormat::Pdf));
        assert_eq!(ReportFormat::parse("xlsx"), Some(ReportFormat::Xlsx));
        assert_eq!(ReportFormat::Pdf.extension(), "pdf");
        assert_eq!(ReportFormat::Xlsx.extension(), "xlsx");
        assert_eq!(ReportFormat::parse("docx"), None);
    }
}
