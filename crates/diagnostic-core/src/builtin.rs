//! The built-in, read-only test suite.
//!
//! Every test here is generic over the hardware provider, so the exact same
//! logic runs against real hardware and against the simulator. All tests are
//! read-only and safe to run on a machine with user data.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::Utc;
use devicelab_common::error::TestError;
use devicelab_common::{
    Component, InspectionMode, Measurement, Platform, RiskLevel, TestOutcome, TestStatus,
};
use devicelab_hal::{StorageSmart, ThermalReading};

use crate::{
    DiagnosticTest, InspectionArea, InspectionFinding, TestContext, TestDefinition, json_evidence,
    not_available,
};

const ALL: &[Platform] = &[];

macro_rules! definition {
    ($name:ident, { id: $id:literal, en: $en:literal, ar: $ar:literal, component: $component:expr,
        mode: $mode:expr, estimate: $estimate:literal, risk: $risk:expr, privilege: $privilege:literal }) => {
        const $name: TestDefinition = TestDefinition {
            id: $id,
            name_en: $en,
            name_ar: $ar,
            component: $component,
            min_mode: $mode,
            estimated_ms: $estimate,
            timeout_ms: if $estimate * 5 > 2_000 {
                $estimate * 5
            } else {
                2_000
            },
            risk: $risk,
            requires_privilege: $privilege,
            exclusive: false,
            platforms: ALL,
        };
    };
}

definition!(SYSTEM_IDENTITY, {
    id: "system.identity", en: "System identity", ar: "هوية النظام",
    component: Component::System, mode: InspectionMode::Quick, estimate: 50,
    risk: RiskLevel::Safe, privilege: false
});
definition!(CPU_IDENTIFY, {
    id: "cpu.identify", en: "CPU identification and topology", ar: "تعرّف المعالج وبنية الأنوية",
    component: Component::Cpu, mode: InspectionMode::Quick, estimate: 80,
    risk: RiskLevel::Safe, privilege: false
});
definition!(MEMORY_IDENTIFY, {
    id: "memory.identify", en: "Memory capacity", ar: "سعة الذاكرة",
    component: Component::Memory, mode: InspectionMode::Quick, estimate: 60,
    risk: RiskLevel::Safe, privilege: false
});
definition!(STORAGE_IDENTIFY, {
    id: "storage.identify", en: "Storage enumeration", ar: "حصر وحدات التخزين",
    component: Component::Storage, mode: InspectionMode::Quick, estimate: 150,
    risk: RiskLevel::Safe, privilege: false
});
definition!(GPU_IDENTIFY, {
    id: "gpu.identify", en: "GPU enumeration", ar: "حصر كروت الرسوميات",
    component: Component::Gpu, mode: InspectionMode::Quick, estimate: 100,
    risk: RiskLevel::Safe, privilege: false
});
definition!(DISPLAY_IDENTIFY, {
    id: "display.identify", en: "Display identification", ar: "تعرّف الشاشة",
    component: Component::Display, mode: InspectionMode::Quick, estimate: 80,
    risk: RiskLevel::Safe, privilege: false
});
definition!(BATTERY_IDENTIFY, {
    id: "battery.identify", en: "Battery identification", ar: "تعرّف البطارية",
    component: Component::Battery, mode: InspectionMode::Quick, estimate: 100,
    risk: RiskLevel::Safe, privilege: false
});
definition!(NETWORK_IDENTIFY, {
    id: "network.identify", en: "Network interface inventory", ar: "حصر منافذ الاتصال",
    component: Component::Network, mode: InspectionMode::Quick, estimate: 80,
    risk: RiskLevel::Safe, privilege: false
});
definition!(AUDIO_IDENTIFY, {
    id: "audio.identify", en: "Audio device inventory", ar: "حصر أجهزة الصوت",
    component: Component::Audio, mode: InspectionMode::Quick, estimate: 80,
    risk: RiskLevel::Safe, privilege: false
});
definition!(THERMAL_BASELINE, {
    id: "thermal.baseline", en: "Thermal baseline", ar: "خط أساس الحرارة",
    component: Component::Thermal, mode: InspectionMode::Standard, estimate: 300,
    risk: RiskLevel::Safe, privilege: false
});
definition!(STORAGE_HEALTH, {
    id: "storage.health", en: "Storage health indicators", ar: "مؤشرات صحة التخزين",
    component: Component::Storage, mode: InspectionMode::Standard, estimate: 500,
    risk: RiskLevel::Safe, privilege: false
});
definition!(BATTERY_HEALTH, {
    id: "battery.health", en: "Battery health", ar: "صحة البطارية",
    component: Component::Battery, mode: InspectionMode::Standard, estimate: 200,
    risk: RiskLevel::Safe, privilege: false
});
definition!(CPU_FREQUENCY, {
    id: "cpu.frequency", en: "CPU frequency scaling", ar: "ترددات المعالج وسياسة التشغيل",
    component: Component::Cpu, mode: InspectionMode::Standard, estimate: 150,
    risk: RiskLevel::Safe, privilege: false
});
definition!(MEMORY_ERRORS, {
    id: "memory.errors", en: "ECC memory error counters", ar: "عدّادات أخطاء ذاكرة ECC",
    component: Component::Memory, mode: InspectionMode::Standard, estimate: 100,
    risk: RiskLevel::Safe, privilege: false
});
definition!(PHYSICAL_INSPECTION, {
    id: "physical.inspection", en: "Physical inspection findings", ar: "نتائج الفحص المادي",
    component: Component::System, mode: InspectionMode::Quick, estimate: 20,
    risk: RiskLevel::Safe, privilege: false
});

/// Thermal response test. It applies a bounded load, so it is exclusive and
/// only runs in Extended mode. The definition is manual because the macro does
/// not model exclusivity.
const THERMAL_LOAD: TestDefinition = TestDefinition {
    id: "thermal.load",
    name_en: "Thermal response under load",
    name_ar: "الاستجابة الحرارية تحت الحمل",
    component: Component::Thermal,
    min_mode: InspectionMode::Extended,
    estimated_ms: 3_500,
    timeout_ms: 20_000,
    risk: RiskLevel::Low,
    requires_privilege: false,
    exclusive: true,
    platforms: ALL,
};

/// All definitions in execution order. Exported to `data/test-definitions`.
#[must_use]
pub fn definitions() -> Vec<&'static TestDefinition> {
    vec![
        &SYSTEM_IDENTITY,
        &CPU_IDENTIFY,
        &CPU_FREQUENCY,
        &MEMORY_IDENTIFY,
        &MEMORY_ERRORS,
        &STORAGE_IDENTIFY,
        &GPU_IDENTIFY,
        &DISPLAY_IDENTIFY,
        &BATTERY_IDENTIFY,
        &NETWORK_IDENTIFY,
        &AUDIO_IDENTIFY,
        &THERMAL_BASELINE,
        &THERMAL_LOAD,
        &STORAGE_HEALTH,
        &BATTERY_HEALTH,
    ]
}

/// Instantiate the built-in suite.
#[must_use]
pub fn builtin_tests() -> Vec<Arc<dyn DiagnosticTest>> {
    vec![
        Arc::new(SystemIdentity),
        Arc::new(CpuIdentify),
        Arc::new(CpuFrequencyTest),
        Arc::new(MemoryIdentify),
        Arc::new(MemoryErrorsTest),
        Arc::new(StorageIdentify),
        Arc::new(GpuIdentify),
        Arc::new(DisplayIdentify),
        Arc::new(BatteryIdentify),
        Arc::new(NetworkIdentify),
        Arc::new(AudioIdentify),
        Arc::new(ThermalBaseline),
        Arc::new(ThermalLoadTest::default()),
        Arc::new(StorageHealth),
        Arc::new(BatteryHealth),
        Arc::new(PhysicalInspectionTest),
    ]
}

fn measurement(name: &str, value: f64, unit: &str, source: &str) -> Measurement {
    Measurement::new(name, value, unit, source)
}

fn unavailable(
    def: &'static TestDefinition,
    err: &devicelab_hal::HalError,
    started: chrono::DateTime<Utc>,
) -> TestOutcome {
    let mut outcome = not_available(def.id, err.message.clone(), started);
    outcome.error = Some(TestError::new(err.code, err.message.clone()));
    outcome
}

fn provider_failure(
    def: &'static TestDefinition,
    err: &devicelab_hal::HalError,
    started: chrono::DateTime<Utc>,
) -> TestOutcome {
    let mut outcome = not_available(
        def.id,
        format!("{}: {}", err.code.code(), err.message),
        started,
    );
    outcome.error = Some(TestError::new(err.code, err.message.clone()));
    outcome
}

struct SystemIdentity;

#[async_trait]
impl DiagnosticTest for SystemIdentity {
    fn definition(&self) -> &'static TestDefinition {
        &SYSTEM_IDENTITY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.system() {
            Ok(info) => {
                let mut outcome =
                    TestOutcome::completed(SYSTEM_IDENTITY.id, TestStatus::Pass, 1.0, started);
                outcome
                    .evidence
                    .push(json_evidence("system identity", &info));
                if info.serial.is_none() {
                    outcome
                        .notes
                        .push("serial number not exposed; identity comparison is limited".into());
                }
                outcome
            }
            Err(err) => provider_failure(&SYSTEM_IDENTITY, &err, started),
        }
    }
}

struct CpuIdentify;

#[async_trait]
impl DiagnosticTest for CpuIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &CPU_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.cpu() {
            Ok(cpu) => {
                let status = if cpu.logical_cores == 0 {
                    TestStatus::Fail
                } else {
                    TestStatus::Pass
                };
                let mut outcome = TestOutcome::completed(CPU_IDENTIFY.id, status, 1.0, started);
                outcome.measurements.push(measurement(
                    "logical_cores",
                    f64::from(cpu.logical_cores),
                    "count",
                    "hal.cpu",
                ));
                outcome.measurements.push(measurement(
                    "physical_cores",
                    f64::from(cpu.physical_cores),
                    "count",
                    "hal.cpu",
                ));
                if let Some(max) = cpu.max_mhz {
                    outcome.measurements.push(measurement(
                        "max_clock",
                        f64::from(max),
                        "MHz",
                        "hal.cpu",
                    ));
                }
                outcome
                    .evidence
                    .push(json_evidence("CPU information", &cpu));
                if cpu.base_mhz.is_none() {
                    outcome
                        .notes
                        .push("base clock not exposed by this adapter".into());
                }
                if cpu.logical_cores == 0 {
                    outcome
                        .notes
                        .push("provider reported zero logical cores".into());
                }
                outcome
            }
            Err(err) => provider_failure(&CPU_IDENTIFY, &err, started),
        }
    }
}

struct CpuFrequencyTest;

#[async_trait]
impl DiagnosticTest for CpuFrequencyTest {
    fn definition(&self) -> &'static TestDefinition {
        &CPU_FREQUENCY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let info = match ctx.provider.cpu_frequency() {
            Ok(info) => info,
            Err(err) => return unavailable(&CPU_FREQUENCY, &err, started),
        };
        if info.cores.is_empty() {
            return not_available(CPU_FREQUENCY.id, "no core reported a clock", started);
        }

        let zero: Vec<u32> = info
            .cores
            .iter()
            .filter(|core| core.current_mhz == 0)
            .map(|core| core.cpu)
            .collect();
        let capped: Vec<u32> = info
            .cores
            .iter()
            .filter(|core| match (core.max_mhz, core.rated_max_mhz) {
                (Some(max), Some(rated)) if rated > 0 => u64::from(max) * 10 < u64::from(rated) * 9,
                _ => false,
            })
            .map(|core| core.cpu)
            .collect();
        let inconsistent: Vec<u32> = info
            .cores
            .iter()
            .filter(|core| {
                core.max_mhz
                    .is_some_and(|max| core.current_mhz > max.saturating_mul(12) / 10)
            })
            .map(|core| core.cpu)
            .collect();

        // A firmware cap is a policy observation, not proof of a fault, so it
        // is recorded without changing the verdict. Contradictory readings are
        // different: the data cannot be trusted, so the test warns.
        let status = if zero.len() == info.cores.len() {
            TestStatus::Inconclusive
        } else if !inconsistent.is_empty() {
            TestStatus::Warning
        } else {
            TestStatus::Pass
        };

        let mut outcome = TestOutcome::completed(CPU_FREQUENCY.id, status, 0.85, started);
        for core in &info.cores {
            outcome.measurements.push(measurement(
                &format!("current_mhz.cpu{}", core.cpu),
                f64::from(core.current_mhz),
                "MHz",
                "hal.cpufreq",
            ));
            if let Some(max) = core.max_mhz {
                outcome.measurements.push(measurement(
                    &format!("policy_max_mhz.cpu{}", core.cpu),
                    f64::from(max),
                    "MHz",
                    "hal.cpufreq",
                ));
            }
        }
        if let Some(governor) = &info.governor {
            outcome.notes.push(format!("scaling governor: {governor}"));
        }
        if let Some(driver) = &info.driver {
            outcome.notes.push(format!("scaling driver: {driver}"));
        }
        if !capped.is_empty() {
            outcome.notes.push(format!(
                "firmware or thermal policy caps core(s) {} below their rated maximum; this is a policy limit, not proof of a fault",
                join_ids(&capped)
            ));
        }
        if !zero.is_empty() {
            outcome.notes.push(format!(
                "core(s) {} reported a zero clock and were excluded from the sample",
                join_ids(&zero)
            ));
        }
        if !inconsistent.is_empty() {
            outcome.notes.push(format!(
                "core(s) {} reported a current clock above their own policy maximum",
                join_ids(&inconsistent)
            ));
        }
        outcome
            .evidence
            .push(json_evidence("CPU frequency sample", &info));
        outcome
    }
}

fn join_ids(ids: &[u32]) -> String {
    ids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

struct MemoryIdentify;

#[async_trait]
impl DiagnosticTest for MemoryIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &MEMORY_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.memory() {
            Ok(memory) => {
                let gib = memory.total_bytes as f64 / 1024.0 / 1024.0 / 1024.0;
                let status = if memory.total_bytes == 0 {
                    TestStatus::Fail
                } else if gib < 4.0 {
                    TestStatus::Warning
                } else {
                    TestStatus::Pass
                };
                let mut outcome = TestOutcome::completed(MEMORY_IDENTIFY.id, status, 1.0, started);
                outcome.measurements.push(measurement(
                    "total_memory_gib",
                    gib,
                    "GiB",
                    "hal.memory",
                ));
                outcome
                    .evidence
                    .push(json_evidence("memory information", &memory));
                if status == TestStatus::Warning {
                    outcome
                        .notes
                        .push("less than 4 GiB available; modern workloads may struggle".into());
                }
                outcome
            }
            Err(err) => provider_failure(&MEMORY_IDENTIFY, &err, started),
        }
    }
}

struct MemoryErrorsTest;

#[async_trait]
impl DiagnosticTest for MemoryErrorsTest {
    fn definition(&self) -> &'static TestDefinition {
        &MEMORY_ERRORS
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let counts = match ctx.provider.memory_errors() {
            Ok(counts) => counts,
            Err(err) => {
                let mut outcome = unavailable(&MEMORY_ERRORS, &err, started);
                outcome.notes.push(
                    "no ECC error counters are exposed; this is a coverage gap, not proof that memory is healthy"
                        .into(),
                );
                return outcome;
            }
        };

        // Thresholds are documented in docs/TEST-METHODOLOGY.md: a single
        // uncorrected error is a fault, sustained correctable errors are a
        // warning that the module is degrading.
        let status = if counts.uncorrectable > 0 || counts.correctable > 1_000 {
            TestStatus::Fail
        } else if counts.correctable > 0 {
            TestStatus::Warning
        } else {
            TestStatus::Pass
        };

        let mut outcome = TestOutcome::completed(MEMORY_ERRORS.id, status, 0.9, started);
        outcome.measurements.push(measurement(
            "correctable_errors",
            counts.correctable as f64,
            "count",
            "hal.edac",
        ));
        outcome.measurements.push(measurement(
            "uncorrectable_errors",
            counts.uncorrectable as f64,
            "count",
            "hal.edac",
        ));
        outcome.measurements.push(measurement(
            "controllers",
            f64::from(counts.controllers),
            "count",
            "hal.edac",
        ));
        if counts.uncorrectable > 0 {
            outcome.notes.push(format!(
                "{} uncorrectable memory error(s) recorded",
                counts.uncorrectable
            ));
        }
        if counts.correctable > 0 {
            outcome.notes.push(format!(
                "{} correctable memory error(s) recorded",
                counts.correctable
            ));
        }
        outcome
            .evidence
            .push(json_evidence("ECC memory error counters", &counts));
        outcome
    }
}

struct StorageIdentify;

#[async_trait]
impl DiagnosticTest for StorageIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &STORAGE_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.storage() {
            Ok(devices) if devices.is_empty() => {
                let mut outcome = not_available(
                    STORAGE_IDENTIFY.id,
                    "the adapter exposed no storage devices",
                    started,
                );
                outcome.confidence = 0.7;
                outcome
            }
            Ok(devices) => {
                let mut outcome =
                    TestOutcome::completed(STORAGE_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                outcome.measurements.push(measurement(
                    "device_count",
                    devices.len() as f64,
                    "count",
                    "hal.storage",
                ));
                for device in &devices {
                    outcome.measurements.push(measurement(
                        &format!("capacity_bytes.{}", device.device),
                        device.capacity_bytes as f64,
                        "bytes",
                        "hal.storage",
                    ));
                }
                outcome
                    .evidence
                    .push(json_evidence("storage devices", &devices));
                outcome
            }
            Err(err) => unavailable(&STORAGE_IDENTIFY, &err, started),
        }
    }
}

struct GpuIdentify;

#[async_trait]
impl DiagnosticTest for GpuIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &GPU_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.gpu() {
            Ok(gpus) if gpus.is_empty() => {
                not_available(GPU_IDENTIFY.id, "no GPU exposed by the adapter", started)
            }
            Ok(gpus) => {
                let mut outcome =
                    TestOutcome::completed(GPU_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                outcome.measurements.push(measurement(
                    "gpu_count",
                    gpus.len() as f64,
                    "count",
                    "hal.gpu",
                ));
                outcome
                    .evidence
                    .push(json_evidence("GPU information", &gpus));
                outcome
            }
            Err(err) => unavailable(&GPU_IDENTIFY, &err, started),
        }
    }
}

struct DisplayIdentify;

#[async_trait]
impl DiagnosticTest for DisplayIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &DISPLAY_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.display() {
            Ok(Some(display)) => {
                let mut outcome =
                    TestOutcome::completed(DISPLAY_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                outcome.measurements.push(measurement(
                    "width",
                    f64::from(display.width),
                    "px",
                    "hal.display",
                ));
                outcome.measurements.push(measurement(
                    "height",
                    f64::from(display.height),
                    "px",
                    "hal.display",
                ));
                if let Some(hz) = display.refresh_hz {
                    outcome.measurements.push(measurement(
                        "refresh_rate",
                        f64::from(hz),
                        "Hz",
                        "hal.display",
                    ));
                }
                outcome
                    .evidence
                    .push(json_evidence("display information", &display));
                outcome
            }
            Ok(None) => not_available(DISPLAY_IDENTIFY.id, "no display attached", started),
            Err(err) => unavailable(&DISPLAY_IDENTIFY, &err, started),
        }
    }
}

struct BatteryIdentify;

#[async_trait]
impl DiagnosticTest for BatteryIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &BATTERY_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.battery() {
            Ok(Some(battery)) => {
                let mut outcome =
                    TestOutcome::completed(BATTERY_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                if let Some(design) = battery.design_capacity_mwh {
                    outcome.measurements.push(measurement(
                        "design_capacity",
                        design,
                        "mWh",
                        "hal.battery",
                    ));
                }
                if let Some(full) = battery.full_charge_capacity_mwh {
                    outcome.measurements.push(measurement(
                        "full_charge_capacity",
                        full,
                        "mWh",
                        "hal.battery",
                    ));
                }
                if let Some(cycles) = battery.charge_cycles {
                    outcome.measurements.push(measurement(
                        "charge_cycles",
                        f64::from(cycles),
                        "count",
                        "hal.battery",
                    ));
                }
                outcome
                    .evidence
                    .push(json_evidence("battery information", &battery));
                outcome
            }
            Ok(None) => not_available(
                BATTERY_IDENTIFY.id,
                "no battery present (typical for desktops)",
                started,
            ),
            Err(err) => unavailable(&BATTERY_IDENTIFY, &err, started),
        }
    }
}

struct NetworkIdentify;

#[async_trait]
impl DiagnosticTest for NetworkIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &NETWORK_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.network() {
            Ok(interfaces) if interfaces.is_empty() => {
                not_available(NETWORK_IDENTIFY.id, "no network interfaces found", started)
            }
            Ok(interfaces) => {
                let mut outcome =
                    TestOutcome::completed(NETWORK_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                outcome.measurements.push(measurement(
                    "interface_count",
                    interfaces.len() as f64,
                    "count",
                    "hal.network",
                ));
                outcome
                    .evidence
                    .push(json_evidence("network interfaces", &interfaces));
                outcome
            }
            Err(err) => unavailable(&NETWORK_IDENTIFY, &err, started),
        }
    }
}

struct AudioIdentify;

#[async_trait]
impl DiagnosticTest for AudioIdentify {
    fn definition(&self) -> &'static TestDefinition {
        &AUDIO_IDENTIFY
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.audio() {
            Ok(devices) if devices.is_empty() => {
                not_available(AUDIO_IDENTIFY.id, "no audio devices found", started)
            }
            Ok(devices) => {
                let mut outcome =
                    TestOutcome::completed(AUDIO_IDENTIFY.id, TestStatus::Pass, 1.0, started);
                outcome.measurements.push(measurement(
                    "device_count",
                    devices.len() as f64,
                    "count",
                    "hal.audio",
                ));
                outcome
                    .evidence
                    .push(json_evidence("audio devices", &devices));
                outcome
            }
            Err(err) => unavailable(&AUDIO_IDENTIFY, &err, started),
        }
    }
}

struct ThermalBaseline;

#[async_trait]
impl DiagnosticTest for ThermalBaseline {
    fn definition(&self) -> &'static TestDefinition {
        &THERMAL_BASELINE
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        match ctx.provider.thermal() {
            Ok(readings) if readings.is_empty() => {
                not_available(THERMAL_BASELINE.id, "no thermal sensors exposed", started)
            }
            Ok(readings) => {
                let hottest = readings
                    .iter()
                    .map(|reading| reading.temp_c)
                    .fold(f64::MIN, f64::max);
                let status = if hottest > 95.0 {
                    TestStatus::Fail
                } else if hottest > 85.0 {
                    TestStatus::Warning
                } else {
                    TestStatus::Pass
                };
                let mut outcome = TestOutcome::completed(THERMAL_BASELINE.id, status, 0.9, started);
                for reading in &readings {
                    outcome.measurements.push(measurement(
                        &format!("temp.{}", reading.sensor),
                        reading.temp_c,
                        "C",
                        "hal.thermal",
                    ));
                }
                outcome
                    .evidence
                    .push(json_evidence("thermal readings", &readings));
                if status == TestStatus::Fail {
                    outcome.notes.push(format!(
                        "idle temperature {hottest:.1} C exceeds the 95 C safety threshold"
                    ));
                } else if status == TestStatus::Warning {
                    outcome.notes.push(format!(
                        "idle temperature {hottest:.1} C is above the 85 C warning threshold"
                    ));
                }
                outcome
            }
            Err(err) => unavailable(&THERMAL_BASELINE, &err, started),
        }
    }
}

struct ThermalLoadTest {
    duration_ms: u64,
}

impl Default for ThermalLoadTest {
    fn default() -> Self {
        Self { duration_ms: 3_000 }
    }
}

fn hottest(readings: &[ThermalReading]) -> Option<(String, f64)> {
    readings
        .iter()
        .map(|reading| (reading.sensor.clone(), reading.temp_c))
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}

/// Apply a bounded CPU load and watch the thermal sensors. This is a smoke
/// test, not a sustained stress test: it never runs longer than four seconds,
/// uses at most four threads, and stops early when a sensor reaches 92 C.
#[async_trait]
impl DiagnosticTest for ThermalLoadTest {
    fn definition(&self) -> &'static TestDefinition {
        &THERMAL_LOAD
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let baseline = match ctx.provider.thermal() {
            Ok(readings) => readings,
            Err(err) => return unavailable(&THERMAL_LOAD, &err, started),
        };
        let Some((idle_sensor, idle_c)) = hottest(&baseline) else {
            return not_available(THERMAL_LOAD.id, "no thermal sensors exposed", started);
        };

        let duration_ms = self.duration_ms.clamp(50, 4_000);
        let mut peak_c = idle_c;
        let mut peak_sensor = idle_sensor.clone();
        let mut samples = 0u64;
        let mut load_seconds = 0.0_f64;
        let mut threads = 0usize;
        let mut aborted = false;
        let mut last_readings = baseline.clone();

        let status = if idle_c >= 95.0 {
            TestStatus::Fail
        } else if idle_c >= 85.0 {
            TestStatus::Warning
        } else {
            threads = std::thread::available_parallelism()
                .map(std::num::NonZeroUsize::get)
                .unwrap_or(1)
                .clamp(1, 4);
            let stop = Arc::new(AtomicBool::new(false));
            let mut handles = Vec::with_capacity(threads);
            for _ in 0..threads {
                let stop = Arc::clone(&stop);
                handles.push(std::thread::spawn(move || {
                    let mut value = 0x9E37_79B9_7F4A_7C15_u64;
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..10_000 {
                            value = value
                                .wrapping_mul(6_364_136_223_846_793_005)
                                .wrapping_add(1_442_695_040_888_963_407);
                        }
                        std::hint::black_box(value);
                    }
                }));
            }

            let load_started = Instant::now();
            let deadline = load_started + Duration::from_millis(duration_ms);
            loop {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200).min(deadline - now)).await;
                let Ok(readings) = ctx.provider.thermal() else {
                    continue;
                };
                if readings.is_empty() {
                    continue;
                }
                samples += 1;
                if let Some((sensor, temp)) = hottest(&readings)
                    && temp > peak_c
                {
                    peak_c = temp;
                    peak_sensor = sensor;
                }
                last_readings = readings;
                if peak_c >= 92.0 {
                    aborted = true;
                    break;
                }
            }
            stop.store(true, Ordering::Relaxed);
            for handle in handles {
                let _ = handle.join();
            }
            load_seconds = load_started.elapsed().as_secs_f64();

            if samples == 0 {
                TestStatus::Inconclusive
            } else if peak_c >= 95.0 {
                TestStatus::Fail
            } else if peak_c >= 85.0 || peak_c - idle_c >= 25.0 {
                TestStatus::Warning
            } else {
                TestStatus::Pass
            }
        };

        let confidence = if samples >= 3 { 0.9 } else { 0.7 };
        let mut outcome = TestOutcome::completed(THERMAL_LOAD.id, status, confidence, started);
        outcome
            .measurements
            .push(measurement("idle_c", idle_c, "C", "hal.thermal"));
        outcome
            .measurements
            .push(measurement("peak_c", peak_c, "C", "hal.thermal"));
        outcome.measurements.push(measurement(
            "rise_c",
            (peak_c - idle_c).max(0.0),
            "C",
            "hal.thermal",
        ));
        outcome.measurements.push(measurement(
            "load_seconds",
            load_seconds,
            "s",
            "diagnostic-core",
        ));
        outcome.measurements.push(measurement(
            "load_threads",
            threads as f64,
            "count",
            "diagnostic-core",
        ));
        outcome.measurements.push(measurement(
            "samples",
            samples as f64,
            "count",
            "diagnostic-core",
        ));

        if threads == 0 {
            outcome.notes.push(format!(
                "load was skipped because the idle temperature {idle_c:.1} C already reached the safety threshold"
            ));
        } else {
            outcome.notes.push(format!(
                "bounded {duration_ms} ms load on {threads} thread(s); this is a smoke test, not a sustained stress test"
            ));
        }
        outcome.notes.push(format!(
            "peak {peak_c:.1} C on {peak_sensor} ({:+.1} C from idle)",
            peak_c - idle_c
        ));
        if aborted {
            outcome
                .notes
                .push("load stopped at the 92 C safety margin before the planned duration".into());
        }
        if samples == 0 && threads > 0 {
            outcome.notes.push(
                "thermal sensors stopped responding during the load; the verdict is inconclusive"
                    .into(),
            );
        }
        outcome
            .evidence
            .push(json_evidence("thermal readings before load", &baseline));
        outcome.evidence.push(json_evidence(
            "thermal readings at the end of the load",
            &last_readings,
        ));
        outcome
            .notes
            .push("thresholds: fail at 95 C, warn at 85 C or a rise of 25 C".into());
        outcome
    }
}

struct StorageHealth;

fn worst_smart(reports: &[StorageSmart]) -> Option<&StorageSmart> {
    reports.iter().max_by(|a, b| {
        let wear_a = a.smart.wear_percent_used.unwrap_or(0.0);
        let wear_b = b.smart.wear_percent_used.unwrap_or(0.0);
        wear_a
            .partial_cmp(&wear_b)
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// SMART data is requested through its own HAL call so enumeration stays fast
/// and a slow or unavailable helper never delays `detect`. Adapters that attach
/// SMART during enumeration remain supported as a fallback.
fn storage_smart_reports(
    ctx: &TestContext<'_>,
) -> Result<Vec<StorageSmart>, (Option<TestError>, Vec<String>)> {
    let mut notes = Vec::new();
    match ctx.provider.storage_smart() {
        Ok(reports) if !reports.is_empty() => return Ok(reports),
        Ok(_) => notes.push("the adapter returned no SMART report".into()),
        Err(err) => notes.push(format!("SMART read failed: {}", err.message)),
    }
    match ctx.provider.storage() {
        Ok(devices) => {
            let reports: Vec<StorageSmart> = devices
                .into_iter()
                .filter_map(|device| {
                    let smart = device.smart?;
                    Some(StorageSmart {
                        device: device.device,
                        temperature_c: device.temperature_c,
                        smart,
                    })
                })
                .collect();
            if reports.is_empty() {
                Err((None, notes))
            } else {
                Ok(reports)
            }
        }
        Err(err) => Err((Some(TestError::new(err.code, err.message.clone())), {
            notes.push(format!("storage enumeration failed: {}", err.message));
            notes
        })),
    }
}

#[async_trait]
impl DiagnosticTest for StorageHealth {
    fn definition(&self) -> &'static TestDefinition {
        &STORAGE_HEALTH
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let reports = match storage_smart_reports(ctx) {
            Ok(reports) => reports,
            Err((error, notes)) => {
                let mut outcome = not_available(
                    STORAGE_HEALTH.id,
                    "SMART/NVMe health counters are not available",
                    started,
                );
                outcome.notes.extend(notes);
                outcome.notes.push(
                    "absence of health data is a coverage gap, not proof that the drive is healthy"
                        .into(),
                );
                outcome.error = error;
                return outcome;
            }
        };
        let Some(report) = worst_smart(&reports) else {
            let mut outcome = not_available(
                STORAGE_HEALTH.id,
                "SMART/NVMe health counters are not exposed by this adapter",
                started,
            );
            outcome.notes.push(
                "absence of health data is a coverage gap, not proof that the drive is healthy"
                    .into(),
            );
            return outcome;
        };
        let smart = &report.smart;

        let health_failed = smart
            .health
            .as_deref()
            .is_some_and(|value| value.to_ascii_uppercase().contains("FAIL"));
        let media_errors = smart.media_errors.unwrap_or(0);
        let wear = smart.wear_percent_used.unwrap_or(0.0);
        let unsafe_shutdowns = smart.unsafe_shutdowns.unwrap_or(0);
        let reallocated = smart.reallocated_sectors.unwrap_or(0);

        let status = if health_failed || media_errors > 0 || wear >= 90.0 {
            TestStatus::Fail
        } else if wear >= 80.0 || unsafe_shutdowns > 1_000 || reallocated > 0 {
            TestStatus::Warning
        } else {
            TestStatus::Pass
        };

        let mut outcome = TestOutcome::completed(STORAGE_HEALTH.id, status, 0.9, started);
        outcome
            .measurements
            .push(measurement("wear_percent_used", wear, "%", "hal.smart"));
        outcome.measurements.push(measurement(
            "media_errors",
            media_errors as f64,
            "count",
            "hal.smart",
        ));
        outcome.measurements.push(measurement(
            "unsafe_shutdowns",
            unsafe_shutdowns as f64,
            "count",
            "hal.smart",
        ));
        if let Some(hours) = smart.power_on_hours {
            outcome.measurements.push(measurement(
                "power_on_hours",
                hours as f64,
                "hours",
                "hal.smart",
            ));
        }
        outcome.measurements.push(measurement(
            "reallocated_sectors",
            reallocated as f64,
            "count",
            "hal.smart",
        ));
        outcome.evidence.push(json_evidence(
            format!("SMART data for {}", report.device),
            &reports,
        ));
        if health_failed {
            outcome
                .notes
                .push("the drive reports a failed SMART health status".into());
        }
        if media_errors > 0 {
            outcome
                .notes
                .push(format!("{media_errors} media errors reported"));
        }
        if wear >= 80.0 {
            outcome
                .notes
                .push(format!("wear indicator at {wear:.0}% of rated endurance"));
        }
        outcome
    }
}

struct BatteryHealth;

#[async_trait]
impl DiagnosticTest for BatteryHealth {
    fn definition(&self) -> &'static TestDefinition {
        &BATTERY_HEALTH
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let battery = match ctx.provider.battery() {
            Ok(Some(battery)) => battery,
            Ok(None) => {
                return not_available(BATTERY_HEALTH.id, "no battery present", started);
            }
            Err(err) => return unavailable(&BATTERY_HEALTH, &err, started),
        };

        let Some(health) = battery.health_ratio() else {
            let mut outcome =
                TestOutcome::completed(BATTERY_HEALTH.id, TestStatus::Inconclusive, 0.5, started);
            outcome.notes.push(
                "design or full-charge capacity unavailable; health cannot be computed".into(),
            );
            if let Some(cycles) = battery.charge_cycles {
                outcome.measurements.push(measurement(
                    "charge_cycles",
                    f64::from(cycles),
                    "count",
                    "hal.battery",
                ));
            }
            outcome
                .evidence
                .push(json_evidence("battery information", &battery));
            return outcome;
        };

        let cycles = battery.charge_cycles.unwrap_or(0);
        let status = if health < 0.60 {
            TestStatus::Fail
        } else if health < 0.80 || cycles > 800 {
            TestStatus::Warning
        } else {
            TestStatus::Pass
        };
        let confidence = if battery.design_capacity_mwh.is_some() {
            0.9
        } else {
            0.55
        };
        let mut outcome = TestOutcome::completed(BATTERY_HEALTH.id, status, confidence, started);
        outcome
            .measurements
            .push(measurement("health_ratio", health, "ratio", "hal.battery"));
        outcome.measurements.push(measurement(
            "charge_cycles",
            f64::from(cycles),
            "count",
            "hal.battery",
        ));
        outcome
            .evidence
            .push(json_evidence("battery health inputs", &battery));
        if health < 0.80 {
            outcome.notes.push(format!(
                "full-charge capacity is {:.0}% of design capacity",
                health * 100.0
            ));
        }
        if cycles > 800 {
            outcome
                .notes
                .push(format!("{cycles} charge cycles reported"));
        }
        outcome
    }
}

/// Physical inspection findings, entered by a person.
///
/// This test never looks at hardware. It reports what an operator recorded, and
/// when no checklist was supplied it reports the gap instead of inventing a
/// verdict. That is the whole point of keeping it separate from the automated
/// tests: a report must be able to tell "software looked and found this" from
/// "a person recorded this".
struct PhysicalInspectionTest;

#[async_trait]
impl DiagnosticTest for PhysicalInspectionTest {
    fn definition(&self) -> &'static TestDefinition {
        &PHYSICAL_INSPECTION
    }

    async fn run(&self, ctx: &TestContext<'_>) -> TestOutcome {
        let started = Utc::now();
        let Some(inspection) = ctx.physical else {
            return not_available(
                PHYSICAL_INSPECTION.id,
                "no physical inspection was recorded; supply findings with `--inspection <file>`",
                started,
            );
        };

        // An empty checklist is still a real result: the operator looked at
        // nothing, so the test is executed but honest about zero coverage.
        let inspected = inspection.inspected_count();
        if inspected == 0 {
            let mut outcome = TestOutcome::completed(
                PHYSICAL_INSPECTION.id,
                TestStatus::NotAvailable,
                1.0,
                started,
            );
            outcome
                .notes
                .push("no area was recorded as inspected; coverage is zero".to_owned());
            outcome
                .evidence
                .push(json_evidence("physical inspection checklist", inspection));
            return outcome;
        }

        let worst = inspection
            .worst()
            .unwrap_or(InspectionFinding::NotInspected);
        let status = match worst {
            InspectionFinding::LiquidEvidence | InspectionFinding::Missing => TestStatus::Fail,
            InspectionFinding::Damaged => TestStatus::Warning,
            InspectionFinding::Intact | InspectionFinding::MinorWear => TestStatus::Pass,
            // `Uncertain` is a finding, not a verdict, and must never read as a
            // pass; it is reported as inconclusive instead.
            InspectionFinding::Uncertain | InspectionFinding::NotInspected => {
                TestStatus::Inconclusive
            }
        };

        let mut outcome = TestOutcome::completed(PHYSICAL_INSPECTION.id, status, 1.0, started);
        for area in inspection.recorded_areas() {
            let finding = inspection.finding(area);
            if finding == InspectionFinding::NotInspected {
                continue;
            }
            outcome.measurements.push(Measurement::new(
                format!("physical.{area}"),
                1.0,
                finding.as_str(),
                "operator-entered",
            ));
        }
        outcome.measurements.push(Measurement::new(
            "areas_inspected",
            inspected as f64,
            "areas",
            "operator-entered",
        ));
        outcome.notes.push(format!(
            "{inspected} area(s) recorded by a person, not by the software; \
             most severe finding: {}",
            worst.label_en()
        ));
        if let Some(inspected_by) = &inspection.inspected_by {
            outcome
                .notes
                .push(format!("inspection recorded by {inspected_by}"));
        }
        let unrecorded = InspectionArea::ALL
            .iter()
            .filter(|area| inspection.finding(**area) == InspectionFinding::NotInspected)
            .count();
        if unrecorded > 0 {
            outcome.notes.push(format!(
                "{unrecorded} of {} area(s) were not recorded and are reported as not inspected",
                InspectionArea::ALL.len()
            ));
        }
        outcome
            .evidence
            .push(json_evidence("physical inspection checklist", inspection));
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PhysicalInspection;
    use devicelab_hal::HardwareProvider;
    use devicelab_hal::mock::{MockProfile, MockProvider};

    async fn run_test(test: &dyn DiagnosticTest, provider: &dyn HardwareProvider) -> TestOutcome {
        let ctx = TestContext {
            provider,
            physical: None,
        };
        test.run(&ctx).await
    }

    async fn run_test_with_inspection(
        test: &dyn DiagnosticTest,
        provider: &dyn HardwareProvider,
        physical: &crate::PhysicalInspection,
    ) -> TestOutcome {
        let ctx = TestContext {
            provider,
            physical: Some(physical),
        };
        test.run(&ctx).await
    }

    #[tokio::test]
    async fn healthy_laptop_passes_identification() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        for test in builtin_tests() {
            if test.definition().min_mode != InspectionMode::Quick {
                continue;
            }
            let outcome = run_test(test.as_ref(), &provider).await;
            assert!(
                outcome.status.is_pass() || outcome.status == TestStatus::NotAvailable,
                "{} => {:?}",
                outcome.test_id,
                outcome.status
            );
        }
    }

    #[tokio::test]
    async fn worn_phone_battery_warns_or_fails() {
        let provider = MockProvider::new(MockProfile::WornPhone);
        let outcome = run_test(&BatteryHealth, &provider).await;
        assert!(
            matches!(outcome.status, TestStatus::Warning | TestStatus::Fail),
            "{:?}",
            outcome.status
        );
    }

    #[tokio::test]
    async fn throttling_laptop_thermal_warns() {
        let provider = MockProvider::new(MockProfile::ThrottlingLaptop);
        let outcome = run_test(&ThermalBaseline, &provider).await;
        assert_eq!(outcome.status, TestStatus::Warning);
        assert!(outcome.confidence > 0.8);
    }

    #[tokio::test]
    async fn desktop_battery_is_not_available_not_a_pass() {
        let provider = MockProvider::new(MockProfile::Desktop);
        let identify = run_test(&BatteryIdentify, &provider).await;
        let health = run_test(&BatteryHealth, &provider).await;
        assert_eq!(identify.status, TestStatus::NotAvailable);
        assert_eq!(health.status, TestStatus::NotAvailable);
    }

    #[tokio::test]
    async fn every_outcome_carries_evidence_or_a_reason() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        for test in builtin_tests() {
            // The load test is covered separately with a shortened duration.
            if test.definition().exclusive {
                continue;
            }
            let outcome = run_test(test.as_ref(), &provider).await;
            assert!(
                !outcome.evidence.is_empty() || !outcome.notes.is_empty(),
                "{} produced neither evidence nor notes",
                outcome.test_id
            );
        }
    }

    #[tokio::test]
    async fn cpu_frequency_reports_a_policy_cap_without_warning() {
        let provider = MockProvider::new(MockProfile::ThrottlingLaptop);
        let outcome = run_test(&CpuFrequencyTest, &provider).await;
        assert_eq!(outcome.status, TestStatus::Pass);
        assert!(
            outcome.notes.iter().any(|note| note.contains("caps")),
            "{:?}",
            outcome.notes
        );
        assert!(
            outcome
                .measurements
                .iter()
                .any(|measurement| measurement.name == "current_mhz.cpu0")
        );
    }

    struct EccProvider {
        inner: MockProvider,
        counts: devicelab_hal::MemoryErrorCounts,
    }

    impl HardwareProvider for EccProvider {
        fn platform(&self) -> Platform {
            self.inner.platform()
        }

        fn system(&self) -> Result<devicelab_hal::SystemInfo, devicelab_hal::HalError> {
            self.inner.system()
        }

        fn cpu(&self) -> Result<devicelab_hal::CpuInfo, devicelab_hal::HalError> {
            self.inner.cpu()
        }

        fn memory(&self) -> Result<devicelab_hal::MemoryInfo, devicelab_hal::HalError> {
            self.inner.memory()
        }

        fn memory_errors(
            &self,
        ) -> Result<devicelab_hal::MemoryErrorCounts, devicelab_hal::HalError> {
            Ok(self.counts.clone())
        }
    }

    fn ecc(correctable: u64, uncorrectable: u64) -> EccProvider {
        EccProvider {
            inner: MockProvider::new(MockProfile::Desktop),
            counts: devicelab_hal::MemoryErrorCounts {
                correctable,
                uncorrectable,
                controllers: 1,
                source: "test".into(),
            },
        }
    }

    #[tokio::test]
    async fn memory_errors_distinguish_ce_from_ue() {
        let clean = run_test(&MemoryErrorsTest, &ecc(0, 0)).await;
        assert_eq!(clean.status, TestStatus::Pass);

        let correctable = run_test(&MemoryErrorsTest, &ecc(5, 0)).await;
        assert_eq!(correctable.status, TestStatus::Warning);
        assert!(
            correctable
                .notes
                .iter()
                .any(|note| note.contains("correctable"))
        );

        let uncorrectable = run_test(&MemoryErrorsTest, &ecc(0, 1)).await;
        assert_eq!(uncorrectable.status, TestStatus::Fail);

        let flood = run_test(&MemoryErrorsTest, &ecc(2_000, 0)).await;
        assert_eq!(flood.status, TestStatus::Fail);
    }

    #[tokio::test]
    async fn memory_errors_are_not_available_when_edac_is_missing() {
        let phone = MockProvider::new(MockProfile::WornPhone);
        let outcome = run_test(&MemoryErrorsTest, &phone).await;
        assert_eq!(outcome.status, TestStatus::NotAvailable);
        assert!(
            outcome
                .notes
                .iter()
                .any(|note| note.contains("coverage gap"))
        );
    }

    #[tokio::test]
    async fn thermal_load_skips_an_already_hot_device() {
        let provider = MockProvider::new(MockProfile::ThrottlingLaptop);
        let test = ThermalLoadTest { duration_ms: 50 };
        let outcome = run_test(&test, &provider).await;
        assert_eq!(outcome.status, TestStatus::Warning);
        assert!(
            outcome.notes.iter().any(|note| note.contains("skipped")),
            "{:?}",
            outcome.notes
        );
        let threads = outcome
            .measurements
            .iter()
            .find(|measurement| measurement.name == "load_threads")
            .unwrap();
        assert_eq!(threads.value, 0.0);
    }

    #[tokio::test]
    async fn thermal_load_runs_a_bounded_load_and_reports_its_limits() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let test = ThermalLoadTest { duration_ms: 120 };
        let outcome = run_test(&test, &provider).await;
        assert_eq!(outcome.status, TestStatus::Pass);
        let seconds = outcome
            .measurements
            .iter()
            .find(|measurement| measurement.name == "load_seconds")
            .unwrap();
        assert!(seconds.value > 0.0);
        assert!(outcome.notes.iter().any(|note| note.contains("smoke test")));
    }

    #[tokio::test]
    async fn a_physical_inspection_without_a_checklist_is_a_gap_not_a_pass() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let outcome = run_test(&PhysicalInspectionTest, &provider).await;
        assert_eq!(outcome.status, TestStatus::NotAvailable);
        assert!(
            outcome
                .notes
                .iter()
                .any(|note| note.contains("--inspection")),
            "{:?}",
            outcome.notes
        );
    }

    #[tokio::test]
    async fn an_intact_checklist_passes_and_names_its_source() {
        let checklist = PhysicalInspection::from_json(
            r#"{"inspected_by":"a technician","items":[
                 {"area":"enclosure","finding":"intact","note":"no marks"},
                 {"area":"screen","finding":"intact"},
                 {"area":"keyboard","finding":"minor_wear"}]}"#,
        )
        .expect("a valid checklist must parse");
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let outcome =
            run_test_with_inspection(&PhysicalInspectionTest, &provider, &checklist).await;
        assert_eq!(outcome.status, TestStatus::Pass);
        assert_eq!(outcome.confidence, 1.0);
        // Every measurement must name the operator as its source, never the software.
        for measurement in &outcome.measurements {
            assert_eq!(measurement.source, "operator-entered", "{measurement:?}");
        }
        assert!(
            outcome
                .notes
                .iter()
                .any(|note| note.contains("a technician")),
            "{:?}",
            outcome.notes
        );
        assert!(
            outcome
                .notes
                .iter()
                .any(|note| note.contains("not inspected")),
            "uninspected areas must be reported: {:?}",
            outcome.notes
        );
    }

    #[tokio::test]
    async fn liquid_evidence_fails_and_damage_warns() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let wet = PhysicalInspection::from_json(
            r#"{"items":[{"area":"liquid_indicators","finding":"liquid_evidence"}]}"#,
        )
        .expect("valid");
        let wet_outcome = run_test_with_inspection(&PhysicalInspectionTest, &provider, &wet).await;
        assert_eq!(wet_outcome.status, TestStatus::Fail);

        let damaged =
            PhysicalInspection::from_json(r#"{"items":[{"area":"hinges","finding":"damaged"}]}"#)
                .expect("valid");
        let damaged_outcome =
            run_test_with_inspection(&PhysicalInspectionTest, &provider, &damaged).await;
        assert_eq!(damaged_outcome.status, TestStatus::Warning);
    }

    #[tokio::test]
    async fn an_uncertain_finding_is_inconclusive_never_a_pass() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let unsure = PhysicalInspection::from_json(
            r#"{"items":[{"area":"keyboard","finding":"uncertain"}]}"#,
        )
        .expect("valid");
        let outcome = run_test_with_inspection(&PhysicalInspectionTest, &provider, &unsure).await;
        assert_eq!(outcome.status, TestStatus::Inconclusive);
    }

    #[tokio::test]
    async fn an_empty_checklist_reports_zero_coverage() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let none = PhysicalInspection::from_json(r#"{"items":[]}"#).expect("valid");
        let outcome = run_test_with_inspection(&PhysicalInspectionTest, &provider, &none).await;
        assert_eq!(outcome.status, TestStatus::NotAvailable);
        assert!(
            outcome.notes.iter().any(|note| note.contains("zero")),
            "{:?}",
            outcome.notes
        );
    }

    #[tokio::test]
    async fn malformed_checklists_are_refused_not_guessed() {
        assert!(PhysicalInspection::from_json(r#"{"items":[{"area":"enclosure"}]}"#).is_ok());
        assert!(matches!(
            PhysicalInspection::from_json(r#"{"items":[{"area":"chassis"}]}"#),
            Err(crate::InspectionError::UnknownArea(_))
        ));
        assert!(matches!(
            PhysicalInspection::from_json(r#"{"items":[{"area":"screen","finding":"good"}]}"#),
            Err(crate::InspectionError::UnknownFinding(_))
        ));
        assert!(matches!(
            PhysicalInspection::from_json(
                r#"{"items":[{"area":"ports","finding":"intact"},{"area":"ports","finding":"intact"}]}"#
            ),
            Err(crate::InspectionError::DuplicateArea(_))
        ));
        assert!(matches!(
            PhysicalInspection::from_json("not json"),
            Err(crate::InspectionError::NotAnObject)
        ));
    }

    #[test]
    fn the_area_vocabulary_is_closed_and_findings_order_by_severity() {
        // Declaration order is severity order; see the physical module tests.
        assert!(InspectionFinding::LiquidEvidence > InspectionFinding::Missing);
        assert!(InspectionFinding::Missing > InspectionFinding::Damaged);
        assert!(InspectionFinding::Damaged > InspectionFinding::Uncertain);
        assert!(InspectionFinding::Uncertain > InspectionFinding::Intact);
        // Not inspected must never outrank a real finding.
        assert!(InspectionFinding::Intact > InspectionFinding::NotInspected);
        for area in InspectionArea::ALL {
            assert!(!area.label_en().is_empty());
            assert!(!area.label_ar().is_empty());
        }
    }

    #[tokio::test]
    async fn storage_health_reads_the_smart_report() {
        let provider = MockProvider::new(MockProfile::HealthyLaptop);
        let outcome = run_test(&StorageHealth, &provider).await;
        assert_eq!(outcome.status, TestStatus::Pass);
        assert!(!outcome.evidence.is_empty());
    }
}
