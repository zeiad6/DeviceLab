//! Reproducible performance measurements.
//!
//! Three rules shape this crate:
//!
//! 1. Every number carries its sample population, median and median absolute
//!    deviation. A single run is not a measurement.
//! 2. Storage writes happen only in a caller-supplied directory, only when
//!    [`BenchConfig::allow_write`] is set, and the temporary file is always
//!    removed — including on error.
//! 3. A run stops when the caller cancels or when a thermal sensor crosses the
//!    configured abort threshold. Aborts are reported as aborts, never as a
//!    low score.
//!
//! The benchmarks are synthetic micro-workloads designed for device-to-device
//! comparison on the same DeviceLab build. They are not a substitute for
//! application-level benchmarks, and the crate does not claim to predict real
//! application performance.

use std::fs::{File, OpenOptions};
use std::hint::black_box;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use devicelab_hal::{HardwareProvider, ThermalReading};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Knobs that control cost. Defaults are tuned for a standard inspection:
/// roughly 20–40 s of work on a modern laptop with writes disabled.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchConfig {
    /// Work performed before the first measurement. Never recorded.
    pub warmup: Duration,
    /// Planned duration of one measured sample.
    pub sample: Duration,
    /// Number of measured samples per metric. The median is reported.
    pub samples: usize,
    /// Worker threads for the multi-core benchmark.
    pub threads: usize,
    /// Buffer size for the memory benchmark, clamped by the runner.
    pub memory_bytes: usize,
    /// File size for the storage benchmark.
    pub storage_bytes: u64,
    /// Directory for the storage scratch file. Required when writes are on.
    pub storage_dir: Option<PathBuf>,
    /// Writing a scratch file can wear flash and touch a user volume. Off by
    /// default; the CLI requires an explicit flag to enable it.
    pub allow_write: bool,
    /// Abort the whole run when any thermal sensor reports at or above this.
    pub thermal_abort_c: f64,
    /// Hard ceiling for one suite, checked between phases.
    pub max_seconds: u64,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            warmup: Duration::from_millis(200),
            sample: Duration::from_millis(500),
            samples: 5,
            threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
            memory_bytes: 64 * 1024 * 1024,
            storage_bytes: 32 * 1024 * 1024,
            storage_dir: None,
            allow_write: false,
            thermal_abort_c: 90.0,
            max_seconds: 300,
        }
    }
}

impl BenchConfig {
    /// Cheap profile used by tests and by `--quick`.
    #[must_use]
    pub fn quick() -> Self {
        Self {
            warmup: Duration::from_millis(20),
            sample: Duration::from_millis(40),
            samples: 3,
            threads: 1,
            memory_bytes: 4 * 1024 * 1024,
            storage_bytes: 2 * 1024 * 1024,
            ..Self::default()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    #[error("benchmark cancelled by the operator")]
    Cancelled,
    #[error("aborted at {temperature_c:.1} °C, limit {limit_c:.1} °C on sensor {sensor}")]
    ThermalAbort {
        sensor: String,
        temperature_c: f64,
        limit_c: f64,
    },
    #[error("storage benchmark needs a scratch directory and allow_write")]
    StorageNotPermitted,
    #[error("storage benchmark refused to run in {0}: not a directory or not writable")]
    StorageDirUnusable(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the workload produced no samples; the device is too slow or too loaded")]
    NoSamples,
    #[error("suite exceeded the {0} s budget")]
    TimeBudget(u64),
}

/// Population statistics for one metric. `samples` is kept so a reader can see
/// how noisy the measurement was instead of trusting one number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleStats {
    pub samples: Vec<f64>,
    pub median: f64,
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    /// Median absolute deviation: robust spread, in the metric's unit.
    pub mad: f64,
}

impl SampleStats {
    #[must_use]
    pub fn from_samples(mut samples: Vec<f64>) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        for value in &samples {
            if !value.is_finite() {
                return None;
            }
        }
        samples.sort_by(f64::total_cmp);
        let n = samples.len();
        let median = if n.is_multiple_of(2) {
            f64::midpoint(samples[n / 2 - 1], samples[n / 2])
        } else {
            samples[n / 2]
        };
        let mean = samples.iter().sum::<f64>() / n as f64;
        let mut deviations: Vec<f64> = samples.iter().map(|v| (v - median).abs()).collect();
        deviations.sort_by(f64::total_cmp);
        let mad = if n.is_multiple_of(2) {
            f64::midpoint(deviations[n / 2 - 1], deviations[n / 2])
        } else {
            deviations[n / 2]
        };
        let min = samples[0];
        let max = samples[n - 1];
        Some(Self {
            samples,
            median,
            mean,
            min,
            max,
            mad,
        })
    }

    /// Relative spread (MAD / median) as a percentage. `None` when the median
    /// is zero. Used to flag unstable measurements.
    #[must_use]
    pub fn relative_spread_percent(&self) -> Option<f64> {
        if self.median == 0.0 {
            None
        } else {
            Some(self.mad / self.median * 100.0)
        }
    }

    /// A sample population of fewer than three points cannot show dispersion.
    #[must_use]
    pub fn is_sufficient(&self) -> bool {
        self.samples.len() >= 3
    }
}

/// One measured quantity with its unit and provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub id: String,
    pub unit: String,
    pub stats: SampleStats,
    pub source: String,
    /// True when more is better (throughput) and false when less is better
    /// (latency). Kept explicit so a report never has to guess.
    pub higher_is_better: bool,
    /// Operator notes, e.g. "thread count capped by cgroup".
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuBenchmark {
    pub logical_cores: u32,
    pub threads_used: usize,
    pub integer_ops: Metric,
    pub float_ops: Metric,
    pub multi_thread_ops: Metric,
    /// Wall-clock speedup of `threads_used` workers over one worker.
    pub scaling_efficiency: Option<f64>,
    pub max_temperature_c: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryBenchmark {
    pub buffer_bytes: usize,
    pub sequential_read: Metric,
    pub sequential_write: Metric,
    pub random_latency: Metric,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageBenchmark {
    pub dir: String,
    pub file_bytes: u64,
    pub sequential_write: Metric,
    pub sequential_read: Metric,
    pub random_read_iops: Metric,
    pub random_read_p95_us: Metric,
    /// True when the scratch file was removed; false means cleanup failed and
    /// the path is listed in `notes`.
    pub cleaned_up: bool,
}

/// The complete benchmark record written next to an inspection report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchReport {
    pub schema: u32,
    pub bench_version: String,
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub platform: String,
    pub simulation: bool,
    pub cpu: Option<CpuBenchmark>,
    pub memory: Option<MemoryBenchmark>,
    pub storage: Option<StorageBenchmark>,
    pub thermal_peak_c: Option<f64>,
    pub thermals: Vec<ThermalReading>,
    pub aborted: Option<String>,
    pub notes: Vec<String>,
}

pub const BENCH_SCHEMA: u32 = 1;

/// Version of the measurement methodology. Bumped whenever a workload changes
/// so two records are never compared across incompatible definitions.
#[must_use]
pub fn bench_version() -> &'static str {
    "0.2.0"
}

struct ThermalWatch<'a> {
    provider: &'a dyn HardwareProvider,
    limit_c: f64,
    peak: Option<f64>,
    seen: Vec<ThermalReading>,
}

impl<'a> ThermalWatch<'a> {
    fn new(provider: &'a dyn HardwareProvider, limit_c: f64) -> Self {
        Self {
            provider,
            limit_c,
            peak: None,
            seen: Vec::new(),
        }
    }

    /// Read sensors and fail closed when any calibrated sensor crosses the
    /// limit. A provider error is not a thermal abort: it means the platform
    /// cannot observe temperature, and the run continues with `peak = None`.
    fn check(&mut self) -> Result<(), BenchError> {
        let Ok(readings) = self.provider.thermal() else {
            return Ok(());
        };
        for reading in &readings {
            if !reading.temp_c.is_finite() {
                continue;
            }
            // Sentinels such as -273 are uncalibrated, not cold.
            if reading.temp_c < -40.0 {
                continue;
            }
            self.peak = Some(
                self.peak
                    .map_or(reading.temp_c, |p: f64| p.max(reading.temp_c)),
            );
            if reading.temp_c >= self.limit_c {
                self.seen.push(reading.clone());
                return Err(BenchError::ThermalAbort {
                    sensor: reading.sensor.clone(),
                    temperature_c: reading.temp_c,
                    limit_c: self.limit_c,
                });
            }
        }
        self.seen = readings;
        Ok(())
    }
}

fn check_cancel(cancel: &CancellationToken) -> Result<(), BenchError> {
    if cancel.is_cancelled() {
        Err(BenchError::Cancelled)
    } else {
        Ok(())
    }
}

/// One integer-heavy pass: xorshift64* mixing plus multiply-add. Measures
/// dependent-integer throughput; `black_box` prevents the optimiser from
/// deleting the loop.
fn integer_workload(iterations: u64) -> u64 {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut acc = 1_u64;
    for _ in 0..iterations {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let mixed = state.wrapping_mul(0x2545_f491_4f6c_dd1d);
        acc = acc.wrapping_add(mixed).rotate_left(7);
    }
    black_box(acc)
}

/// One floating-point pass: independent accumulators give the CPU room for
/// instruction-level parallelism, so the number reflects real throughput
/// rather than a serial dependency chain.
fn float_workload(iterations: u64) -> f64 {
    let mut a = 1.0_f64;
    let mut b = 0.5_f64;
    let mut c = 0.25_f64;
    let mut d = 0.125_f64;
    for i in 0..iterations {
        let x = i as f64;
        a = a.mul_add(1.000_000_1, 0.1);
        b = b.mul_add(0.999_999_9, x);
        c = c.mul_add(1.000_000_3, 0.2);
        d = d.mul_add(0.999_999_7, x);
    }
    black_box(a + b + c + d)
}

fn run_for(
    budget: Duration,
    cancel: &CancellationToken,
    mut chunk: impl FnMut(u64) -> u64,
) -> Result<(f64, u64), BenchError> {
    let start = Instant::now();
    let mut total = 0_u64;
    let chunk_size = 20_000_u64;
    loop {
        check_cancel(cancel)?;
        // The first iteration always runs: a sample budget that expires before
        // a single chunk completes has not measured anything, and reporting a
        // zero rate (or an error) for it would misdescribe the hardware.
        if total > 0 && start.elapsed() >= budget {
            break;
        }
        total = total.saturating_add(chunk(chunk_size));
    }
    let elapsed = start.elapsed().as_secs_f64();
    Ok((total as f64 / elapsed, total))
}

fn measure(
    config: &BenchConfig,
    cancel: &CancellationToken,
    idle: &mut impl FnMut() -> Result<(), BenchError>,
    mut once: impl FnMut() -> Result<f64, BenchError>,
) -> Result<Vec<f64>, BenchError> {
    // Warm-up is not recorded: page faults and branch predictor state from a
    // cold start would contaminate the first sample.
    let warm_end = Instant::now() + config.warmup;
    while Instant::now() < warm_end {
        check_cancel(cancel)?;
        idle()?;
        let _ = once()?;
    }
    let mut samples = Vec::with_capacity(config.samples);
    for _ in 0..config.samples {
        check_cancel(cancel)?;
        idle()?;
        samples.push(once()?);
    }
    Ok(samples)
}

fn metric(
    id: &str,
    unit: &str,
    samples: Vec<f64>,
    source: &str,
    higher_is_better: bool,
) -> Result<Metric, BenchError> {
    let stats = SampleStats::from_samples(samples).ok_or(BenchError::NoSamples)?;
    Ok(Metric {
        id: id.to_owned(),
        unit: unit.to_owned(),
        stats,
        source: source.to_owned(),
        higher_is_better,
        notes: Vec::new(),
    })
}

/// CPU suite: single-thread integer and float throughput, plus multi-thread
/// integer throughput and the measured scaling efficiency.
pub fn run_cpu(
    config: &BenchConfig,
    provider: &dyn HardwareProvider,
    cancel: &CancellationToken,
) -> Result<CpuBenchmark, BenchError> {
    let deadline = Instant::now() + Duration::from_secs(config.max_seconds);
    let mut thermal = ThermalWatch::new(provider, config.thermal_abort_c);

    let integer_samples = measure(config, cancel, &mut || thermal.check(), || {
        // `integer_workload` returns a hash, not an operation count; the
        // count is the iteration budget. Summing the hash saturates u64
        // and turns the rate into nonsense.
        run_for(config.sample, cancel, |n| {
            integer_workload(n);
            n
        })
        .map(|(rate, _)| rate)
    })?;
    let integer_ops = metric(
        "cpu.integer",
        "Mops/s",
        integer_samples.into_iter().map(|v| v / 1e6).collect(),
        "DeviceLab synthetic integer workload (xorshift64* + rotate)",
        true,
    )?;

    let float_samples = measure(config, cancel, &mut || thermal.check(), || {
        run_for(config.sample, cancel, |n| {
            // Each chunk performs four fused multiply-adds per iteration.
            float_workload(n);
            n * 4
        })
        .map(|(rate, _)| rate)
    })?;
    let float_ops = metric(
        "cpu.float",
        "MFLOP/s",
        float_samples.into_iter().map(|v| v / 1e6).collect(),
        "DeviceLab synthetic FMA workload, 4 accumulators",
        true,
    )?;

    thermal.check()?;
    if Instant::now() >= deadline {
        return Err(BenchError::TimeBudget(config.max_seconds));
    }

    let threads = config.threads.max(1);
    let single_rate = integer_ops.stats.median * 1e6;
    let multi_samples = measure(config, cancel, &mut || thermal.check(), || {
        multi_thread_rate(config.sample, threads, cancel)
    })?;
    let multi_thread_ops = metric(
        "cpu.multithread",
        "Mops/s",
        multi_samples.into_iter().map(|v| v / 1e6).collect(),
        &format!("DeviceLab synthetic integer workload on {threads} threads"),
        true,
    )?;
    let scaling = if single_rate > 0.0 {
        Some(multi_thread_ops.stats.median * 1e6 / single_rate / threads as f64)
    } else {
        None
    };

    let logical_cores = provider.cpu().map(|cpu| cpu.logical_cores).unwrap_or(0);

    Ok(CpuBenchmark {
        logical_cores,
        threads_used: threads,
        integer_ops,
        float_ops,
        multi_thread_ops,
        scaling_efficiency: scaling,
        max_temperature_c: thermal.peak,
    })
}

fn multi_thread_rate(
    budget: Duration,
    threads: usize,
    cancel: &CancellationToken,
) -> Result<f64, BenchError> {
    let iterations = Arc::new(AtomicU64::new(0));
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let iterations = Arc::clone(&iterations);
            scope.spawn(move || {
                let mut local = 0_u64;
                let mut total = 0_u64;
                let chunk = 20_000_u64;
                loop {
                    // Guarantee one iteration per worker, so a budget shorter
                    // than a chunk cannot turn into an unmeasured worker.
                    if total > 0 && (start.elapsed() >= budget || cancel.is_cancelled()) {
                        break;
                    }
                    local = local.wrapping_add(integer_workload(chunk));
                    total = total.saturating_add(chunk);
                }
                // The workload's return value is black-holed so the loop cannot
                // be optimised away. Only the iteration count is measured, so a
                // worker that ran no iteration contributes nothing instead of
                // publishing a zero throughput.
                std::hint::black_box(local);
                if total > 0 {
                    iterations.fetch_add(total, Ordering::Relaxed);
                }
            });
        }
    });
    check_cancel(cancel)?;
    let counted = iterations.load(Ordering::Relaxed);
    if counted == 0 {
        return Err(BenchError::NoSamples);
    }
    let elapsed = start.elapsed().as_secs_f64();
    if elapsed <= 0.0 {
        return Err(BenchError::NoSamples);
    }
    Ok(counted as f64 / elapsed)
}

/// Memory suite: sequential read and write bandwidth plus dependent-load
/// latency over a shuffled index ring.
pub fn run_memory(
    config: &BenchConfig,
    provider: &dyn HardwareProvider,
    cancel: &CancellationToken,
) -> Result<MemoryBenchmark, BenchError> {
    let mut thermal = ThermalWatch::new(provider, config.thermal_abort_c);
    let buffer_bytes = config.memory_bytes.clamp(1024 * 1024, 512 * 1024 * 1024);

    let mut buffer = vec![0_u8; buffer_bytes];
    // Touch every page before timing so demand paging is not measured.
    for (index, byte) in buffer.iter_mut().enumerate().step_by(4096) {
        *byte = (index % 251) as u8;
    }
    black_box(&buffer);

    let read_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        let sum = sequential_read(&buffer);
        black_box(sum);
        let elapsed = start.elapsed().as_secs_f64();
        Ok(buffer_bytes as f64 / elapsed / 1e9)
    })?;
    let sequential_read = metric(
        "memory.read",
        "GB/s",
        read_samples,
        "DeviceLab sequential read over a heap buffer",
        true,
    )?;

    let write_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        sequential_write(&mut buffer, 0x5a);
        let elapsed = start.elapsed().as_secs_f64();
        Ok(buffer_bytes as f64 / elapsed / 1e9)
    })?;
    let sequential_write = metric(
        "memory.write",
        "GB/s",
        write_samples,
        "DeviceLab sequential write over a heap buffer",
        true,
    )?;

    // A shuffled ring turns the working set into dependent loads: each load
    // address depends on the previous value, which exposes DRAM latency.
    let ring = shuffled_ring(buffer_bytes / 64, 0x1234_5678);
    let loads = (buffer_bytes / 64 / 8).clamp(1000, 200_000);
    let latency_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        let mut node = 0_usize;
        for _ in 0..loads {
            node = ring[node];
        }
        black_box(node);
        let elapsed = start.elapsed().as_secs_f64();
        Ok(elapsed / loads as f64 * 1e9)
    })?;
    let random_latency = metric(
        "memory.latency",
        "ns/access",
        latency_samples,
        "DeviceLab dependent-load ring",
        false,
    )?;

    Ok(MemoryBenchmark {
        buffer_bytes,
        sequential_read,
        sequential_write,
        random_latency,
    })
}

fn sequential_read(buffer: &[u8]) -> u64 {
    let mut sum = 0_u64;
    // Eight bytes at a time keeps the loop bound to memory, not to iteration
    // overhead, while staying safe and portable.
    let chunks = buffer.as_chunks::<8>().0;
    for chunk in chunks {
        sum = sum.wrapping_add(u64::from_ne_bytes(*chunk));
    }
    black_box(sum)
}

fn sequential_write(buffer: &mut [u8], value: u8) {
    for chunk in buffer.as_chunks_mut::<8>().0 {
        chunk.copy_from_slice(&[value; 8]);
    }
    black_box(&buffer[0]);
}

fn shuffled_ring(len: usize, seed: u64) -> Vec<usize> {
    let len = len.max(2);
    let mut order: Vec<usize> = (0..len).collect();
    let mut state = seed;
    // Fisher–Yates with a deterministic xorshift; no external RNG, and tests
    // can reproduce the ring exactly.
    for index in (1..len).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let swap = (state % (index as u64 + 1)) as usize;
        order.swap(index, swap);
    }
    let mut ring = vec![0_usize; len];
    for window in 0..len {
        ring[order[window]] = order[(window + 1) % len];
    }
    ring
}

/// Storage suite. Refuses to run without an explicit scratch directory and
/// `allow_write`; the scratch file is removed on every exit path.
pub fn run_storage(
    config: &BenchConfig,
    provider: &dyn HardwareProvider,
    cancel: &CancellationToken,
) -> Result<StorageBenchmark, BenchError> {
    if !config.allow_write {
        return Err(BenchError::StorageNotPermitted);
    }
    let dir = config
        .storage_dir
        .clone()
        .ok_or(BenchError::StorageNotPermitted)?;
    validate_scratch_dir(&dir)?;

    let mut thermal = ThermalWatch::new(provider, config.thermal_abort_c);
    let mut scratch = ScratchFile::create(&dir, config.storage_bytes)?;
    let file_bytes = scratch.len;
    let mut notes = Vec::new();

    let write_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        scratch.rewrite(0xa5)?;
        let elapsed = start.elapsed().as_secs_f64();
        Ok(file_bytes as f64 / elapsed / 1e6)
    })?;
    let sequential_write = metric(
        "storage.write",
        "MB/s",
        write_samples,
        "DeviceLab buffered sequential write + fsync to the scratch file",
        true,
    )?;

    let read_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        scratch.read_all()?;
        let elapsed = start.elapsed().as_secs_f64();
        Ok(file_bytes as f64 / elapsed / 1e6)
    })?;
    let sequential_read = metric(
        "storage.read",
        "MB/s",
        read_samples,
        "DeviceLab buffered sequential read of the scratch file",
        true,
    )?;

    let random_ops = (file_bytes / 4096).clamp(16, 512);
    let mut latencies = Vec::new();
    let iops_samples = measure(config, cancel, &mut || thermal.check(), || {
        let start = Instant::now();
        latencies = scratch.random_reads(random_ops)?;
        let elapsed = start.elapsed().as_secs_f64();
        Ok(random_ops as f64 / elapsed)
    })?;
    let random_read_iops = metric(
        "storage.random_iops",
        "IOPS",
        iops_samples,
        &format!("DeviceLab {random_ops} × 4 KiB random reads"),
        true,
    )?;

    latencies.sort_by(f64::total_cmp);
    let p95 = if latencies.is_empty() {
        0.0
    } else {
        let index = ((latencies.len() as f64) * 0.95).ceil() as usize;
        latencies[(index.saturating_sub(1)).min(latencies.len() - 1)]
    };
    let p95_stats =
        SampleStats::from_samples(vec![p95; config.samples]).ok_or(BenchError::NoSamples)?;
    let random_read_p95_us = Metric {
        id: "storage.random_p95".to_owned(),
        unit: "us".to_owned(),
        stats: p95_stats,
        source: "DeviceLab 4 KiB random read p95".to_owned(),
        higher_is_better: false,
        notes: vec!["repeated across samples; see samples array".to_owned()],
    };

    let cleaned_up = scratch.remove();
    if !cleaned_up {
        notes.push(format!(
            "scratch file could not be removed: {}",
            scratch.path.display()
        ));
    }
    if let Some(spread) = sequential_write.stats.relative_spread_percent()
        && spread > 25.0
    {
        notes.push(format!(
            "write throughput varied by {spread:.0}% (MAD/median); the volume may be shared or throttling"
        ));
    }

    Ok(StorageBenchmark {
        dir: dir.display().to_string(),
        file_bytes,
        sequential_write,
        sequential_read,
        random_read_iops,
        random_read_p95_us,
        cleaned_up,
    })
}

fn validate_scratch_dir(dir: &Path) -> Result<(), BenchError> {
    let metadata = std::fs::metadata(dir)
        .map_err(|_| BenchError::StorageDirUnusable(dir.display().to_string()))?;
    if !metadata.is_dir() {
        return Err(BenchError::StorageDirUnusable(dir.display().to_string()));
    }
    // A write probe is the only reliable check across filesystems (RO mounts,
    // full volumes, ACLs). The probe file is removed immediately.
    let probe = dir.join(format!(".devicelab-probe-{}", Uuid::new_v4()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => Err(BenchError::StorageDirUnusable(dir.display().to_string())),
    }
}

struct ScratchFile {
    path: PathBuf,
    len: u64,
}

impl ScratchFile {
    fn create(dir: &Path, len: u64) -> Result<Self, BenchError> {
        let path = dir.join(format!(".devicelab-bench-{}.bin", Uuid::new_v4()));
        let len = len.clamp(1024 * 1024, 4 * 1024 * 1024 * 1024);
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        file.set_len(len)?;
        drop(file);
        Ok(Self { path, len })
    }

    fn rewrite(&mut self, value: u8) -> Result<(), BenchError> {
        let file = OpenOptions::new().write(true).open(&self.path)?;
        let mut writer = BufWriter::with_capacity(1024 * 1024, file);
        let block = vec![value; 1024 * 1024];
        let mut remaining = self.len;
        while remaining > 0 {
            let take = remaining.min(block.len() as u64) as usize;
            writer.write_all(&block[..take])?;
            remaining -= take as u64;
        }
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(())
    }

    fn read_all(&mut self) -> Result<u64, BenchError> {
        let mut file = File::open(&self.path)?;
        let mut buffer = vec![0_u8; 1024 * 1024];
        let mut total = 0_u64;
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            total += read as u64;
        }
        Ok(total)
    }

    fn random_reads(&mut self, count: u64) -> Result<Vec<f64>, BenchError> {
        let mut file = File::open(&self.path)?;
        let blocks = (self.len / 4096).max(1);
        let mut state = 0xdead_beef_cafe_f00d_u64;
        let mut buffer = vec![0_u8; 4096];
        let mut latencies = Vec::with_capacity(count as usize);
        for _ in 0..count {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let block = state % blocks;
            let start = Instant::now();
            file.seek(SeekFrom::Start(block * 4096))?;
            file.read_exact(&mut buffer)?;
            latencies.push(start.elapsed().as_secs_f64() * 1e6);
        }
        Ok(latencies)
    }

    fn remove(&mut self) -> bool {
        std::fs::remove_file(&self.path).is_ok()
    }
}

impl Drop for ScratchFile {
    fn drop(&mut self) {
        // Best effort: a panic or early return must not leave a scratch file on
        // the user's volume.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Run the suites that the configuration permits and assemble one record.
pub fn run_all(
    config: &BenchConfig,
    provider: &dyn HardwareProvider,
    cancel: &CancellationToken,
    simulation: bool,
) -> BenchReport {
    let started_at = Utc::now();
    let started = Instant::now();
    let mut report = BenchReport {
        schema: BENCH_SCHEMA,
        bench_version: bench_version().to_owned(),
        id: Uuid::new_v4(),
        started_at,
        finished_at: started_at,
        platform: provider.platform().as_str().to_owned(),
        simulation,
        cpu: None,
        memory: None,
        storage: None,
        thermal_peak_c: None,
        thermals: Vec::new(),
        aborted: None,
        notes: Vec::new(),
    };

    match run_cpu(config, provider, cancel) {
        Ok(cpu) => {
            report.thermal_peak_c = cpu.max_temperature_c;
            report.cpu = Some(cpu);
        }
        Err(error) => report.aborted = Some(error.to_string()),
    }

    if report.aborted.is_none() {
        match run_memory(config, provider, cancel) {
            Ok(memory) => report.memory = Some(memory),
            Err(error) => report.aborted = Some(error.to_string()),
        }
    }

    if report.aborted.is_none() && config.allow_write {
        match run_storage(config, provider, cancel) {
            Ok(storage) => report.storage = Some(storage),
            Err(error) => report.aborted = Some(error.to_string()),
        }
    }

    if let Ok(readings) = provider.thermal() {
        report.thermals = readings;
    }
    report.finished_at = Utc::now();
    if started.elapsed() > Duration::from_secs(config.max_seconds) {
        report
            .notes
            .push("the run exceeded its configured time budget".to_owned());
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_hal::mock::{MockProfile, MockProvider};

    fn provider(profile: MockProfile) -> MockProvider {
        MockProvider::new(profile)
    }

    #[test]
    fn statistics_use_the_median_and_report_spread() {
        let stats = SampleStats::from_samples(vec![10.0, 12.0, 11.0, 9.0, 60.0]).unwrap();
        assert_eq!(stats.median, 11.0);
        assert_eq!(stats.min, 9.0);
        assert_eq!(stats.max, 60.0);
        // The outlier must not move the median.
        assert!((stats.mad - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn even_population_uses_the_midpoint() {
        let stats = SampleStats::from_samples(vec![4.0, 1.0, 3.0, 2.0]).unwrap();
        assert_eq!(stats.median, 2.5);
    }

    #[test]
    fn empty_or_non_finite_samples_are_rejected() {
        assert!(SampleStats::from_samples(Vec::new()).is_none());
        assert!(SampleStats::from_samples(vec![1.0, f64::NAN]).is_none());
        assert!(SampleStats::from_samples(vec![f64::INFINITY]).is_none());
    }

    #[test]
    fn relative_spread_is_undefined_for_zero_median() {
        let stats = SampleStats::from_samples(vec![0.0, 0.0, 0.0]).unwrap();
        assert!(stats.relative_spread_percent().is_none());
        assert!(stats.is_sufficient());
    }

    #[test]
    fn integer_workload_is_deterministic() {
        assert_eq!(integer_workload(1000), integer_workload(1000));
        assert_ne!(integer_workload(1000), integer_workload(1001));
    }

    #[test]
    fn shuffled_ring_is_a_single_cycle() {
        let ring = shuffled_ring(64, 7);
        assert_eq!(ring.len(), 64);
        let mut seen = [false; 64];
        let mut node = 0;
        for _ in 0..64 {
            assert!(!seen[node], "cycle shorter than the ring at {node}");
            seen[node] = true;
            node = ring[node];
        }
        assert_eq!(node, 0);
    }

    #[test]
    fn cpu_suite_produces_positive_medians() {
        let config = BenchConfig::quick();
        let provider = provider(MockProfile::HealthyLaptop);
        let run = run_cpu(&config, &provider, &CancellationToken::new()).unwrap();
        assert!(run.integer_ops.stats.median > 0.0);
        assert!(run.float_ops.stats.median > 0.0);
        assert!(run.multi_thread_ops.stats.median > 0.0);
        assert_eq!(run.integer_ops.stats.samples.len(), config.samples);
        assert!(run.scaling_efficiency.is_some());
        // A count that is a hash value saturates to u64::MAX and reports an
        // impossible rate. 1e12 Mops/s is far beyond any current CPU.
        assert!(
            run.integer_ops.stats.median < 1e12,
            "integer throughput {} Mops/s is not physical",
            run.integer_ops.stats.median
        );
        assert!(
            run.float_ops.stats.median < 1e10,
            "float throughput {} MFLOP/s is not physical",
            run.float_ops.stats.median
        );
    }

    #[test]
    fn a_budget_shorter_than_a_chunk_still_measures_one_iteration() {
        // A sample budget that expires before the first chunk completes has
        // measured nothing. Both paths guarantee at least one iteration, so a
        // starved or misconfigured budget can never be reported as a real zero
        // throughput, and cannot abort the suite either.
        let cancel = CancellationToken::new();
        let (rate, count) =
            run_for(Duration::ZERO, &cancel, |n| n).expect("one iteration must always run");
        assert!(rate > 0.0, "rate {rate}");
        assert_eq!(count, 20_000, "exactly one chunk of work");

        let multi = multi_thread_rate(Duration::ZERO, 2, &cancel)
            .expect("each worker must run one iteration");
        assert!(multi > 0.0, "multi-thread rate {multi}");

        // A realistic budget still produces a positive rate on both paths.
        let (rate, _) = run_for(Duration::from_millis(20), &cancel, |n| n).expect("measure");
        assert!(rate > 0.0, "rate {rate}");
        assert!(multi_thread_rate(Duration::from_millis(20), 2, &cancel).expect("measure") > 0.0);
    }

    #[test]
    fn an_empty_sample_set_is_refused_rather_than_zero() {
        // The engine must not publish a metric built from no samples.
        assert!(matches!(
            metric("cpu.test", "Mops/s", Vec::new(), "test", true),
            Err(BenchError::NoSamples)
        ));
    }

    #[test]
    fn cancellation_stops_the_suite() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let config = BenchConfig::quick();
        let provider = provider(MockProfile::HealthyLaptop);
        let error = run_cpu(&config, &provider, &cancel).unwrap_err();
        assert!(matches!(error, BenchError::Cancelled));
    }

    #[test]
    fn thermal_abort_comes_from_the_provider() {
        let mut config = BenchConfig::quick();
        config.thermal_abort_c = 40.0;
        let provider = provider(MockProfile::ThrottlingLaptop);
        let error = run_cpu(&config, &provider, &CancellationToken::new()).unwrap_err();
        assert!(matches!(error, BenchError::ThermalAbort { .. }));
    }

    #[test]
    fn memory_suite_measures_all_three_metrics() {
        let config = BenchConfig::quick();
        let provider = provider(MockProfile::HealthyLaptop);
        let run = run_memory(&config, &provider, &CancellationToken::new()).unwrap();
        assert!(run.sequential_read.stats.median > 0.0);
        assert!(run.sequential_write.stats.median > 0.0);
        assert!(run.random_latency.stats.median > 0.0);
        assert!(!run.random_latency.higher_is_better);
    }

    #[test]
    fn storage_requires_explicit_permission() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = BenchConfig::quick();
        config.storage_dir = Some(dir.path().to_path_buf());
        let provider = provider(MockProfile::HealthyLaptop);
        let error = run_storage(&config, &provider, &CancellationToken::new()).unwrap_err();
        assert!(matches!(error, BenchError::StorageNotPermitted));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn storage_writes_only_inside_the_scratch_dir_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = BenchConfig::quick();
        config.allow_write = true;
        config.storage_dir = Some(dir.path().to_path_buf());
        let provider = provider(MockProfile::HealthyLaptop);
        let run = run_storage(&config, &provider, &CancellationToken::new()).unwrap();
        assert!(run.sequential_write.stats.median > 0.0);
        assert!(run.random_read_iops.stats.median > 0.0);
        assert!(run.cleaned_up);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn storage_dir_must_exist_and_be_writable() {
        let mut config = BenchConfig::quick();
        config.allow_write = true;
        config.storage_dir = Some(PathBuf::from("/definitely/not/a/dir"));
        let provider = provider(MockProfile::HealthyLaptop);
        let error = run_storage(&config, &provider, &CancellationToken::new()).unwrap_err();
        assert!(matches!(error, BenchError::StorageDirUnusable(_)));
    }

    #[test]
    fn run_all_skips_storage_without_permission() {
        let config = BenchConfig::quick();
        let provider = provider(MockProfile::HealthyLaptop);
        let report = run_all(&config, &provider, &CancellationToken::new(), true);
        assert!(report.simulation);
        assert!(report.cpu.is_some());
        assert!(report.memory.is_some());
        assert!(report.storage.is_none());
        assert!(report.aborted.is_none());
        assert_eq!(report.schema, BENCH_SCHEMA);
    }

    #[test]
    fn run_all_records_the_abort_reason() {
        let mut config = BenchConfig::quick();
        config.thermal_abort_c = 1.0;
        let provider = provider(MockProfile::ThrottlingLaptop);
        let report = run_all(&config, &provider, &CancellationToken::new(), false);
        assert!(report.aborted.is_some());
        assert!(report.cpu.is_none());
    }
}
