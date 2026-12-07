//! Deterministic diagnostic intelligence.
//!
//! The first version is deliberately rule-based: every finding names the rule
//! that produced it, the test outcomes and evidence it rests on, and a
//! confidence value. No language model participates in the verdict, and a
//! finding never claims a specific defective part when the evidence only
//! supports a hypothesis.

use std::collections::BTreeSet;

use devicelab_common::{Component, DeviceClass, RiskLevel, TestOutcome, TestStatus, confidence};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One explained observation produced from the raw outcomes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub id: Uuid,
    /// Stable identifier of the rule, part of the public contract.
    pub rule_id: String,
    pub component: Component,
    pub severity: RiskLevel,
    /// 0.0..=1.0 confidence in the finding, propagated from the evidence.
    pub confidence: f32,
    pub title_en: String,
    pub title_ar: String,
    pub detail_en: String,
    pub detail_ar: String,
    pub test_ids: Vec<String>,
    pub evidence_ids: Vec<Uuid>,
    pub recommendations_en: Vec<String>,
    pub recommendations_ar: Vec<String>,
}

/// Result of analysing one run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub findings: Vec<Finding>,
    pub coverage: f32,
    pub highest_severity: Option<RiskLevel>,
    pub notes: Vec<String>,
}

impl Analysis {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            findings: Vec::new(),
            coverage: 0.0,
            highest_severity: None,
            notes: vec!["no outcomes were supplied; nothing can be concluded".into()],
        }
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

fn measurement(outcome: &TestOutcome, name: &str) -> Option<f64> {
    outcome
        .measurements
        .iter()
        .find(|item| item.name == name)
        .map(|item| item.value)
}

fn hottest_measurement(outcome: &TestOutcome) -> Option<f64> {
    outcome
        .measurements
        .iter()
        .filter(|item| item.name.starts_with("temp."))
        .map(|item| item.value)
        .fold(None, |acc: Option<f64>, value| {
            Some(acc.map_or(value, |current| current.max(value)))
        })
}

// A finding carries four bilingual strings by contract; grouping them into a
// struct would only move the argument count elsewhere.
#[allow(clippy::too_many_arguments)]
fn finding(
    rule_id: &'static str,
    component: Component,
    severity: RiskLevel,
    value: f32,
    title_en: impl Into<String>,
    title_ar: impl Into<String>,
    detail_en: impl Into<String>,
    detail_ar: impl Into<String>,
) -> Finding {
    Finding {
        id: Uuid::new_v4(),
        rule_id: rule_id.to_string(),
        component,
        severity,
        confidence: confidence(value),
        title_en: title_en.into(),
        title_ar: title_ar.into(),
        detail_en: detail_en.into(),
        detail_ar: detail_ar.into(),
        test_ids: Vec::new(),
        evidence_ids: Vec::new(),
        recommendations_en: Vec::new(),
        recommendations_ar: Vec::new(),
    }
}

fn attach_evidence(finding: &mut Finding, outcome: &TestOutcome) {
    finding.test_ids.push(outcome.test_id.clone());
    for evidence in &outcome.evidence {
        finding.evidence_ids.push(evidence.id);
    }
}

/// Analyse a set of outcomes for one device class.
#[must_use]
pub fn analyze(outcomes: &[TestOutcome], class: DeviceClass) -> Analysis {
    if outcomes.is_empty() {
        return Analysis::empty();
    }

    let mut findings = Vec::new();
    let mut handled: BTreeSet<String> = BTreeSet::new();

    // Specialised rules first. They carry more detail than the generic
    // pass/fail mapping and suppress it for the same test.

    for outcome in outcomes {
        if outcome.test_id == "battery.health"
            && let Some(ratio) = measurement(outcome, "health_ratio")
            && ratio < 0.80
        {
            let severity = if ratio < 0.60 {
                RiskLevel::High
            } else {
                RiskLevel::Medium
            };
            let percent = format!("{:.0}%", ratio * 100.0);
            let mut item = finding(
                "RULE-BATTERY-001",
                Component::Battery,
                severity,
                outcome.confidence,
                format!("Battery capacity is {percent} of its design capacity"),
                format!("سعة البطارية {percent} من السعة التصميمية"),
                "The full-charge capacity reported by the battery is below the 80% replacement guideline. This is an estimate from the reported counters, not a laboratory measurement.",
                "السعة الكاملة المشحونة المبلغ عنها أقل من حد 80% الموصى به للاستبدال. القيمة تقديرية من عدادات البطارية وليست قياساً مخبرياً.",
            );
            item.recommendations_en
                .push("Ask for the battery report and consider a replacement quotation".into());
            item.recommendations_ar
                .push("اطلب تقرير البطارية وخذ عرض سعر للاستبدال في الاعتبار".into());
            attach_evidence(&mut item, outcome);
            findings.push(item);
            handled.insert(outcome.test_id.clone());
        }

        if outcome.test_id == "storage.health" {
            if let Some(wear) = measurement(outcome, "wear_percent_used")
                && wear >= 80.0
            {
                let severity = if wear >= 90.0 {
                    RiskLevel::High
                } else {
                    RiskLevel::Medium
                };
                let mut item = finding(
                    "RULE-STORAGE-001",
                    Component::Storage,
                    severity,
                    outcome.confidence,
                    format!("Storage wear indicator at {wear:.0}% of rated endurance"),
                    format!("مؤشر استهلاك التخزين عند {wear:.0}% من عمر التحمل"),
                    "The drive reports that most of its rated write endurance has been consumed. Plan a replacement and keep a current backup.",
                    "القرص يبلغ عن استهلاك معظم عمر الكتابة المقدّر. خطط للاستبدال واحتفظ بنسخة احتياطية حديثة.",
                );
                item.recommendations_en
                    .push("Create a full backup now and replace the drive".into());
                item.recommendations_ar
                    .push("أنشئ نسخة احتياطية كاملة الآن واستبدل القرص".into());
                attach_evidence(&mut item, outcome);
                findings.push(item);
                handled.insert(outcome.test_id.clone());
            }
            if measurement(outcome, "media_errors").is_some_and(|value| value > 0.0) {
                let mut item = finding(
                    "RULE-STORAGE-002",
                    Component::Storage,
                    RiskLevel::High,
                    outcome.confidence,
                    "Storage reports media errors",
                    "التخزين يبلغ عن أخطاء على مستوى الوسيط",
                    "One or more media errors were reported by the drive. Media errors can precede data loss and deserve immediate backup and replacement.",
                    "أبلغ القرص عن خطأ أو أكثر على مستوى الوسيط. قد تسبق أخطاء الوسيط فقدان البيانات وتستوجب نسخاً احتياطياً واستبدالاً فوريين.",
                );
                attach_evidence(&mut item, outcome);
                findings.push(item);
                handled.insert(outcome.test_id.clone());
            }
        }

        if outcome.test_id == "thermal.baseline"
            && let Some(hottest) = hottest_measurement(outcome)
            && hottest > 85.0
        {
            let severity = if hottest > 95.0 {
                RiskLevel::High
            } else {
                RiskLevel::Medium
            };
            let mut item = finding(
                "RULE-THERMAL-001",
                Component::Thermal,
                severity,
                outcome.confidence,
                format!("Idle temperature of {hottest:.1} C is above the warning threshold"),
                format!("حرارة الخمول {hottest:.1} مئوية أعلى من حد التحذير"),
                "The reading was taken at idle. Sustained load may push the device into thermal throttling; a full load test is required before concluding that cooling is faulty.",
                "القراءة أُخذت في وضع الخمول. قد يدفع الحمل المستمر الجهاز إلى خفض الأداء حرارياً؛ يلزم اختبار حمل كامل قبل الجزم بعطل في التبريد.",
            );
            item.recommendations_en.push(
                "Run the extended thermal test and inspect vents, fan and thermal paste".into(),
            );
            item.recommendations_ar.push(
                "نفّذ اختبار الحرارة الممتد وافحص فتحات التهوية والمروحة والمعجون الحراري".into(),
            );
            attach_evidence(&mut item, outcome);
            findings.push(item);
            handled.insert(outcome.test_id.clone());
        }
    }

    // Generic mapping for everything not covered above.
    for outcome in outcomes {
        if handled.contains(&outcome.test_id) {
            continue;
        }
        match outcome.status {
            TestStatus::Fail => {
                let severity = if is_critical(outcome.component, class) {
                    RiskLevel::High
                } else {
                    RiskLevel::Medium
                };
                let mut item = finding(
                    "RULE-TEST-001",
                    outcome.component,
                    severity,
                    outcome.confidence,
                    format!("{} failed", outcome.test_id),
                    format!("فشل الاختبار {}", outcome.test_id),
                    format!(
                        "The test executed and reported FAIL. Raw notes: {}",
                        if outcome.notes.is_empty() {
                            "none".to_owned()
                        } else {
                            outcome.notes.join("; ")
                        }
                    ),
                    format!(
                        "الاختبار نُفذ وأبلغ عن FAIL. الملاحظات الخام: {}",
                        if outcome.notes.is_empty() {
                            "لا شيء".to_owned()
                        } else {
                            outcome.notes.join("؛ ")
                        }
                    ),
                );
                item.recommendations_en
                    .push("Confirm the result with the extended inspection before purchase".into());
                item.recommendations_ar
                    .push("أكّد النتيجة بالفحص الممتد قبل الشراء".into());
                attach_evidence(&mut item, outcome);
                findings.push(item);
            }
            TestStatus::Warning => {
                let mut item = finding(
                    "RULE-TEST-002",
                    outcome.component,
                    RiskLevel::Medium,
                    outcome.confidence,
                    format!("{} raised a warning", outcome.test_id),
                    format!("الاختبار {} أطلق تحذيراً", outcome.test_id),
                    format!(
                        "The test executed and reported WARNING. Raw notes: {}",
                        if outcome.notes.is_empty() {
                            "none".to_owned()
                        } else {
                            outcome.notes.join("; ")
                        }
                    ),
                    format!(
                        "الاختبار نُفذ وأبلغ عن WARNING. الملاحظات الخام: {}",
                        if outcome.notes.is_empty() {
                            "لا شيء".to_owned()
                        } else {
                            outcome.notes.join("؛ ")
                        }
                    ),
                );
                attach_evidence(&mut item, outcome);
                findings.push(item);
            }
            TestStatus::Inconclusive => {
                let mut item = finding(
                    "RULE-TEST-003",
                    outcome.component,
                    RiskLevel::Low,
                    outcome.confidence,
                    format!("{} was inconclusive", outcome.test_id),
                    format!("نتيجة الاختبار {} غير حاسمة", outcome.test_id),
                    "The test produced data that was insufficient for a verdict. This is a coverage gap, not evidence of a fault.",
                    "أنتج الاختبار بيانات غير كافية للحكم. هذه فجوة تغطية وليست دليلاً على عطل.",
                );
                item.recommendations_en
                    .push("Rerun the test with a longer budget or the required privilege".into());
                item.recommendations_ar
                    .push("أعد تشغيل الاختبار بمدة أطول أو بالصلاحية المطلوبة".into());
                attach_evidence(&mut item, outcome);
                findings.push(item);
            }
            TestStatus::Pass | TestStatus::NotAvailable | TestStatus::NotTested => {}
        }

        if outcome.status.was_executed() && outcome.evidence.is_empty() {
            let mut item = finding(
                "RULE-EVIDENCE-001",
                outcome.component,
                RiskLevel::Medium,
                outcome.confidence,
                format!("{} produced a verdict without evidence", outcome.test_id),
                format!("الاختبار {} أصدر حكماً بدون دليل", outcome.test_id),
                "Every verdict must carry evidence. This result is treated as lower confidence and should be reproduced.",
                "كل حكم يجب أن يحمل دليلاً. تُعامل هذه النتيجة بثقة أقل ويجب إعادة إنتاجها.",
            );
            item.test_ids.push(outcome.test_id.clone());
            findings.push(item);
        }
    }

    // Coverage rules.
    let executed = outcomes
        .iter()
        .filter(|outcome| outcome.status.was_executed())
        .count();

    let mut critical_without_test = Vec::new();
    for component in [Component::Cpu, Component::Storage, Component::Thermal] {
        let has_executed = outcomes
            .iter()
            .any(|outcome| outcome.component == component && outcome.status.was_executed());
        if !has_executed {
            critical_without_test.push(component);
        }
    }
    if matches!(
        class,
        DeviceClass::Laptop | DeviceClass::Phone | DeviceClass::Tablet | DeviceClass::Unknown
    ) {
        let battery_tested = outcomes.iter().any(|outcome| {
            outcome.component == Component::Battery && outcome.status.was_executed()
        });
        if !battery_tested
            && outcomes
                .iter()
                .any(|outcome| outcome.component == Component::Battery)
        {
            critical_without_test.push(Component::Battery);
        }
    }

    // A critical component with no executed test is a real coverage gap, so it
    // widens the denominator instead of being ignored.
    let relevant = outcomes.len() + critical_without_test.len();
    let coverage = if relevant == 0 {
        0.0
    } else {
        executed as f32 / relevant as f32
    };

    if coverage < 0.5 {
        findings.push(finding(
            "RULE-COVERAGE-001",
            Component::Other,
            RiskLevel::Low,
            1.0,
            format!("Only {:.0}% of the planned tests executed", coverage * 100.0),
            format!("نُفذ {:.0}% فقط من الاختبارات المخطط لها", coverage * 100.0),
            "The assessment reflects a partial inspection. Missing tests are not passes and must not be read as a clean bill of health.",
            "التقييم يعكس فحصاً جزئياً. الاختبارات المفقودة ليست نجاحاً ولا يجوز قراءتها كشهادة سلامة كاملة.",
        ));
    }

    for component in critical_without_test {
        findings.push(finding(
            "RULE-COVERAGE-002",
            component,
            RiskLevel::Medium,
            1.0,
            format!("No executed test for the critical component {}", component.as_str()),
            format!("لا يوجد اختبار منفذ للمكوّن الحرج {}", component.name_ar()),
            "A critical component without an executed test cannot be scored and must not be assumed healthy.",
            "المكوّن الحرج بدون اختبار منفذ لا يمكن تقييمه ولا يجوز افتراض سلامته.",
        ));
    }

    let not_available_critical: Vec<Component> = outcomes
        .iter()
        .filter(|outcome| {
            outcome.status == TestStatus::NotAvailable && is_critical(outcome.component, class)
        })
        .map(|outcome| outcome.component)
        .collect();
    let mut seen = BTreeSet::new();
    for component in not_available_critical {
        if !seen.insert(component) {
            continue;
        }
        findings.push(finding(
            "RULE-COVERAGE-003",
            component,
            RiskLevel::Low,
            1.0,
            format!("{} could not be tested on this platform", component.as_str()),
            format!("تعذّر اختبار {} على هذه المنصة", component.name_ar()),
            "NOT_AVAILABLE is a platform limitation or a missing data source. It is not a pass and it is not a hardware fault.",
            "NOT_AVAILABLE قيد على المنصة أو مصدر بيانات مفقود. ليست نجاحاً وليست عطلاً في العتاد.",
        ));
    }

    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| {
                b.confidence
                    .partial_cmp(&a.confidence)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.title_en.cmp(&b.title_en))
    });

    let highest_severity = findings.iter().map(|item| item.severity).max();
    Analysis {
        findings,
        coverage,
        highest_severity,
        notes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::{EvidenceKind, Measurement, TestOutcome};

    fn outcome(test_id: &str, component: Component, status: TestStatus) -> TestOutcome {
        let mut outcome = TestOutcome::completed(test_id, status, 0.9, chrono::Utc::now());
        outcome.component = component;
        outcome.evidence.push(devicelab_common::evidence_from(
            EvidenceKind::RawValue,
            "raw",
            test_id,
        ));
        outcome
    }

    #[test]
    fn failed_critical_test_is_high_severity() {
        let analysis = analyze(
            &[outcome(
                "storage.health",
                Component::Storage,
                TestStatus::Fail,
            )],
            DeviceClass::Laptop,
        );
        assert_eq!(analysis.highest_severity, Some(RiskLevel::High));
        assert!(
            analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-TEST-001")
        );
    }

    #[test]
    fn worn_battery_produces_a_rule_with_evidence() {
        let mut battery = outcome("battery.health", Component::Battery, TestStatus::Warning);
        battery.measurements.push(Measurement::new(
            "health_ratio",
            0.55,
            "ratio",
            "hal.battery",
        ));
        let analysis = analyze(&[battery], DeviceClass::Laptop);
        let item = analysis
            .findings
            .iter()
            .find(|item| item.rule_id == "RULE-BATTERY-001")
            .expect("battery rule");
        assert_eq!(item.severity, RiskLevel::High);
        assert!(!item.evidence_ids.is_empty());
        assert!(!item.title_ar.is_empty());
    }

    #[test]
    fn storage_wear_and_media_errors_are_separate_findings() {
        let mut storage = outcome("storage.health", Component::Storage, TestStatus::Fail);
        storage.measurements.push(Measurement::new(
            "wear_percent_used",
            91.0,
            "%",
            "hal.smart",
        ));
        storage
            .measurements
            .push(Measurement::new("media_errors", 2.0, "count", "hal.smart"));
        let analysis = analyze(&[storage], DeviceClass::Desktop);
        assert!(
            analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-STORAGE-001")
        );
        assert!(
            analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-STORAGE-002")
        );
    }

    #[test]
    fn untested_critical_component_is_reported() {
        let analysis = analyze(
            &[outcome(
                "system.identity",
                Component::System,
                TestStatus::Pass,
            )],
            DeviceClass::Laptop,
        );
        let rules: Vec<&str> = analysis
            .findings
            .iter()
            .map(|item| item.rule_id.as_str())
            .collect();
        assert!(rules.contains(&"RULE-COVERAGE-002"));
        assert!(analysis.coverage < 1.0);
    }

    #[test]
    fn verdict_without_evidence_is_flagged() {
        let mut bare =
            TestOutcome::completed("cpu.identify", TestStatus::Pass, 1.0, chrono::Utc::now());
        bare.component = Component::Cpu;
        let analysis = analyze(&[bare], DeviceClass::Desktop);
        assert!(
            analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-EVIDENCE-001")
        );
    }

    #[test]
    fn not_available_critical_is_not_a_fault() {
        let analysis = analyze(
            &[outcome(
                "thermal.baseline",
                Component::Thermal,
                TestStatus::NotAvailable,
            )],
            DeviceClass::Desktop,
        );
        assert!(
            !analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-TEST-001")
        );
        assert!(
            analysis
                .findings
                .iter()
                .any(|item| item.rule_id == "RULE-COVERAGE-003")
        );
    }

    #[test]
    fn empty_input_is_not_a_clean_result() {
        let analysis = analyze(&[], DeviceClass::Unknown);
        assert!(analysis.findings.is_empty());
        assert!(analysis.highest_severity.is_none());
        assert!(!analysis.notes.is_empty());
    }
}
