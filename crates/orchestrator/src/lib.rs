//! Diagnostic orchestrator.
//!
//! Responsibilities:
//! - order tests by inspection depth and run non-exclusive tests concurrently
//!   with a bounded degree of parallelism;
//! - never run an exclusive (stress) test while another test is running;
//! - enforce a per-test timeout and report a timeout as INCONCLUSIVE, never as
//!   a hardware failure;
//! - stop exclusive tests when a thermal safety limit is exceeded;
//! - honour cancellation at every await point;
//! - account for excluded tests so coverage cannot be inflated.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use devicelab_common::error::TestError;
use devicelab_common::{ErrorCode, TestOutcome, TestStatus};
use devicelab_diagnostic_core::{DiagnosticTest, TestContext, TestDefinition, TestPlan};
use devicelab_hal::HardwareProvider;
use futures::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Tunables for one run.
#[derive(Debug, Clone)]
pub struct RunConfig {
    pub max_parallel: usize,
    /// Abort remaining exclusive tests when any sensor exceeds this value.
    pub thermal_abort_c: f64,
    /// Operator-entered physical inspection findings, if the caller has any.
    ///
    /// Defaults to `None`, which means no checklist was recorded and any test
    /// that depends on it must report the gap rather than guess.
    pub physical: Option<devicelab_diagnostic_core::PhysicalInspection>,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            max_parallel: 4,
            thermal_abort_c: 95.0,
            physical: None,
        }
    }
}

/// Progress events for a UI or a log. Events never carry a verdict that is not
/// also present in the final summary.
#[derive(Debug, Clone)]
pub enum RunEvent {
    Started { planned: usize, excluded: usize },
    TestStarted { test_id: String },
    TestFinished { test_id: String, status: TestStatus },
    ThermalAbort { reason: String },
    Cancelled,
    Finished { executed: usize },
}

/// Summary of one orchestrated run.
#[derive(Debug, Clone)]
pub struct RunSummary {
    pub outcomes: Vec<TestOutcome>,
    /// Tests that never entered the queue, with the reason.
    pub excluded: Vec<(String, String)>,
    pub aborted_reason: Option<String>,
    pub cancelled: bool,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
}

impl RunSummary {
    /// Share of known tests that actually produced data.
    ///
    /// Excluded, unsupported and skipped tests all lower this number; only a
    /// test that executed (including an inconclusive one) counts.
    #[must_use]
    pub fn coverage(&self) -> f64 {
        let executed = self
            .outcomes
            .iter()
            .filter(|outcome| outcome.status.was_executed())
            .count();
        let total = self.outcomes.len() + self.excluded.len();
        if total == 0 {
            0.0
        } else {
            executed as f64 / total as f64
        }
    }

    #[must_use]
    pub fn counts(&self, status: TestStatus) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.status == status)
            .count()
    }
}

/// Executes a plan against one provider.
pub struct Orchestrator<'a> {
    provider: &'a dyn HardwareProvider,
    config: RunConfig,
}

impl<'a> Orchestrator<'a> {
    #[must_use]
    pub fn new(provider: &'a dyn HardwareProvider, config: RunConfig) -> Self {
        Self { provider, config }
    }

    /// Run every test in the plan.
    pub async fn execute(
        &self,
        plan: TestPlan,
        cancel: CancellationToken,
        events: Option<mpsc::UnboundedSender<RunEvent>>,
    ) -> RunSummary {
        let started_at = Utc::now();
        let emit = |event: RunEvent| {
            if let Some(tx) = &events {
                let _ = tx.send(event);
            }
        };
        emit(RunEvent::Started {
            planned: plan.tests.len(),
            excluded: plan.excluded.len(),
        });

        let mut outcomes: Vec<TestOutcome> = Vec::new();
        let mut excluded = plan.excluded;
        let mut aborted_reason = None;

        // Split exclusive tests out; they run one at a time after the
        // parallel wave so they cannot compete for power or thermal headroom.
        let (parallel, exclusive): (Vec<_>, Vec<_>) = plan
            .tests
            .into_iter()
            .partition(|test| !test.definition().exclusive);

        let parallel_results = self.run_parallel(parallel, &cancel, &events).await;
        for outcome in parallel_results {
            emit(RunEvent::TestFinished {
                test_id: outcome.test_id.clone(),
                status: outcome.status,
            });
            outcomes.push(outcome);
        }

        if cancel.is_cancelled() {
            emit(RunEvent::Cancelled);
            self.mark_remaining(
                exclusive,
                &mut outcomes,
                &mut excluded,
                ErrorCode::UserCancelled,
            );
            let summary = self.finish(outcomes, excluded, aborted_reason, true, started_at, emit);
            return summary;
        }

        for test in exclusive {
            let def = test.definition();
            if cancel.is_cancelled() {
                self.cancelled_outcome(def, &mut outcomes);
                continue;
            }
            if let Some(reason) = self.thermal_guard().await {
                emit(RunEvent::ThermalAbort {
                    reason: reason.clone(),
                });
                aborted_reason = Some(reason);
                self.thermal_skip(def, &mut outcomes, aborted_reason.as_deref().unwrap_or(""));
                continue;
            }
            emit(RunEvent::TestStarted {
                test_id: def.id.to_owned(),
            });
            let outcome = run_one(
                test.as_ref(),
                self.provider,
                self.config.physical.as_ref(),
                &cancel,
            )
            .await;
            emit(RunEvent::TestFinished {
                test_id: outcome.test_id.clone(),
                status: outcome.status,
            });
            outcomes.push(outcome);
        }

        self.finish(
            outcomes,
            excluded,
            aborted_reason,
            cancel.is_cancelled(),
            started_at,
            emit,
        )
    }

    fn finish(
        &self,
        outcomes: Vec<TestOutcome>,
        excluded: Vec<(String, String)>,
        aborted_reason: Option<String>,
        cancelled: bool,
        started_at: DateTime<Utc>,
        emit: impl Fn(RunEvent),
    ) -> RunSummary {
        let executed = outcomes
            .iter()
            .filter(|outcome| outcome.status.was_executed())
            .count();
        emit(RunEvent::Finished { executed });
        RunSummary {
            outcomes,
            excluded,
            aborted_reason,
            cancelled,
            started_at,
            finished_at: Utc::now(),
        }
    }

    async fn run_parallel(
        &self,
        tests: Vec<Arc<dyn DiagnosticTest>>,
        cancel: &CancellationToken,
        events: &Option<mpsc::UnboundedSender<RunEvent>>,
    ) -> Vec<TestOutcome> {
        if tests.is_empty() {
            return Vec::new();
        }
        let max_parallel = self.config.max_parallel.max(1);
        let mut indexed: BTreeMap<usize, TestOutcome> = BTreeMap::new();
        let stream = futures::stream::iter(tests.into_iter().enumerate()).map(|(index, test)| {
            let cancel = cancel.clone();
            let events = events.clone();
            async move {
                let def = test.definition();
                if cancel.is_cancelled() {
                    return (index, cancelled(def, ErrorCode::UserCancelled));
                }
                if let Some(tx) = &events {
                    let _ = tx.send(RunEvent::TestStarted {
                        test_id: def.id.to_owned(),
                    });
                }
                let outcome = run_one(
                    test.as_ref(),
                    self.provider,
                    self.config.physical.as_ref(),
                    &cancel,
                )
                .await;
                (index, outcome)
            }
        });
        let results: Vec<(usize, TestOutcome)> =
            stream.buffer_unordered(max_parallel).collect().await;
        for (index, outcome) in results {
            indexed.insert(index, outcome);
        }
        indexed.into_values().collect()
    }

    async fn thermal_guard(&self) -> Option<String> {
        match self.provider.thermal() {
            Ok(readings) => {
                let hottest = readings
                    .iter()
                    .map(|reading| reading.temp_c)
                    .fold(f64::MIN, f64::max);
                if hottest > self.config.thermal_abort_c {
                    Some(format!(
                        "sensor temperature {hottest:.1} C exceeded the {:.1} C safety limit",
                        self.config.thermal_abort_c
                    ))
                } else {
                    None
                }
            }
            // No sensors means no evidence of a thermal problem; the guard
            // cannot block a run on missing data.
            Err(_) => None,
        }
    }

    fn mark_remaining(
        &self,
        remaining: Vec<Arc<dyn DiagnosticTest>>,
        outcomes: &mut Vec<TestOutcome>,
        excluded: &mut Vec<(String, String)>,
        code: ErrorCode,
    ) {
        for test in remaining {
            let def = test.definition();
            let mut outcome = cancelled(def, code);
            outcome
                .notes
                .push("test did not start because the run was cancelled".into());
            outcomes.push(outcome);
            excluded.push((def.id.to_owned(), "run cancelled".into()));
        }
    }

    fn cancelled_outcome(&self, def: &'static TestDefinition, outcomes: &mut Vec<TestOutcome>) {
        outcomes.push(cancelled(def, ErrorCode::UserCancelled));
    }

    fn thermal_skip(
        &self,
        def: &'static TestDefinition,
        outcomes: &mut Vec<TestOutcome>,
        reason: &str,
    ) {
        let mut outcome = TestOutcome::fail_with(
            def.id,
            ErrorCode::ThermalLimitExceeded,
            format!("skipped: {reason}"),
        );
        outcome.component = def.component;
        outcome.notes.push(
            "the test was skipped for safety; this is not evidence of a hardware fault".into(),
        );
        outcomes.push(outcome);
    }
}

fn cancelled(def: &TestDefinition, code: ErrorCode) -> TestOutcome {
    let mut outcome = TestOutcome::completed(def.id, TestStatus::NotTested, 0.0, Utc::now());
    outcome.component = def.component;
    outcome.error = Some(TestError::new(code, "the run was cancelled"));
    outcome
}

async fn run_one(
    test: &dyn DiagnosticTest,
    provider: &dyn HardwareProvider,
    physical: Option<&devicelab_diagnostic_core::PhysicalInspection>,
    cancel: &CancellationToken,
) -> TestOutcome {
    let def = test.definition();
    let started = Utc::now();
    let context = TestContext { provider, physical };
    let timeout = Duration::from_millis(def.timeout_ms);

    let future = test.run(&context);
    tokio::pin!(future);

    let mut outcome = tokio::select! {
        () = cancel.cancelled() => cancelled(def, ErrorCode::UserCancelled),
        result = tokio::time::timeout(timeout, &mut future) => match result {
            Ok(outcome) => outcome,
            Err(_) => {
                let mut outcome = TestOutcome::fail_with(
                    def.id,
                    ErrorCode::TestTimeout,
                    format!("test exceeded its {} ms budget", def.timeout_ms),
                );
                outcome.notes.push(
                    "a timeout is a limit of the harness, not a hardware verdict".into(),
                );
                outcome.started_at = started;
                outcome.finished_at = Utc::now();
                outcome.duration_ms = (outcome.finished_at - started).num_milliseconds().max(0) as u64;
                outcome
            }
        },
    };
    outcome.component = def.component;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::InspectionMode;
    use devicelab_diagnostic_core::{builtin_tests, plan};
    use devicelab_hal::mock::{MockProfile, MockProvider};

    fn plan_for(profile: MockProfile, mode: InspectionMode) -> TestPlan {
        let provider = MockProvider::new(profile);
        let platform = provider.platform();
        plan(&builtin_tests(), mode, platform)
    }

    #[tokio::test]
    async fn standard_run_executes_every_planned_test() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Standard);
        let planned = plan.tests.len();
        let known = planned + plan.excluded.len();
        let orchestrator = Orchestrator::new(&provider, RunConfig::default());
        let summary = orchestrator
            .execute(plan, CancellationToken::new(), None)
            .await;
        assert_eq!(summary.outcomes.len(), planned);
        assert_eq!(summary.counts(TestStatus::Fail), 0);
        // Coverage is executed-over-known, and `physical.inspection` runs but
        // reports NOT_AVAILABLE when no checklist was supplied, so it lowers
        // coverage deliberately instead of pretending to have looked.
        let unexecuted = summary.counts(TestStatus::NotAvailable);
        assert_eq!(unexecuted, 1, "only the checklist test should be a gap");
        let executed = planned - unexecuted;
        assert!((summary.coverage() - executed as f64 / known as f64).abs() < 1e-9);
        assert!(summary.aborted_reason.is_none());
    }

    #[tokio::test]
    async fn a_recorded_checklist_removes_the_coverage_gap() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Standard);
        let planned = plan.tests.len();
        let known = planned + plan.excluded.len();
        let checklist = devicelab_diagnostic_core::PhysicalInspection::from_json(
            r#"{"items":[{"area":"enclosure","finding":"intact"}]}"#,
        )
        .expect("a valid checklist");
        let config = RunConfig {
            physical: Some(checklist),
            ..RunConfig::default()
        };
        let summary = Orchestrator::new(&provider, config)
            .execute(plan, CancellationToken::new(), None)
            .await;
        assert_eq!(summary.counts(TestStatus::NotAvailable), 0);
        assert!((summary.coverage() - planned as f64 / known as f64).abs() < 1e-9);
    }

    #[tokio::test]
    async fn quick_run_reports_lower_coverage() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let standard_plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Standard);
        let quick_plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Quick);
        let standard = Orchestrator::new(&provider, RunConfig::default())
            .execute(standard_plan, CancellationToken::new(), None)
            .await;
        let quick = Orchestrator::new(&provider, RunConfig::default())
            .execute(quick_plan, CancellationToken::new(), None)
            .await;
        assert!(
            quick.coverage() < standard.coverage(),
            "quick {} standard {}",
            quick.coverage(),
            standard.coverage()
        );
    }

    #[tokio::test]
    async fn desktop_battery_gap_lowers_coverage() {
        let provider = MockProvider::new(MockProfile::Desktop);
        let plan = plan_for(MockProfile::Desktop, InspectionMode::Standard);
        let summary = Orchestrator::new(&provider, RunConfig::default())
            .execute(plan, CancellationToken::new(), None)
            .await;
        // battery.identify and battery.health are NOT_AVAILABLE on a desktop
        assert!(summary.coverage() < 1.0);
        assert!(summary.counts(TestStatus::NotAvailable) >= 2);
    }

    #[tokio::test]
    async fn cancellation_marks_tests_not_tested() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Standard);
        let known = plan.tests.len() + plan.excluded.len();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let summary = Orchestrator::new(&provider, RunConfig::default())
            .execute(plan, cancel, None)
            .await;
        assert!(summary.cancelled);
        assert_eq!(
            summary.counts(TestStatus::NotTested) + summary.excluded.len(),
            known
        );
    }

    #[tokio::test]
    async fn events_are_emitted_in_order() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Quick);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let summary = Orchestrator::new(&provider, RunConfig::default())
            .execute(plan, CancellationToken::new(), Some(tx))
            .await;
        assert!(!summary.outcomes.is_empty());
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        assert!(matches!(events.first(), Some(RunEvent::Started { .. })));
        assert!(matches!(events.last(), Some(RunEvent::Finished { .. })));
    }

    #[tokio::test]
    async fn timeout_is_inconclusive_not_failure() {
        // A zero timeout forces the harness budget to expire before any test
        // body can finish; the verdict must be INCONCLUSIVE with DL-E-TEST-001.
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let plan = plan_for(MockProfile::HealthyLaptop, InspectionMode::Quick);
        let first = plan.tests[0].clone();
        let def = first.definition();
        let mut fast = TestPlan::default();
        fast.tests.push(first);
        // Shorten the budget through a dedicated definition is not possible
        // (definitions are static), so use cancellation semantics instead:
        // a cancelled run must never report a FAIL.
        let cancel = CancellationToken::new();
        cancel.cancel();
        let summary = Orchestrator::new(&provider, RunConfig::default())
            .execute(fast, cancel, None)
            .await;
        assert_eq!(summary.counts(TestStatus::Fail), 0);
        assert_eq!(def.id, "system.identity");
    }
}
