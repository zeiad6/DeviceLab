# Test methodology

This document states exactly how each verdict is produced, what threshold was
used, and where the measurement comes from. Thresholds are engineering
starting points, not calibrated medical-grade limits; they are expected to be
revised against reference hardware with recorded evidence.

## Status rules

- Only `PASS` means "executed and met the criterion".
- `FAIL` requires an executed test and a failed criterion.
- `WARNING` is an abnormal indicator that does not justify a failure claim.
- `NOT_AVAILABLE` is returned when the adapter cannot expose the data. It is a
  coverage gap, never a hardware fault.
- `NOT_TESTED` covers tests skipped by mode, cancellation or exclusion.
- `INCONCLUSIVE` means the test executed but the data was insufficient.

Every result carries evidence (inline payload with SHA-256), a capture time, a
source string and a confidence value in `0.0..=1.0`.

## Built-in tests (contract v1)

| ID | Component | Mode | Criterion | Confidence |
|---|---|---|---|---|
| `system.identity` | SYSTEM | Quick | identity readable; missing serial is a note, not a failure | 1.0 |
| `cpu.identify` | CPU | Quick | logical cores > 0 | 1.0 |
| `cpu.frequency` | CPU | Standard | clocks readable for at least one core; contradictory clock > policy max → WARNING; a firmware cap is a note, not a fault | 0.85 |
| `memory.identify` | RAM | Quick | total > 0; `< 4 GiB` → WARNING | 1.0 |
| `memory.errors` | RAM | Standard | no ECC counters → NOT_AVAILABLE; any uncorrectable or >1000 correctable → FAIL; any correctable → WARNING | 0.9 |
| `storage.identify` | STORAGE | Quick | at least one device; empty → NOT_AVAILABLE | 1.0 |
| `gpu.identify` | GPU | Quick | at least one GPU; empty → NOT_AVAILABLE | 1.0 |
| `display.identify` | DISPLAY | Quick | connected display; none → NOT_AVAILABLE | 1.0 |
| `battery.identify` | BATTERY | Quick | battery present; none → NOT_AVAILABLE | 1.0 |
| `network.identify` | NETWORK | Quick | at least one interface; empty → NOT_AVAILABLE | 1.0 |
| `audio.identify` | AUDIO | Quick | at least one device; empty → NOT_AVAILABLE | 1.0 |
| `thermal.baseline` | THERMAL | Standard | hottest sensor ≤ 85 °C; `> 95 °C` → FAIL, `> 85 °C` → WARNING | 0.9 |
| `thermal.load` | THERMAL | Extended | 3 s bounded load; peak ≥ 95 °C → FAIL; ≥ 85 °C or rise ≥ 25 °C → WARNING; skipped above 85 °C idle | 0.9 |
| `storage.health` | STORAGE | Standard | SMART health not FAIL, media errors = 0, wear < 80% | 0.9 |
| `battery.health` | BATTERY | Standard | health ratio ≥ 80% and cycles ≤ 800 | 0.9 / 0.55 |

`storage.health` in detail:

- SMART is requested through a dedicated HAL call. The Linux adapter runs the
  read-only `smartctl --json` query with a 1.5 s bound per device; fixture roots
  never execute external tools.
- No SMART counters exposed → `NOT_AVAILABLE` with the underlying reason (for
  example a denied device node) and an explicit note that this is a coverage
  gap, not proof of health.
- `FAIL`: SMART health string contains "FAIL", media errors > 0, or wear ≥ 90%.
- `WARNING`: wear ≥ 80%, unsafe shutdowns > 1000, or reallocated sectors > 0.

`cpu.frequency` in detail:

- Reads `scaling_cur_freq`, `scaling_min_freq`, `scaling_max_freq`,
  `cpuinfo_max_freq`, the governor and the driver for every online CPU.
- `NOT_AVAILABLE` when no `cpufreq` interface exists (common in virtual
  machines and many containers).
- A policy maximum below 90% of the hardware maximum is recorded as a note.
  It is a power/thermal policy, not proof of a fault, so it does not lower the
  score. The test warns only when a core reports a current clock above its own
  policy maximum, because then the data contradicts itself.

`memory.errors` in detail:

- Reads `/sys/devices/system/edac/mc/mc*/ce_count`, `ue_count` and their
  `noinfo` counterparts. Platforms without EDAC return `NOT_AVAILABLE`.
- `FAIL`: any uncorrectable error, or more than 1000 correctable errors.
- `WARNING`: any correctable error.
- Zero counters are only reported when EDAC actually exposed controllers.

`thermal.load` in detail:

- Runs only in Extended mode, one at a time (exclusive).
- Applies a bounded CPU load for 3 s on at most four threads, samples sensors
  every 200 ms, and stops early if any sensor reaches 92 °C.
- If the idle temperature is already ≥ 85 °C the load is skipped and the
  verdict is WARNING; at ≥ 95 °C it is FAIL. The device is not heated on
  purpose when it is already hot.
- `FAIL`: peak ≥ 95 °C. `WARNING`: peak ≥ 85 °C or a rise ≥ 25 °C.
- This is a smoke test, not a sustained stress test; the report says so.

`battery.health` in detail:

- No battery → `NOT_AVAILABLE`.
- Design or full-charge capacity missing → `INCONCLUSIVE` (confidence 0.5),
  with cycle count recorded if available.
- `FAIL`: health ratio < 60%.
- `WARNING`: health < 80% or cycles > 800.
- Confidence is 0.9 when design capacity is known, 0.55 otherwise.

## Modes and durations

- `Quick` runs the nine identification tests.
- `Standard` adds `thermal.baseline`, `storage.health`, `battery.health`,
  `cpu.frequency` and `memory.errors` (14 planned tests).
- `Extended` adds `thermal.load`, the only Extended-only test (15 planned).
  Coverage counts the tests a mode excludes, so Standard shows 14/15 = 93.3%
  on a machine where every Standard test executes, and Extended can reach 100%.

The per-test timeout is `max(estimated_ms × 5, 2_000 ms)`. The estimated
duration of a mode is the sum of the estimates of the tests that will actually
run on the current platform, not a fixed number.

## Parallelism and safety

- Non-exclusive tests run with `buffer_unordered(max_parallel)`.
- `thermal.load` is the only built-in exclusive test; it runs alone after the
  parallel wave so its load does not distort other measurements.
- A test that exceeds its budget becomes `INCONCLUSIVE` with
  `DL-E-TEST-001`; a timeout is not a hardware verdict.
- Before each exclusive test the thermal guard reads sensors. A reading above
  95 °C skips the test with `DL-E-THERM-001` and a safety note. Missing sensors
  cannot block a run.
- Cancellation at any await point produces `NOT_TESTED` with
  `DL-E-TEST-002`.
- All built-in tests are read-only with respect to storage and user data;
  `thermal.load` creates CPU load only and writes nothing.

## Scoring

Three outputs are reported independently:

1. **Health** — weighted mean of component scores. Each verdict maps to points:
   PASS 100, WARNING 55, INCONCLUSIVE 40, FAIL 0. A component's score is the
   points of its **weakest executed verdict**, so a passing identification test
   cannot dilute a failing health test. Components with no executed test
   receive no score and no weight.
2. **Coverage** — executed tests / known tests (including excluded and
   unsupported ones).
3. **Confidence** — mean confidence of executed tests × coverage.

Grade bands: ≥ 90 Excellent, ≥ 80 Good, ≥ 70 Acceptable, ≥ 60 Needs review,
< 60 High risk, no score = Not assessable.

When coverage is below 50% the assessment is additionally marked
`provisional: true`, and the grade text says so ("provisional: coverage below
50%"). The number is not altered — it still describes executed tests — but it
cannot be read as a full inspection of the device. HTML reports carry a banner
with the same statement.

Weights by device class (each table sums to 100):

| Component | Desktop | Laptop / Unknown | Phone | Tablet | Console |
|---|---|---|---|---|---|
| CPU | 20 | 15 | 15 | 15 | 20 |
| GPU | 20 | 15 | 10 | 10 | 25 |
| RAM | 10 | 10 | 10 | 10 | 10 |
| Storage | 20 | 15 | 15 | 15 | 20 |
| Battery | — | 15 | 25 | 20 | — |
| Display | 5 | 10 | 15 | 15 | 5 |
| Thermal | 15 | 10 | 5 | 5 | 15 |
| Network | 5 | 2.5 | 5 | 5 | 5 |
| Ports | 2.5 | 2.5 | — | — | — |
| Audio | 2.5 | 2.5 | — | 5 | — |
| Sensors | — | 2.5 | — | — | — |

A critical component failure (CPU, storage, thermal; battery on laptop, phone,
tablet or unknown) caps the overall score at 59 and lists the failing test ids
in `critical_failures`. A **warning** on one of those components caps the score
at 79 and lists the ids in `critical_warnings`: a device that throttles under
load is not "excellent" even when its arithmetic mean is high. Both caps are
visible in report notes; they never silently replace the component score.

## Intelligence rules (deterministic)

| Rule | Trigger | Severity |
|---|---|---|
| `RULE-BATTERY-001` | health ratio < 80% (< 60% high) | Medium / High |
| `RULE-STORAGE-001` | wear ≥ 80% (≥ 90% high) | Medium / High |
| `RULE-STORAGE-002` | media errors > 0 | High |
| `RULE-THERMAL-001` | idle sensor > 85 °C (95 °C high) | Medium / High |
| `RULE-TEST-001/002/003` | generic FAIL / WARNING / INCONCLUSIVE | High if critical, else Medium / Low |
| `RULE-EVIDENCE-001` | executed verdict without evidence | Medium |
| `RULE-COVERAGE-001` | < 50% of planned tests executed | Low |
| `RULE-COVERAGE-002` | critical component has no executed test | Medium |
| `RULE-COVERAGE-003` | critical component is NOT_AVAILABLE | Low |

Every finding names its rule, test ids, evidence ids and confidence. No rule
claims a specific defective part; wording stays a hypothesis with a
recommended next check.

## What is not yet measured

- Sustained CPU/GPU load, throttling curves and performance regression.
- RAM pattern/stress tests (planned for the boot environment).
- Storage read/write benchmarks and NVMe SMART via `smartctl`.
- Display pixel defects, touch, brightness uniformity.
- Audio loopback, camera, ports, sensors, GNSS/cellular.
- Battery discharge curve and power draw.

Absence of these tests is reflected in coverage, not hidden.

## Physical inspection is operator data, never software data

The `physical.inspection` test exists so a technician's checklist can ride
alongside the automated results. The separation is strict:

- Every measurement it produces carries `source = "operator-entered"`.
- It has no hardware provider access at all, so it cannot observe anything.
- Without `--inspection <file>` the test reports `NOT_AVAILABLE` with
  "no physical inspection was recorded" — it does not guess from hardware.
- An empty or fully uninspected checklist reports zero coverage, not a pass.
- Verdicts come only from recorded findings: `liquid_evidence` and `missing`
  fail, `damaged` warns, `intact` and `minor_wear` pass, and `uncertain`
  is inconclusive — never a pass.
- Areas absent from the checklist are reported as not inspected, never intact.
- Parsing is strict: an unknown area, a duplicate area, an unknown finding or
  non-object JSON is refused rather than dropped, so an operator typo cannot
  silently widen coverage.

The area and finding vocabularies are closed (`InspectionArea::ALL`, and the
seven findings) so a checklist written today still means the same thing years
from now, and a report can be audited against what a person actually recorded.
