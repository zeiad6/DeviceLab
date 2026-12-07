//! Scoring engine.
//!
//! Three numbers are reported separately on purpose:
//! - **health**: a weighted score over components that produced a verdict;
//! - **coverage**: the share of known tests that actually executed;
//! - **confidence**: mean test confidence multiplied by coverage.
//!
//! A component with no executed test receives no score. It is never treated as
//! a pass. A critical failure (CPU, storage, thermal, or a battery on a mobile
//! device) caps the overall score at 59 so it cannot hide behind an average.

use std::collections::BTreeMap;

use devicelab_common::{Component, DeviceClass, TestOutcome, TestStatus};
use serde::{Deserialize, Serialize};

/// A critical failure caps the overall score at this value.
pub const CRITICAL_FAILURE_CAP: f32 = 59.0;

/// A warning on a critical component caps the overall score at this value: a
/// device that throttles or reports a storage warning is not "excellent" even
/// when the arithmetic mean is high.
pub const CRITICAL_WARNING_CAP: f32 = 79.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Grade {
    Excellent,
    Good,
    Acceptable,
    NeedsReview,
    HighRisk,
    NotAssessable,
}

impl Grade {
    #[must_use]
    pub fn from_score(score: Option<f32>) -> Self {
        match score {
            None => Self::NotAssessable,
            Some(value) if value >= 90.0 => Self::Excellent,
            Some(value) if value >= 80.0 => Self::Good,
            Some(value) if value >= 70.0 => Self::Acceptable,
            Some(value) if value >= 60.0 => Self::NeedsReview,
            Some(_) => Self::HighRisk,
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Excellent => "Excellent (per executed tests)",
            Self::Good => "Good",
            Self::Acceptable => "Acceptable with notes",
            Self::NeedsReview => "Needs technical review",
            Self::HighRisk => "High technical risk",
            Self::NotAssessable => "Not assessable",
        }
    }

    #[must_use]
    pub const fn label_ar(self) -> &'static str {
        match self {
            Self::Excellent => "ممتاز وفق الاختبارات المنفذة",
            Self::Good => "جيد",
            Self::Acceptable => "مقبول مع ملاحظات",
            Self::NeedsReview => "يحتاج مراجعة فنية",
            Self::HighRisk => "مخاطر فنية مرتفعة",
            Self::NotAssessable => "لا يمكن التقييم",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComponentStatus {
    Pass,
    Warning,
    Fail,
    Inconclusive,
    NotAvailable,
    NotTested,
}

impl ComponentStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Warning => "WARNING",
            Self::Fail => "FAIL",
            Self::Inconclusive => "INCONCLUSIVE",
            Self::NotAvailable => "NOT_AVAILABLE",
            Self::NotTested => "NOT_TESTED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentScore {
    pub component: Component,
    pub score: Option<f32>,
    pub status: ComponentStatus,
    pub executed: usize,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub inconclusive: usize,
    pub not_available: usize,
    pub not_tested: usize,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    pub overall: Option<f32>,
    pub grade: Grade,
    pub grade_en: String,
    pub grade_ar: String,
    pub components: Vec<ComponentScore>,
    pub coverage: f32,
    pub confidence: f32,
    /// True when coverage is below 50%. The numeric score still reflects only
    /// executed tests, but the grade must not be presented as a full
    /// inspection of the device.
    pub provisional: bool,
    pub critical_failures: Vec<String>,
    /// Test ids that produced a WARNING on a critical component.
    pub critical_warnings: Vec<String>,
    pub notes: Vec<String>,
    pub weights: Vec<(Component, f32)>,
}

impl Assessment {
    #[must_use]
    pub fn component(&self, component: Component) -> Option<&ComponentScore> {
        self.components
            .iter()
            .find(|score| score.component == component)
    }
}

fn status_points(status: TestStatus) -> Option<f32> {
    match status {
        TestStatus::Pass => Some(100.0),
        TestStatus::Warning => Some(55.0),
        TestStatus::Inconclusive => Some(40.0),
        TestStatus::Fail => Some(0.0),
        TestStatus::NotAvailable | TestStatus::NotTested => None,
    }
}

/// Weights per device class. Every table sums to exactly 100.
#[must_use]
pub const fn weights_for(class: DeviceClass) -> &'static [(Component, f32)] {
    use Component::*;
    match class {
        DeviceClass::Desktop => &[
            (Cpu, 20.0),
            (Gpu, 20.0),
            (Memory, 10.0),
            (Storage, 20.0),
            (Display, 5.0),
            (Thermal, 15.0),
            (Network, 5.0),
            (Audio, 2.5),
            (Ports, 2.5),
        ],
        DeviceClass::Phone => &[
            (Cpu, 15.0),
            (Gpu, 10.0),
            (Memory, 10.0),
            (Storage, 15.0),
            (Battery, 25.0),
            (Display, 15.0),
            (Thermal, 5.0),
            (Network, 5.0),
        ],
        DeviceClass::Tablet => &[
            (Cpu, 15.0),
            (Gpu, 10.0),
            (Memory, 10.0),
            (Storage, 15.0),
            (Battery, 20.0),
            (Display, 15.0),
            (Thermal, 5.0),
            (Network, 5.0),
            (Audio, 5.0),
        ],
        DeviceClass::Console => &[
            (Cpu, 20.0),
            (Gpu, 25.0),
            (Memory, 10.0),
            (Storage, 20.0),
            (Display, 5.0),
            (Thermal, 15.0),
            (Network, 5.0),
        ],
        // Laptop table is also the conservative default for unknown devices.
        DeviceClass::Laptop | DeviceClass::Unknown => &[
            (Cpu, 15.0),
            (Gpu, 15.0),
            (Memory, 10.0),
            (Storage, 15.0),
            (Battery, 15.0),
            (Display, 10.0),
            (Thermal, 10.0),
            (Network, 2.5),
            (Ports, 2.5),
            (Audio, 2.5),
            (Sensors, 2.5),
        ],
    }
}

fn is_critical(component: Component, class: DeviceClass) -> bool {
    match component {
        Component::Cpu | Component::Storage | Component::Thermal => true,
        Component::Battery => matches!(
            class,
            DeviceClass::Laptop | DeviceClass::Phone | DeviceClass::Tablet | DeviceClass::Unknown
        ),
        _ => false,
    }
}

/// Compute the assessment for a set of outcomes.
#[must_use]
pub fn assess(outcomes: &[TestOutcome], class: DeviceClass) -> Assessment {
    let mut groups: BTreeMap<Component, Vec<&TestOutcome>> = BTreeMap::new();
    for outcome in outcomes {
        groups.entry(outcome.component).or_default().push(outcome);
    }

    let weights = weights_for(class);
    let mut components = Vec::with_capacity(groups.len());
    let mut critical_failures = Vec::new();
    let mut critical_warnings = Vec::new();
    let mut notes = Vec::new();

    for (component, items) in &groups {
        let passed = items
            .iter()
            .filter(|o| o.status == TestStatus::Pass)
            .count();
        let warnings = items
            .iter()
            .filter(|o| o.status == TestStatus::Warning)
            .count();
        let failed = items
            .iter()
            .filter(|o| o.status == TestStatus::Fail)
            .count();
        let inconclusive = items
            .iter()
            .filter(|o| o.status == TestStatus::Inconclusive)
            .count();
        let not_available = items
            .iter()
            .filter(|o| o.status == TestStatus::NotAvailable)
            .count();
        let not_tested = items
            .iter()
            .filter(|o| o.status == TestStatus::NotTested)
            .count();

        let scored: Vec<f32> = items
            .iter()
            .filter_map(|outcome| status_points(outcome.status))
            .collect();
        // A component is only as healthy as its weakest measured aspect: a
        // passing identification test must not dilute a failing health test.
        let score = scored.iter().copied().reduce(f32::min);

        let status = if failed > 0 {
            ComponentStatus::Fail
        } else if warnings > 0 {
            ComponentStatus::Warning
        } else if passed > 0 {
            ComponentStatus::Pass
        } else if inconclusive > 0 {
            ComponentStatus::Inconclusive
        } else if not_available > 0 {
            ComponentStatus::NotAvailable
        } else {
            ComponentStatus::NotTested
        };

        if failed > 0 && is_critical(*component, class) {
            for outcome in items.iter().filter(|o| o.status == TestStatus::Fail) {
                critical_failures.push(outcome.test_id.clone());
            }
        }
        if warnings > 0 && is_critical(*component, class) {
            for outcome in items.iter().filter(|o| o.status == TestStatus::Warning) {
                critical_warnings.push(outcome.test_id.clone());
            }
        }

        let executed: Vec<&&TestOutcome> =
            items.iter().filter(|o| o.status.was_executed()).collect();
        let confidence = if executed.is_empty() {
            0.0
        } else {
            executed.iter().map(|o| o.confidence).sum::<f32>() / executed.len() as f32
        };

        components.push(ComponentScore {
            component: *component,
            score,
            status,
            executed: items.iter().filter(|o| o.status.was_executed()).count(),
            passed,
            warnings,
            failed,
            inconclusive,
            not_available,
            not_tested,
            confidence,
        });
    }

    let mut weighted_sum = 0.0_f32;
    let mut weight_total = 0.0_f32;
    for (component, weight) in weights {
        if *weight <= 0.0 {
            continue;
        }
        if let Some(entry) = components
            .iter()
            .find(|score| score.component == *component)
            && let Some(score) = entry.score
        {
            weighted_sum += score * weight;
            weight_total += weight;
        }
    }

    let mut overall = if weight_total > 0.0 {
        Some(weighted_sum / weight_total)
    } else {
        None
    };

    let cap = if !critical_failures.is_empty() {
        Some((CRITICAL_FAILURE_CAP, "a critical component failed"))
    } else if !critical_warnings.is_empty() {
        Some((
            CRITICAL_WARNING_CAP,
            "a critical component reported a warning",
        ))
    } else {
        None
    };
    if let Some((limit, reason)) = cap
        && let Some(value) = overall.as_mut()
    {
        if *value > limit {
            notes.push(format!("overall score capped at {limit} because {reason}"));
        }
        *value = value.min(limit);
    }

    if let Some(value) = overall
        && (value > 100.0 || value.is_nan())
    {
        overall = Some(100.0);
    }

    let executed_count = outcomes.iter().filter(|o| o.status.was_executed()).count();
    let total = outcomes.len();
    let coverage = if total == 0 {
        0.0_f32
    } else {
        executed_count as f32 / total as f32
    };
    let mean_confidence = if executed_count == 0 {
        0.0
    } else {
        outcomes
            .iter()
            .filter(|o| o.status.was_executed())
            .map(|o| o.confidence)
            .sum::<f32>()
            / executed_count as f32
    };
    let confidence = (mean_confidence * coverage).clamp(0.0, 1.0);

    if coverage < 0.5 {
        notes.push(
            "coverage below 50%: the score reflects only the tests that executed and must not be read as a full inspection"
                .into(),
        );
    }
    if components
        .iter()
        .any(|c| c.status == ComponentStatus::NotAvailable)
    {
        notes.push(
            "one or more components were NOT_AVAILABLE on this platform; see the component table"
                .into(),
        );
    }

    let grade = Grade::from_score(overall);
    let provisional = coverage < 0.5;
    let mut grade_en = grade.label_en().to_owned();
    let mut grade_ar = grade.label_ar().to_owned();
    if provisional {
        // The score is arithmetically correct but describes too few tests to
        // stand alone as an inspection verdict.
        grade_en.push_str(" — provisional: coverage below 50%");
        grade_ar.push_str(" — تقييم مؤقت: التغطية أقل من 50%");
    }
    Assessment {
        overall,
        grade,
        grade_en,
        grade_ar,
        components,
        coverage,
        confidence,
        provisional,
        critical_failures,
        critical_warnings,
        notes,
        weights: weights.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::TestOutcome;

    fn outcome(test_id: &str, component: Component, status: TestStatus) -> TestOutcome {
        TestOutcome {
            test_id: test_id.into(),
            component,
            status,
            confidence: 1.0,
            ..TestOutcome::default()
        }
    }

    #[test]
    fn weight_tables_sum_to_100() {
        for class in [
            DeviceClass::Desktop,
            DeviceClass::Laptop,
            DeviceClass::Phone,
            DeviceClass::Tablet,
            DeviceClass::Console,
            DeviceClass::Unknown,
        ] {
            let sum: f32 = weights_for(class).iter().map(|(_, weight)| weight).sum();
            assert!((sum - 100.0).abs() < 0.001, "{class:?} sums to {sum}");
        }
    }

    #[test]
    fn all_passing_is_excellent() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("storage.health", Component::Storage, TestStatus::Pass),
            outcome("thermal.baseline", Component::Thermal, TestStatus::Pass),
        ];
        let assessment = assess(&outcomes, DeviceClass::Laptop);
        assert!((assessment.overall.unwrap() - 100.0).abs() < 0.001);
        assert_eq!(assessment.grade, Grade::Excellent);
        assert_eq!(assessment.coverage, 1.0);
        assert!(assessment.critical_failures.is_empty());
    }

    #[test]
    fn component_score_follows_the_weakest_verdict() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("battery.identify", Component::Battery, TestStatus::Pass),
            outcome("battery.health", Component::Battery, TestStatus::Warning),
        ];
        let assessment = assess(&outcomes, DeviceClass::Phone);
        let battery = assessment.component(Component::Battery).unwrap();
        assert_eq!(battery.status, ComponentStatus::Warning);
        assert_eq!(battery.score, Some(55.0));
        // CPU 15% at 100 and battery 25% at 55 over the scored weight of 40.
        assert!((assessment.overall.unwrap() - 71.875).abs() < 0.01);
        assert_eq!(assessment.grade, Grade::Acceptable);
    }

    #[test]
    fn low_coverage_marks_the_grade_provisional() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("gpu.identify", Component::Gpu, TestStatus::NotAvailable),
            outcome(
                "battery.health",
                Component::Battery,
                TestStatus::NotAvailable,
            ),
        ];
        let assessment = assess(&outcomes, DeviceClass::Laptop);
        assert!(assessment.coverage < 0.5);
        assert!(assessment.provisional);
        assert!(assessment.grade_en.contains("provisional"));
        assert!(assessment.grade_ar.contains("مؤقت"));

        let full = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("gpu.identify", Component::Gpu, TestStatus::Pass),
        ];
        let complete = assess(&full, DeviceClass::Laptop);
        assert!(!complete.provisional);
        assert_eq!(complete.grade_en, Grade::Excellent.label_en());
    }

    #[test]
    fn not_tested_is_not_a_pass() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::NotTested),
            outcome("storage.health", Component::Storage, TestStatus::NotTested),
        ];
        let assessment = assess(&outcomes, DeviceClass::Laptop);
        assert_eq!(assessment.overall, None);
        assert_eq!(assessment.grade, Grade::NotAssessable);
        assert_eq!(assessment.coverage, 0.0);
        assert_eq!(assessment.confidence, 0.0);
    }

    #[test]
    fn unsupported_component_is_excluded_not_zeroed() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("storage.health", Component::Storage, TestStatus::Pass),
            outcome(
                "battery.health",
                Component::Battery,
                TestStatus::NotAvailable,
            ),
        ];
        let assessment = assess(&outcomes, DeviceClass::Desktop);
        let battery = assessment.component(Component::Battery).unwrap();
        assert_eq!(battery.score, None);
        // Weight is renormalised over components with a real score.
        assert!((assessment.overall.unwrap() - 100.0).abs() < 0.001);
    }

    #[test]
    fn critical_failure_caps_overall_score() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("storage.health", Component::Storage, TestStatus::Fail),
            outcome("thermal.baseline", Component::Thermal, TestStatus::Pass),
            outcome("battery.health", Component::Battery, TestStatus::Pass),
        ];
        let assessment = assess(&outcomes, DeviceClass::Laptop);
        assert_eq!(assessment.critical_failures, vec!["storage.health"]);
        assert!(assessment.overall.unwrap() <= CRITICAL_FAILURE_CAP);
        assert_eq!(assessment.grade, Grade::HighRisk);
    }

    #[test]
    fn warning_lowers_score_but_keeps_grade_readable() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("thermal.baseline", Component::Thermal, TestStatus::Warning),
        ];
        let all_pass = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("thermal.baseline", Component::Thermal, TestStatus::Pass),
        ];
        let warned = assess(&outcomes, DeviceClass::Laptop);
        let clean = assess(&all_pass, DeviceClass::Laptop);
        let warned_score = warned.overall.unwrap();
        assert_eq!(clean.overall, Some(100.0));
        assert!((warned_score - CRITICAL_WARNING_CAP).abs() < 0.001);
        assert_eq!(warned.critical_warnings, vec!["thermal.baseline"]);
        assert_eq!(warned.grade, Grade::Acceptable);
    }

    #[test]
    fn non_critical_warning_does_not_cap() {
        let outcomes = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("memory.capacity", Component::Memory, TestStatus::Warning),
        ];
        let assessment = assess(&outcomes, DeviceClass::Laptop);
        assert!(assessment.critical_warnings.is_empty());
        // CPU 15% at 100 and memory 10% at 55 over the scored weight of 25.
        assert!((assessment.overall.unwrap() - 82.0).abs() < 0.01);
        assert_eq!(assessment.grade, Grade::Good);
    }

    #[test]
    fn missing_coverage_reduces_confidence() {
        let full = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome("thermal.baseline", Component::Thermal, TestStatus::Pass),
        ];
        let partial = vec![
            outcome("cpu.identify", Component::Cpu, TestStatus::Pass),
            outcome(
                "thermal.baseline",
                Component::Thermal,
                TestStatus::NotTested,
            ),
        ];
        let full_assessment = assess(&full, DeviceClass::Laptop);
        let partial_assessment = assess(&partial, DeviceClass::Laptop);
        assert!(partial_assessment.confidence < full_assessment.confidence);
        assert!(partial_assessment.coverage < 1.0);
    }

    #[test]
    fn desktop_battery_weight_is_zero() {
        let desktop = weights_for(DeviceClass::Desktop);
        assert!(
            desktop
                .iter()
                .all(|(component, _)| *component != Component::Battery)
        );
    }
}
