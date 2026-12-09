//! Diagnostic test framework and the built-in test suite.
//!
//! Every test is an independent unit that declares its supported platforms,
//! inspection depth, risk, estimated duration and timeout. Tests only read
//! data through the hardware abstraction layer; they never touch an OS API
//! directly.

mod builtin;
mod physical;

pub use builtin::{builtin_tests, definitions};
pub use physical::{
    InspectionArea, InspectionError, InspectionFinding, InspectionItem, PhysicalInspection,
};

use std::sync::Arc;

use devicelab_common::{Component, InspectionMode, Platform, RiskLevel, TestOutcome, TestStatus};
use devicelab_hal::HardwareProvider;

/// Static description of a test. Reported in the UI, the report and the
/// exported test catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct TestDefinition {
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_ar: &'static str,
    pub component: Component,
    /// Lowest inspection depth that includes this test.
    pub min_mode: InspectionMode,
    pub estimated_ms: u64,
    /// Hard budget enforced by the orchestrator.
    pub timeout_ms: u64,
    pub risk: RiskLevel,
    pub requires_privilege: bool,
    /// Exclusive tests must not run concurrently with any other test.
    pub exclusive: bool,
    /// Empty means "all platforms".
    pub platforms: &'static [Platform],
}

impl TestDefinition {
    #[must_use]
    pub fn supports(&self, platform: Platform) -> bool {
        self.platforms.is_empty() || self.platforms.contains(&platform)
    }
}

/// Context handed to a test at execution time.
pub struct TestContext<'a> {
    pub provider: &'a dyn HardwareProvider,
    /// Operator-entered physical inspection findings, when the caller supplied
    /// them. A test that needs this data reports the honest gap when it is
    /// absent: the checklist is never inferred from hardware.
    pub physical: Option<&'a PhysicalInspection>,
}

/// A runnable diagnostic test.
#[async_trait::async_trait]
pub trait DiagnosticTest: Send + Sync {
    fn definition(&self) -> &'static TestDefinition;

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome;
}

/// Plan for one run: tests that will execute and tests excluded up front.
#[derive(Clone, Default)]
pub struct TestPlan {
    pub tests: Vec<Arc<dyn DiagnosticTest>>,
    pub excluded: Vec<(String, String)>,
}

/// Build a plan for a mode and platform. Excluded entries carry a reason so
/// the report can list them instead of silently dropping coverage.
#[must_use]
pub fn plan(
    tests: &[Arc<dyn DiagnosticTest>],
    mode: InspectionMode,
    platform: Platform,
) -> TestPlan {
    let mut plan = TestPlan::default();
    for test in tests {
        let def = test.definition();
        if def.min_mode > mode {
            plan.excluded.push((
                def.id.to_owned(),
                format!("requires {} mode", def.min_mode.as_str()),
            ));
            continue;
        }
        if !def.supports(platform) {
            plan.excluded.push((
                def.id.to_owned(),
                format!("not supported on {}", platform.as_str()),
            ));
            continue;
        }
        plan.tests.push(Arc::clone(test));
    }
    plan
}

/// Sum of the estimated durations of the tests a mode would actually run.
#[must_use]
pub fn estimated_duration_ms(
    tests: &[Arc<dyn DiagnosticTest>],
    mode: InspectionMode,
    platform: Platform,
) -> u64 {
    tests
        .iter()
        .filter(|test| {
            let def = test.definition();
            def.min_mode <= mode && def.supports(platform)
        })
        .map(|test| test.definition().estimated_ms)
        .sum()
}

/// Helper for tests: serialise a value as inline JSON evidence.
#[must_use]
pub fn json_evidence(
    description: impl Into<String>,
    value: &impl serde::Serialize,
) -> devicelab_common::Evidence {
    let payload = serde_json::to_string(value)
        .unwrap_or_else(|err| format!("{{\"serialization_error\":\"{err}\"}}"));
    devicelab_common::evidence_from(
        devicelab_common::EvidenceKind::RawValue,
        description,
        &payload,
    )
}

/// Helper for tests: a completed outcome carrying a log note.
#[must_use]
pub fn not_available(
    test_id: &str,
    message: impl Into<String>,
    started_at: chrono::DateTime<chrono::Utc>,
) -> TestOutcome {
    let mut outcome = TestOutcome::completed(test_id, TestStatus::NotAvailable, 1.0, started_at);
    outcome.notes.push(message.into());
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_unique_and_complete() {
        let mut ids = std::collections::BTreeSet::new();
        for def in definitions() {
            assert!(ids.insert(def.id), "duplicate test id {}", def.id);
            assert!(!def.name_en.is_empty());
            assert!(!def.name_ar.is_empty());
            assert!(def.timeout_ms >= def.estimated_ms);
            assert!(!def.id.is_empty());
        }
    }

    #[test]
    fn plan_respects_mode_and_platform() {
        let tests = builtin_tests();
        let quick = plan(&tests, InspectionMode::Quick, Platform::Linux);
        let extended = plan(&tests, InspectionMode::Extended, Platform::Linux);
        assert!(quick.tests.len() < extended.tests.len());
        assert!(
            quick
                .excluded
                .iter()
                .any(|(id, _)| id == "thermal.baseline")
        );
    }

    #[test]
    fn estimates_are_monotonic() {
        let tests = builtin_tests();
        let quick = estimated_duration_ms(&tests, InspectionMode::Quick, Platform::Linux);
        let standard = estimated_duration_ms(&tests, InspectionMode::Standard, Platform::Linux);
        assert!(quick > 0);
        assert!(standard >= quick);
    }
}
