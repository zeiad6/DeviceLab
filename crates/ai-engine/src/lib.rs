//! Evidence-grounded diagnostic narratives.
//!
//! The deterministic engine decides; this crate only explains. A sealed report
//! is reduced to an evidence package, a language model is asked for prose in a
//! strict JSON shape, and every identifier and percentage in that prose is
//! checked against the package before it is accepted. A narrative that invents
//! a finding id, an unknown test, a percentage that no measurement supports, or
//! a repair verdict that contradicts the deterministic assessment is rejected.
//!
//! When no model is reachable — or when it twice returns a narrative that fails
//! validation — [`compose`] returns a rule-based narrative built directly from
//! the findings. That fallback cannot invent anything because it only copies
//! fields that already exist, and it is labelled as machine-free in the output.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use devicelab_common::{Component, RiskLevel, TestStatus};
use devicelab_reporting_engine::Report;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub mod client;
pub mod models;
pub mod server;

pub use client::{Composition, LlmConfig, NarrativeSource, compose};
pub use models::{
    DEFAULT_MODEL_ID, DownloadOutcome, DownloadProgress, download_model, model_path, models_dir,
    partial_path, requires_license_acceptance,
};
pub use server::{LlamaServer, LlamaServerConfig, health};

/// Version of the narrative contract. Bumped when a field changes meaning.
pub const NARRATIVE_SCHEMA: u32 = 1;

pub const MAX_HEADLINE_CHARS: usize = 160;
pub const MAX_SUMMARY_CHARS: usize = 1_200;
pub const MAX_SECTION_CHARS: usize = 2_400;
pub const MAX_SECTIONS: usize = 8;
pub const MAX_LIMITATIONS: usize = 8;

/// How closely a percentage in the prose must match a number in the package.
const PERCENT_TOLERANCE: f64 = 1.0;

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("model file: {0}")]
    Io(#[from] std::io::Error),
    #[error("model manifest: {0}")]
    Manifest(String),
    #[error("model directory: {0}")]
    Directory(String),
    #[error("model download: {0}")]
    Download(String),
    #[error("model server: {0}")]
    Server(String),
    #[error("model request failed: {0}")]
    Transport(String),
    #[error("model returned HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("model returned no message content")]
    Empty,
    #[error("model response was not JSON: {0}")]
    InvalidJson(String),
}

/// One component as the narrator is allowed to see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageComponent {
    pub component: Component,
    pub status: String,
    pub score: Option<f32>,
    pub confidence: f32,
    pub executed: usize,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub not_available: usize,
    pub not_tested: usize,
}

/// One deterministic finding, reduced to what an explanation needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageFinding {
    pub id: Uuid,
    pub rule_id: String,
    pub component: Component,
    pub severity: RiskLevel,
    pub confidence: f32,
    pub title_en: String,
    pub title_ar: String,
    pub detail_en: String,
    pub detail_ar: String,
    pub test_ids: Vec<String>,
    pub evidence_ids: Vec<Uuid>,
}

/// One executed test and the first measurement, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageOutcome {
    pub test_id: String,
    pub component: Component,
    pub status: TestStatus,
    pub measurement: Option<String>,
    pub note: Option<String>,
}

/// Everything the narrator may use, and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidencePackage {
    pub report_id: Uuid,
    pub device_label: String,
    pub platform: String,
    pub simulation: bool,
    pub grade_en: String,
    pub grade_ar: String,
    pub overall: Option<f32>,
    pub coverage: f32,
    pub confidence: f32,
    pub provisional: bool,
    /// Derived by rules, never by the model.
    pub recommend_repair: bool,
    pub components: Vec<PackageComponent>,
    pub findings: Vec<PackageFinding>,
    pub outcomes: Vec<PackageOutcome>,
    /// Tests that could not run, with the reason the device gave.
    pub evidence_gaps: Vec<String>,
    pub limitations: Vec<String>,
}

impl EvidencePackage {
    /// Reduce a sealed report to the narrator's evidence package.
    #[must_use]
    pub fn from_report(report: &Report) -> Self {
        let device_label = match (
            report.device.manufacturer.as_deref(),
            report.device.model.as_deref(),
        ) {
            (Some(manufacturer), Some(model)) => format!("{manufacturer} {model}"),
            (Some(manufacturer), None) => manufacturer.to_owned(),
            (None, Some(model)) => model.to_owned(),
            (None, None) => "Unreported device".to_owned(),
        };

        let components = report
            .assessment
            .components
            .iter()
            .map(|score| PackageComponent {
                component: score.component,
                status: score.status.as_str().to_owned(),
                score: score.score,
                confidence: score.confidence,
                executed: score.executed,
                passed: score.passed,
                warnings: score.warnings,
                failed: score.failed,
                not_available: score.not_available,
                not_tested: score.not_tested,
            })
            .collect();

        let findings = report
            .analysis
            .findings
            .iter()
            .map(|finding| PackageFinding {
                id: finding.id,
                rule_id: finding.rule_id.clone(),
                component: finding.component,
                severity: finding.severity,
                confidence: finding.confidence,
                title_en: finding.title_en.clone(),
                title_ar: finding.title_ar.clone(),
                detail_en: finding.detail_en.clone(),
                detail_ar: finding.detail_ar.clone(),
                test_ids: finding.test_ids.clone(),
                evidence_ids: finding.evidence_ids.clone(),
            })
            .collect();

        let outcomes: Vec<PackageOutcome> = report
            .outcomes
            .iter()
            .map(|outcome| PackageOutcome {
                test_id: outcome.test_id.clone(),
                component: outcome.component,
                status: outcome.status,
                measurement: outcome.measurements.first().map(|measurement| {
                    format!(
                        "{} = {:.3} {}",
                        measurement.name, measurement.value, measurement.unit
                    )
                }),
                note: outcome.notes.first().cloned(),
            })
            .collect();

        let mut evidence_gaps = Vec::new();
        for outcome in &report.outcomes {
            if matches!(
                outcome.status,
                TestStatus::NotAvailable | TestStatus::NotTested
            ) {
                let reason = outcome
                    .error
                    .as_ref()
                    .map(|error| error.message.clone())
                    .or_else(|| outcome.notes.first().cloned())
                    .unwrap_or_else(|| "no reason recorded".to_owned());
                evidence_gaps.push(format!(
                    "{} ({}) - {reason}",
                    outcome.test_id,
                    outcome.status.as_str()
                ));
            }
        }
        for excluded in &report.excluded {
            evidence_gaps.push(format!(
                "{} (excluded) - {}",
                excluded.test_id, excluded.reason
            ));
        }

        let mut limitations = report.notes.clone();
        if report.simulation {
            limitations.push(
                "Results come from the deterministic simulator, not from physical hardware."
                    .to_owned(),
            );
        }
        if report.assessment.provisional {
            limitations
                .push("Coverage is below 50%; the grade describes executed tests only.".to_owned());
        }
        if !evidence_gaps.is_empty() {
            limitations.push(format!(
                "{} planned test(s) did not produce a verdict on this device.",
                evidence_gaps.len()
            ));
        }

        let recommend_repair = report
            .analysis
            .findings
            .iter()
            .any(|finding| finding.severity >= RiskLevel::Medium)
            || report
                .outcomes
                .iter()
                .any(|outcome| outcome.status == TestStatus::Fail);

        Self {
            report_id: report.report_id,
            device_label,
            platform: report.platform.as_str().to_owned(),
            simulation: report.simulation,
            grade_en: report.assessment.grade_en.clone(),
            grade_ar: report.assessment.grade_ar.clone(),
            overall: report.assessment.overall,
            coverage: report.assessment.coverage,
            confidence: report.assessment.confidence,
            provisional: report.assessment.provisional,
            recommend_repair,
            components,
            findings,
            outcomes,
            evidence_gaps,
            limitations,
        }
    }

    /// Every number the prose may legitimately quote as a percentage.
    #[must_use]
    pub fn allowed_percentages(&self) -> Vec<f64> {
        let mut allowed = vec![
            f64::from(self.coverage) * 100.0,
            f64::from(self.confidence) * 100.0,
        ];
        if let Some(overall) = self.overall {
            allowed.push(f64::from(overall));
        }
        for component in &self.components {
            if let Some(score) = component.score {
                allowed.push(f64::from(score));
            }
            allowed.push(f64::from(component.confidence) * 100.0);
        }
        for finding in &self.findings {
            allowed.push(f64::from(finding.confidence) * 100.0);
        }
        // Counts are legitimate percentages of the plan; the narrator is not
        // allowed to turn them into invented coverage claims, so they are not
        // added here.
        for outcome in &self.outcomes {
            if let Some(measurement) = &outcome.measurement
                && let Some(value) = leading_number(measurement)
            {
                allowed.push(value);
            }
        }
        for gap in &self.evidence_gaps {
            for value in percent_claims(gap) {
                allowed.push(value);
            }
        }
        allowed
    }

    #[must_use]
    pub fn finding_ids(&self) -> BTreeSet<Uuid> {
        self.findings.iter().map(|finding| finding.id).collect()
    }

    #[must_use]
    pub fn test_ids(&self) -> BTreeSet<&str> {
        self.outcomes
            .iter()
            .map(|outcome| outcome.test_id.as_str())
            .collect()
    }
}

/// One cited section of the narrative.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NarrativeSection {
    pub title: String,
    pub body: String,
    /// Finding ids this section explains. Every id must exist in the package.
    pub finding_ids: Vec<Uuid>,
    /// Test ids this section refers to. Every id must exist in the package.
    pub test_ids: Vec<String>,
}

/// What the model (or the fallback) is allowed to return.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Narrative {
    pub schema: u32,
    pub locale: String,
    pub headline: String,
    pub summary: String,
    pub sections: Vec<NarrativeSection>,
    pub limitations: Vec<String>,
    /// Must equal the package's deterministic recommendation.
    pub recommend_repair: bool,
}

impl Narrative {
    /// Reject prose that is not supported by the package.
    ///
    /// # Errors
    /// Returns every violation found, so a repair prompt can name them all.
    pub fn validate(&self, package: &EvidencePackage) -> Result<(), Vec<Violation>> {
        let mut violations = Vec::new();

        if self.schema != NARRATIVE_SCHEMA {
            violations.push(Violation::new(
                "schema",
                format!("expected {NARRATIVE_SCHEMA}, got {}", self.schema),
            ));
        }
        check_text(
            &mut violations,
            "headline",
            &self.headline,
            MAX_HEADLINE_CHARS,
        );
        check_text(&mut violations, "summary", &self.summary, MAX_SUMMARY_CHARS);

        if self.sections.is_empty() {
            violations.push(Violation::new(
                "sections",
                "at least one section is required",
            ));
        }
        if self.sections.len() > MAX_SECTIONS {
            violations.push(Violation::new(
                "sections",
                format!("at most {MAX_SECTIONS} sections are allowed"),
            ));
        }
        for (index, section) in self.sections.iter().enumerate() {
            let field = format!("sections[{index}]");
            check_text(&mut violations, &field, &section.title, MAX_HEADLINE_CHARS);
            check_text(
                &mut violations,
                &format!("{field}.body"),
                &section.body,
                MAX_SECTION_CHARS,
            );
        }
        if self.limitations.len() > MAX_LIMITATIONS {
            violations.push(Violation::new(
                "limitations",
                format!("at most {MAX_LIMITATIONS} limitations are allowed"),
            ));
        }

        let findings = package.finding_ids();
        let tests = package.test_ids();
        for (index, section) in self.sections.iter().enumerate() {
            for id in &section.finding_ids {
                if !findings.contains(id) {
                    violations.push(Violation::new(
                        format!("sections[{index}].finding_ids"),
                        format!("{id} is not a finding in this report"),
                    ));
                }
            }
            for id in &section.test_ids {
                if !tests.contains(id.as_str()) {
                    violations.push(Violation::new(
                        format!("sections[{index}].test_ids"),
                        format!("'{id}' is not a test in this report"),
                    ));
                }
            }
        }

        if self.recommend_repair != package.recommend_repair {
            violations.push(Violation::new(
                "recommend_repair",
                format!(
                    "the evidence says {}, the narrative says {}",
                    package.recommend_repair, self.recommend_repair
                ),
            ));
        }

        let allowed = package.allowed_percentages();
        for (field, text) in self.texts() {
            for claimed in percent_claims(text) {
                if !allowed
                    .iter()
                    .any(|value| (value - claimed).abs() <= PERCENT_TOLERANCE)
                {
                    violations.push(Violation::new(
                        field.clone(),
                        format!("{claimed}% is not supported by any measurement"),
                    ));
                }
            }
            if package.has_failure() {
                for phrase in CONTRADICTING_PHRASES {
                    if text.to_lowercase().contains(phrase) {
                        violations.push(Violation::new(
                            field.clone(),
                            format!("'{phrase}' contradicts a recorded failure"),
                        ));
                    }
                }
            }
        }

        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations)
        }
    }

    /// Every free-text field with the name used in a violation.
    fn texts(&self) -> Vec<(String, &str)> {
        let mut texts = vec![
            ("headline".to_owned(), self.headline.as_str()),
            ("summary".to_owned(), self.summary.as_str()),
        ];
        for (index, section) in self.sections.iter().enumerate() {
            texts.push((format!("sections[{index}].body"), section.body.as_str()));
        }
        texts
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|error| {
            format!("{{\"error\":\"narrative serialisation failed: {error}\"}}")
        })
    }
}

/// A single reason a narrative was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    pub field: String,
    pub problem: String,
}

impl Violation {
    fn new(field: impl Into<String>, problem: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            problem: problem.into(),
        }
    }
}

impl std::fmt::Display for Violation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.field, self.problem)
    }
}

/// Claims that contradict any recorded failure.
const CONTRADICTING_PHRASES: &[&str] = &[
    "no faults",
    "no faults were found",
    "all tests passed",
    "everything passed",
    "device is healthy",
    "no issues",
    "لا توجد أعطال",
    "نجحت جميع الاختبارات",
    "الجهاز سليم",
];

fn check_text(violations: &mut Vec<Violation>, field: &str, text: &str, limit: usize) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        violations.push(Violation::new(field, "must not be empty"));
        return;
    }
    let chars = trimmed.chars().count();
    if chars > limit {
        violations.push(Violation::new(
            field,
            format!("{chars} characters, limit {limit}"),
        ));
    }
    if trimmed
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        violations.push(Violation::new(field, "contains control characters"));
    }
}

impl EvidencePackage {
    #[must_use]
    pub fn has_failure(&self) -> bool {
        self.outcomes
            .iter()
            .any(|outcome| outcome.status == TestStatus::Fail)
            || self
                .findings
                .iter()
                .any(|finding| finding.severity >= RiskLevel::High)
    }
}

fn leading_number(text: &str) -> Option<f64> {
    let start = text.find('=').map_or(0, |index| index + 1);
    text[start..]
        .split_whitespace()
        .next()
        .and_then(|token| token.trim_end_matches([',', '%']).parse().ok())
}

/// Extract every `NN%` / `NN.N٪` claim from a sentence.
fn percent_claims(text: &str) -> Vec<f64> {
    let characters: Vec<char> = text.chars().collect();
    let mut claims = Vec::new();
    for (index, character) in characters.iter().enumerate() {
        if *character != '%' && *character != '\u{066A}' {
            continue;
        }
        let mut start = index;
        while start > 0 && characters[start - 1] == ' ' {
            start -= 1;
        }
        let end = start;
        while start > 0 {
            let candidate = characters[start - 1];
            if candidate.is_ascii_digit() || candidate == '.' || candidate == '-' {
                start -= 1;
            } else {
                break;
            }
        }
        if start == end {
            continue;
        }
        let number: String = characters[start..end].iter().collect();
        if let Ok(value) = number.parse::<f64>() {
            claims.push(value);
        }
    }
    claims
}

// ---------------------------------------------------------------------------
// Rule-based fallback
// ---------------------------------------------------------------------------

/// A narrative that only copies fields from the package. No model involved.
#[must_use]
pub fn fallback(package: &EvidencePackage, locale: &str) -> Narrative {
    let arabic = locale.starts_with("ar");
    let (headline, summary, sections) = if arabic {
        fallback_arabic(package)
    } else {
        fallback_english(package)
    };
    let mut limitations = package.limitations.clone();
    limitations.push(
        if arabic {
            "كُتب هذا النص بقواعد ثابتة دون نموذج لغوي."
        } else {
            "Written by deterministic rules; no language model was used."
        }
        .to_owned(),
    );
    limitations.truncate(MAX_LIMITATIONS);

    Narrative {
        schema: NARRATIVE_SCHEMA,
        locale: locale.to_owned(),
        headline,
        summary,
        sections,
        limitations,
        recommend_repair: package.recommend_repair,
    }
}

fn fallback_english(package: &EvidencePackage) -> (String, String, Vec<NarrativeSection>) {
    let headline = match package.overall {
        Some(overall) => format!(
            "{} - overall {overall:.1} of 100 on {:.1}% coverage",
            package.grade_en,
            f64::from(package.coverage) * 100.0
        ),
        None => format!(
            "{} - no numeric score; {:.1}% of the plan produced a verdict",
            package.grade_en,
            f64::from(package.coverage) * 100.0
        ),
    };

    let executed = package
        .outcomes
        .iter()
        .filter(|outcome| outcome.status.was_executed())
        .count();
    let failed = package
        .outcomes
        .iter()
        .filter(|outcome| outcome.status == TestStatus::Fail)
        .count();
    let mut summary = format!(
        "{} of {} planned tests produced a verdict; {failed} failed and {} findings were raised. \
         Uncertainty is {:.0}%.",
        executed,
        package.outcomes.len() + package.evidence_gaps.len(),
        package.findings.len(),
        (1.0 - f64::from(package.confidence)) * 100.0
    );
    if package.recommend_repair {
        summary.push_str(" The deterministic rules recommend repair or a closer look.");
    } else {
        summary.push_str(" The deterministic rules found nothing that requires repair.");
    }
    if package.simulation {
        summary.push_str(" These results come from the simulator, not from hardware.");
    }

    let mut sections = Vec::new();
    for component in &package.components {
        let findings: Vec<&PackageFinding> = package
            .findings
            .iter()
            .filter(|finding| finding.component == component.component)
            .collect();
        let mut body = match component.score {
            Some(score) => format!(
                "Status {}. Score {score:.1}. {} of {} planned tests ran.",
                component.status,
                component.executed,
                component.executed + component.not_available + component.not_tested
            ),
            None => format!(
                "Status {}. No score: {} of {} planned tests ran, so the component could not be graded.",
                component.status,
                component.executed,
                component.executed + component.not_available + component.not_tested
            ),
        };
        if findings.is_empty() {
            body.push_str(" No deterministic finding was raised for this component.");
        } else {
            for finding in &findings {
                let _ = write!(
                    body,
                    " {} ({:?}): {}",
                    finding.rule_id, finding.severity, finding.title_en
                );
            }
        }
        let test_ids: Vec<String> = package
            .outcomes
            .iter()
            .filter(|outcome| outcome.component == component.component)
            .map(|outcome| outcome.test_id.clone())
            .collect();
        sections.push(NarrativeSection {
            title: format!("{:?}", component.component),
            body,
            finding_ids: findings.iter().map(|finding| finding.id).collect(),
            test_ids,
        });
    }

    (headline, summary, sections)
}

fn fallback_arabic(package: &EvidencePackage) -> (String, String, Vec<NarrativeSection>) {
    let headline = match package.overall {
        Some(overall) => format!(
            "{} - الدرجة الكلية {overall:.1} من 100 على تغطية {:.1}%",
            package.grade_ar,
            f64::from(package.coverage) * 100.0
        ),
        None => format!(
            "{} - لا توجد درجة رقمية؛ {:.1}% من الخطة أعطت حكماً",
            package.grade_ar,
            f64::from(package.coverage) * 100.0
        ),
    };

    let executed = package
        .outcomes
        .iter()
        .filter(|outcome| outcome.status.was_executed())
        .count();
    let failed = package
        .outcomes
        .iter()
        .filter(|outcome| outcome.status == TestStatus::Fail)
        .count();
    let mut summary = format!(
        "{} من {} اختباراً مخططاً أعطت حكماً؛ فشل {failed} وظهرت {} ملاحظة. نسبة عدم اليقين {:.0}%.",
        executed,
        package.outcomes.len() + package.evidence_gaps.len(),
        package.findings.len(),
        (1.0 - f64::from(package.confidence)) * 100.0
    );
    if package.recommend_repair {
        summary.push_str(" القواعد الحتمية توصي بالإصلاح أو بفحص أدق.");
    } else {
        summary.push_str(" لم تجد القواعد الحتمية ما يستوجب الإصلاح.");
    }
    if package.simulation {
        summary.push_str(" هذه النتائج من المحاكي وليست من عتاد حقيقي.");
    }

    let mut sections = Vec::new();
    for component in &package.components {
        let findings: Vec<&PackageFinding> = package
            .findings
            .iter()
            .filter(|finding| finding.component == component.component)
            .collect();
        let mut body = match component.score {
            Some(score) => format!(
                "الحالة {}. الدرجة {score:.1}. نُفِّذ {} من {} اختباراً مخططاً.",
                component.status,
                component.executed,
                component.executed + component.not_available + component.not_tested
            ),
            None => format!(
                "الحالة {}. لا توجد درجة: نُفِّذ {} من {} اختباراً مخططاً، فلا يمكن تقييم المكوّن.",
                component.status,
                component.executed,
                component.executed + component.not_available + component.not_tested
            ),
        };
        if findings.is_empty() {
            body.push_str(" لم تُطلق أي ملاحظة حتمية على هذا المكوّن.");
        } else {
            for finding in &findings {
                let _ = write!(
                    body,
                    " {} ({:?}): {}",
                    finding.rule_id, finding.severity, finding.title_ar
                );
            }
        }
        let test_ids: Vec<String> = package
            .outcomes
            .iter()
            .filter(|outcome| outcome.component == component.component)
            .map(|outcome| outcome.test_id.clone())
            .collect();
        sections.push(NarrativeSection {
            title: format!("{:?}", component.component),
            body,
            finding_ids: findings.iter().map(|finding| finding.id).collect(),
            test_ids,
        });
    }

    (headline, summary, sections)
}

// ---------------------------------------------------------------------------
// Model manifest and verification
// ---------------------------------------------------------------------------

/// Publisher location and expected content of a model file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSource {
    /// HTTPS URL of the GGUF file.
    pub url: String,
    /// SHA-256 the publisher advertises for the complete file.
    pub sha256: String,
    /// Exact byte length.
    pub bytes: u64,
}

/// A local model the operator can point the composer at. Weights are never
/// shipped with DeviceLab; the manifest records what to verify if installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub id: String,
    pub file: String,
    pub parameters: String,
    pub quantization: String,
    pub context_tokens: u32,
    pub license: String,
    /// Where the licence can be read; required in practice for terms that are
    /// not Apache-2.0.
    #[serde(default)]
    pub license_url: Option<String>,
    pub languages: Vec<String>,
    /// Pinned SHA-256, or `null` until an operator records a hash they trust.
    pub sha256: Option<String>,
    pub bytes: Option<u64>,
    /// Downloadable copy. `None` means the model is installed manually.
    #[serde(default)]
    pub source: Option<ModelSource>,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub schema: u32,
    pub updated: String,
    pub models: Vec<ModelEntry>,
}

impl ModelManifest {
    /// The manifest compiled into the binary.
    ///
    /// # Errors
    /// Fails when the embedded JSON is malformed or repeats an id.
    pub fn embedded() -> Result<Self, AiError> {
        Self::parse(include_str!("../models/manifest.json"))
    }

    /// # Errors
    /// Fails on malformed JSON, duplicate ids or a malformed hash.
    pub fn parse(source: &str) -> Result<Self, AiError> {
        let manifest: Self = serde_json::from_str(source)
            .map_err(|error| AiError::Manifest(format!("invalid JSON: {error}")))?;
        let mut seen = BTreeSet::new();
        for model in &manifest.models {
            if !seen.insert(model.id.clone()) {
                return Err(AiError::Manifest(format!(
                    "duplicate model id '{}'",
                    model.id
                )));
            }
            if model.context_tokens == 0 {
                return Err(AiError::Manifest(format!(
                    "model '{}' has no context size",
                    model.id
                )));
            }
            models::validate_file_name(&model.file)?;
            if let Some(hash) = &model.sha256
                && (hash.len() != 64
                    || !hash.chars().all(|character| character.is_ascii_hexdigit()))
            {
                return Err(AiError::Manifest(format!(
                    "model '{}' has a malformed SHA-256",
                    model.id
                )));
            }
            if let Some(source) = &model.source {
                if !source.url.starts_with("https://") {
                    return Err(AiError::Manifest(format!(
                        "model '{}' has a non-HTTPS download URL",
                        model.id
                    )));
                }
                if source.sha256.len() != 64
                    || !source
                        .sha256
                        .chars()
                        .all(|character| character.is_ascii_hexdigit())
                {
                    return Err(AiError::Manifest(format!(
                        "model '{}' source has a malformed SHA-256",
                        model.id
                    )));
                }
                if source.bytes == 0 {
                    return Err(AiError::Manifest(format!(
                        "model '{}' source has no byte length",
                        model.id
                    )));
                }
                let entry_sha = model.sha256.as_deref().ok_or_else(|| {
                    AiError::Manifest(format!(
                        "model '{}' has a source but no pinned SHA-256",
                        model.id
                    ))
                })?;
                if !entry_sha.eq_ignore_ascii_case(&source.sha256)
                    || model.bytes != Some(source.bytes)
                {
                    return Err(AiError::Manifest(format!(
                        "model '{}' source pins disagree with its own pins",
                        model.id
                    )));
                }
            }
        }
        Ok(manifest)
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|model| model.id == id)
    }
}

/// Result of checking a model file against its manifest entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelVerification {
    pub id: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub size_matches: bool,
    pub hash_matches: bool,
}

/// Stream a model file and compare it against the pinned size and hash.
///
/// # Errors
/// Fails when the file cannot be read, or when the entry has no pinned hash.
/// A mismatch is reported in the value, not as an error, so the caller can
/// print the computed hash for the operator to pin.
pub fn verify_model(path: &Path, entry: &ModelEntry) -> Result<ModelVerification, AiError> {
    let expected = entry.sha256.as_ref().ok_or_else(|| {
        AiError::Manifest(format!(
            "model '{}' has no pinned SHA-256; run `devicelab ai pin` after installing it",
            entry.id
        ))
    })?;
    let mut file = std::fs::File::open(path)?;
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
    let sha256 = hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut acc, byte| {
            let _ = write!(acc, "{byte:02x}");
            acc
        });
    Ok(ModelVerification {
        id: entry.id.clone(),
        path: path.display().to_string(),
        bytes,
        sha256: sha256.clone(),
        size_matches: entry.bytes.is_none_or(|expected| expected == bytes),
        hash_matches: sha256.eq_ignore_ascii_case(expected),
    })
}

/// Compute the SHA-256 of a file without a manifest entry, for `ai pin`.
///
/// # Errors
/// Fails when the file cannot be read.
pub fn sha256_file(path: &Path) -> Result<(u64, String), AiError> {
    let mut file = std::fs::File::open(path)?;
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
    let sha256 = hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut acc, byte| {
            let _ = write!(acc, "{byte:02x}");
            acc
        });
    Ok((bytes, sha256))
}

/// Default request timeout for a local model.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(component: Component, severity: RiskLevel) -> PackageFinding {
        PackageFinding {
            id: Uuid::new_v4(),
            rule_id: "RULE-TEST".to_owned(),
            component,
            severity,
            confidence: 0.9,
            title_en: "Battery health is low".to_owned(),
            title_ar: "صحة البطارية منخفضة".to_owned(),
            detail_en: "Measured capacity is below the design capacity.".to_owned(),
            detail_ar: "السعة المقاسة أقل من سعة التصميم.".to_owned(),
            test_ids: vec!["battery.health".to_owned()],
            evidence_ids: vec![Uuid::new_v4()],
        }
    }

    fn package() -> EvidencePackage {
        EvidencePackage {
            report_id: Uuid::new_v4(),
            device_label: "Test Laptop".to_owned(),
            platform: "linux".to_owned(),
            simulation: false,
            grade_en: "Needs attention".to_owned(),
            grade_ar: "يحتاج انتباهاً".to_owned(),
            overall: Some(62.5),
            coverage: 0.5,
            confidence: 0.5,
            provisional: false,
            recommend_repair: true,
            components: vec![PackageComponent {
                component: Component::Battery,
                status: "FAIL".to_owned(),
                score: Some(0.0),
                confidence: 0.8,
                executed: 2,
                passed: 1,
                warnings: 0,
                failed: 1,
                not_available: 0,
                not_tested: 0,
            }],
            findings: vec![finding(Component::Battery, RiskLevel::High)],
            outcomes: vec![PackageOutcome {
                test_id: "battery.health".to_owned(),
                component: Component::Battery,
                status: TestStatus::Fail,
                measurement: Some("health_percent = 62.500 %".to_owned()),
                note: None,
            }],
            evidence_gaps: vec!["storage.health (NOT_AVAILABLE) - denied".to_owned()],
            limitations: vec!["One device only.".to_owned()],
        }
    }

    fn sample_narrative(package: &EvidencePackage) -> Narrative {
        Narrative {
            schema: NARRATIVE_SCHEMA,
            locale: "en".to_owned(),
            headline: "Battery health is low".to_owned(),
            summary: "The battery scored 0.0 on 50.0% coverage.".to_owned(),
            sections: vec![NarrativeSection {
                title: "Battery".to_owned(),
                body: "One test failed; health measured 62.5%.".to_owned(),
                finding_ids: vec![package.findings[0].id],
                test_ids: vec!["battery.health".to_owned()],
            }],
            limitations: vec!["One device only.".to_owned()],
            recommend_repair: true,
        }
    }

    #[test]
    fn a_supported_narrative_validates() {
        let package = package();
        let narrative = sample_narrative(&package);
        assert!(narrative.validate(&package).is_ok());
    }

    #[test]
    fn invented_finding_ids_are_rejected() {
        let package = package();
        let mut narrative = sample_narrative(&package);
        narrative.sections[0].finding_ids.push(Uuid::new_v4());
        let violations = narrative.validate(&package).unwrap_err();
        assert!(violations.iter().any(|v| v.field.contains("finding_ids")));
    }

    #[test]
    fn invented_tests_are_rejected() {
        let package = package();
        let mut narrative = sample_narrative(&package);
        narrative.sections[0].test_ids.push("gpu.burn".to_owned());
        let violations = narrative.validate(&package).unwrap_err();
        assert!(violations.iter().any(|v| v.field.contains("test_ids")));
    }

    #[test]
    fn invented_percentages_are_rejected() {
        let package = package();
        let mut narrative = sample_narrative(&package);
        narrative.summary = "Confidence is 95% and nothing else matters.".to_owned();
        let violations = narrative.validate(&package).unwrap_err();
        assert!(
            violations
                .iter()
                .any(|v| v.problem.contains("95") && v.problem.contains('%'))
        );
    }

    #[test]
    fn a_contradicting_verdict_is_rejected() {
        let package = package();
        let mut narrative = sample_narrative(&package);
        narrative.recommend_repair = false;
        assert!(narrative.validate(&package).is_err());

        let mut narrative = sample_narrative(&package);
        narrative.summary = "No faults were found on this device.".to_owned();
        let violations = narrative.validate(&package).unwrap_err();
        assert!(violations.iter().any(|v| v.problem.contains("contradicts")));
    }

    #[test]
    fn limits_are_enforced() {
        let package = package();
        let mut narrative = sample_narrative(&package);
        narrative.headline = "x".repeat(MAX_HEADLINE_CHARS + 1);
        assert!(narrative.validate(&package).is_err());

        let mut narrative = sample_narrative(&package);
        narrative.sections.clear();
        assert!(narrative.validate(&package).is_err());
    }

    #[test]
    fn percent_extraction_handles_arabic_and_rounding() {
        assert_eq!(percent_claims("coverage 33.3% only"), vec![33.3]);
        assert_eq!(percent_claims("التغطية 33.3٪ فقط"), vec![33.3]);
        assert!(percent_claims("no percentage here").is_empty());
        assert_eq!(percent_claims("100% and -5%"), vec![100.0, -5.0]);
    }

    #[test]
    fn the_fallback_validates_against_its_own_package() {
        let package = package();
        for locale in ["en", "ar", "fr"] {
            let narrative = fallback(&package, locale);
            assert!(
                narrative.validate(&package).is_ok(),
                "{locale}: {:?}",
                narrative.validate(&package).unwrap_err()
            );
            assert_eq!(narrative.recommend_repair, package.recommend_repair);
            assert!(narrative.limitations.len() <= MAX_LIMITATIONS);
        }
    }

    #[test]
    fn the_fallback_is_honest_about_being_machine_free() {
        let narrative = fallback(&package(), "ar");
        assert!(
            narrative
                .limitations
                .iter()
                .any(|line| line.contains("نموذج لغوي"))
        );
        assert!(narrative.headline.contains("الدرجة الكلية"));
    }

    #[test]
    fn manifest_parses_and_rejects_duplicates_and_bad_hashes() {
        let manifest = ModelManifest::embedded().expect("embedded manifest");
        assert!(!manifest.models.is_empty());
        let default = manifest
            .get("qwen2.5-1.5b-instruct-q4_k_m")
            .expect("default model");
        assert_eq!(default.license, "Apache-2.0");
        assert!(default.source.is_some(), "default model must be pullable");
        let larger = manifest
            .get("qwen2.5-3b-instruct-q4_k_m")
            .expect("3B model");
        assert!(larger.source.is_some());
        assert!(!requires_license_acceptance(default));
        assert!(requires_license_acceptance(larger));

        let duplicate = r#"{"schema":1,"updated":"2026-12-07","models":[
            {"id":"a","file":"a.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":null,"bytes":null,"notes":""},
            {"id":"a","file":"b.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":null,"bytes":null,"notes":""}
        ]}"#;
        assert!(ModelManifest::parse(duplicate).is_err());

        let bad_hash = r#"{"schema":1,"updated":"2026-12-07","models":[
            {"id":"a","file":"a.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":"nope","bytes":null,"notes":""}
        ]}"#;
        assert!(ModelManifest::parse(bad_hash).is_err());

        let unsafe_name = r#"{"schema":2,"updated":"2026-12-07","models":[
            {"id":"a","file":"../a.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":null,"bytes":null,"notes":""}
        ]}"#;
        assert!(ModelManifest::parse(unsafe_name).is_err());

        let plain_http = r#"{"schema":2,"updated":"2026-12-07","models":[
            {"id":"a","file":"a.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":"0000000000000000000000000000000000000000000000000000000000000000","bytes":1,"source":{"url":"http://example.com/a.gguf","sha256":"0000000000000000000000000000000000000000000000000000000000000000","bytes":1},"notes":""}
        ]}"#;
        assert!(ModelManifest::parse(plain_http).is_err());

        let disagreeing_source = r#"{"schema":2,"updated":"2026-12-07","models":[
            {"id":"a","file":"a.gguf","parameters":"3B","quantization":"Q4","context_tokens":4096,"license":"Apache-2.0","languages":["en"],"sha256":"0000000000000000000000000000000000000000000000000000000000000000","bytes":1,"source":{"url":"https://example.com/a.gguf","sha256":"1111111111111111111111111111111111111111111111111111111111111111","bytes":1},"notes":""}
        ]}"#;
        assert!(ModelManifest::parse(disagreeing_source).is_err());
    }

    #[test]
    fn model_verification_detects_a_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.gguf");
        std::fs::write(&path, b"not really a model").unwrap();
        let (bytes, sha256) = sha256_file(&path).unwrap();
        assert_eq!(bytes, 18);

        let entry = ModelEntry {
            id: "test".to_owned(),
            file: "model.gguf".to_owned(),
            parameters: "0".to_owned(),
            quantization: "none".to_owned(),
            context_tokens: 1,
            license: "test".to_owned(),
            license_url: None,
            languages: vec![],
            sha256: Some(sha256.clone()),
            bytes: Some(bytes),
            source: None,
            notes: String::new(),
        };
        let verification = verify_model(&path, &entry).unwrap();
        assert!(verification.hash_matches && verification.size_matches);

        let mut wrong = entry;
        wrong.sha256 = Some("0".repeat(64));
        let verification = verify_model(&path, &wrong).unwrap();
        assert!(!verification.hash_matches);

        wrong.sha256 = None;
        assert!(verify_model(&path, &wrong).is_err());
    }
}
