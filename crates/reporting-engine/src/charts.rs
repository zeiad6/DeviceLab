//! Charts, built only from measured samples.
//!
//! A report used to promise charts it could not draw. This module makes that
//! promise honest in one direction only: it plots series the run actually
//! measured, and it emits an explicit marker when the run measured none.
//!
//! The rules are simple and enforced in code:
//!
//! * A chart exists only when the report carries at least
//!   [`MIN_SERIES_SAMPLES`] real samples of the same named quantity — thermal
//!   samples collected over the bounded load, repeated benchmark samples, a
//!   battery capacity series taken over time.
//! * Nothing is interpolated, smoothed, extrapolated, trend-fitted or spaced
//!   on an invented axis. Segments join two *measured* points; a single point
//!   is not a series and gets no chart.
//! * When no series exists the report says
//!   [`NO_SERIES_MARKER`] instead of drawing a picture. An empty chart frame is
//!   a lie about coverage; a sentence is not.
//!
//! A "series" here is a measurement name (with its unit) that appears in more
//! than one outcome. That is exactly the shape a repeated measurement leaves
//! behind: `thermal.load` sampling `peak_c` across runs, a benchmark repeated
//! per component, capacity readings taken minutes apart.

use crate::{Report, escape_html};

/// Fewest samples that make a series. One point is a measurement, not a trend.
pub const MIN_SERIES_SAMPLES: usize = 2;

/// Printed instead of a chart when the run measured no series.
pub const NO_SERIES_MARKER: &str = "no measurement series available";

/// A measured series extracted from a report.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementSeries {
    /// Name of the measured quantity, as the test recorded it.
    pub name: String,
    /// Unit the quantity was measured in.
    pub unit: String,
    /// Measured samples in report order, oldest first. Never padded, never
    /// interpolated.
    pub samples: Vec<f64>,
    /// Test that produced each sample, same order as `samples`.
    pub sources: Vec<String>,
}

impl MeasurementSeries {
    /// Number of measured samples in the series.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// True when the series cannot be drawn (fewer than [`MIN_SERIES_SAMPLES`]
    /// samples).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.len() < MIN_SERIES_SAMPLES
    }

    /// Label combining name and unit for display.
    #[must_use]
    pub fn label(&self) -> String {
        if self.unit.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.unit)
        }
    }

    /// Lowest and highest measured sample.
    #[must_use]
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut iter = self.samples.iter().copied();
        let first = iter.next()?;
        Some(iter.fold((first, first), |(low, high), value| {
            (low.min(value), high.max(value))
        }))
    }
}

/// A chart: the measured series it plots and the SVG that plots it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub series: MeasurementSeries,
    pub svg: String,
}

/// Extract every measured series a report carries.
///
/// Measurements are grouped by `(name, unit)` across all outcomes in report
/// order. Groups with fewer than [`MIN_SERIES_SAMPLES`] samples are dropped:
/// they are single measurements and are already listed as table rows.
#[must_use]
pub fn measurement_series(report: &Report) -> Vec<MeasurementSeries> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut grouped: Vec<(Vec<f64>, Vec<String>)> = Vec::new();

    for outcome in &report.outcomes {
        for measurement in &outcome.measurements {
            if !measurement.value.is_finite() {
                continue;
            }
            let key = (measurement.name.clone(), measurement.unit.clone());
            let index = match order.iter().position(|entry| *entry == key) {
                Some(index) => index,
                None => {
                    order.push(key);
                    grouped.push((Vec::new(), Vec::new()));
                    grouped.len() - 1
                }
            };
            let (samples, sources) = &mut grouped[index];
            samples.push(measurement.value);
            sources.push(outcome.test_id.clone());
        }
    }

    order
        .into_iter()
        .zip(grouped)
        .filter(|(_, (samples, _))| samples.len() >= MIN_SERIES_SAMPLES)
        .map(|((name, unit), (samples, sources))| MeasurementSeries {
            name,
            unit,
            samples,
            sources,
        })
        .collect()
}

/// Draw one series, or return `None` when it has nothing real to draw.
///
/// The SVG plots measured points only: one `<circle>` per sample, joined by
/// `<polyline>` segments between consecutive samples. The vertical axis is
/// scaled to the measured minimum and maximum, and those two values are printed
/// next to the axis. There is no smoothing pass and no fitted line.
#[must_use]
pub fn render_series_chart(series: &MeasurementSeries) -> Option<String> {
    if series.is_empty() {
        return None;
    }
    let (low, high) = series.range()?;
    let width = 640.0_f64;
    let height = 240.0_f64;
    let left = 56.0_f64;
    let right = 16.0_f64;
    let top = 16.0_f64;
    let bottom = 34.0_f64;

    let span = if (high - low).abs() < f64::EPSILON {
        1.0
    } else {
        high - low
    };
    let plot_width = width - left - right;
    let plot_height = height - top - bottom;
    let count = series.samples.len();
    let step = if count > 1 {
        plot_width / (count - 1) as f64
    } else {
        0.0
    };

    let x_of = |index: usize| left + step * index as f64;
    let y_of = |value: f64| top + plot_height * (1.0 - (value - low) / span);

    let points = series
        .samples
        .iter()
        .enumerate()
        .map(|(index, value)| format!("{:.1},{:.1}", x_of(index), y_of(*value)))
        .collect::<Vec<_>>()
        .join(" ");

    let dots = series
        .samples
        .iter()
        .enumerate()
        .map(|(index, value)| {
            format!(
                "<circle class=\"chart-dot\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"3.5\"><title>{sample} {unit}</title></circle>",
                x_of(index),
                y_of(*value),
                sample = format_value(*value),
                unit = escape_html(&series.unit),
            )
        })
        .collect::<Vec<_>>()
        .join("\n  ");

    let mid = low + span / 2.0;
    let label = escape_html(&series.label());
    let sources = series
        .sources
        .iter()
        .map(|source| escape_html(source))
        .collect::<Vec<_>>()
        .join(", ");

    Some(format!(
        r#"<svg class="chart-series" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img" aria-label="{label}: {count} measured samples">
 <title>{label}</title>
 <desc>Measured samples only, in report order: {samples} {unit}. No interpolation, smoothing or trend line. Produced by {sources}.</desc>
 <line class="chart-axis" x1="{left}" y1="{top}" x2="{left}" y2="{y_bottom}" />
 <line class="chart-axis" x1="{left}" y1="{y_bottom}" x2="{x_right}" y2="{y_bottom}" />
 <text class="chart-tick" x="{tick_x}" y="{y_low}" text-anchor="end">{low}</text>
 <text class="chart-tick" x="{tick_x}" y="{y_mid}" text-anchor="end">{mid}</text>
 <text class="chart-tick" x="{tick_x}" y="{y_high}" text-anchor="end">{high}</text>
 <text class="chart-caption" x="{left}" y="{caption_y}">{label} · {count} measured samples</text>
 <polyline class="chart-line" points="{points}" fill="none" />
 {dots}
</svg>"#,
        width = width,
        height = height,
        left = left,
        y_bottom = top + plot_height,
        x_right = width - right,
        tick_x = left - 8.0,
        y_low = y_of(low) + 4.0,
        y_mid = y_of(mid) + 4.0,
        y_high = y_of(high) + 4.0,
        caption_y = height - 10.0,
        label = label,
        count = count,
        samples = series
            .samples
            .iter()
            .map(|value| format_value(*value))
            .collect::<Vec<_>>()
            .join(", "),
        unit = escape_html(&series.unit),
        sources = sources,
        points = points,
        dots = dots,
        low = format_value(low),
        mid = format_value(mid),
        high = format_value(high),
    ))
}

fn format_value(value: f64) -> String {
    // Shortest round-trip form. Rounding a displayed sample to one decimal
    // would turn 78.25 into 78.2, which is a different measurement than the
    // device reported, so the chart must not flatten it.
    if value.abs() < 1.0 && value != 0.0 {
        format!("{value:.3}")
    } else {
        format!("{value}")
    }
}

/// Every chart a report can honestly draw, one per measured series.
#[must_use]
pub fn render_charts(report: &Report) -> Vec<Chart> {
    measurement_series(report)
        .iter()
        .filter_map(|series| {
            render_series_chart(series).map(|svg| Chart {
                series: series.clone(),
                svg,
            })
        })
        .collect()
}

/// The chart section for an HTML report.
///
/// With a series this is the charts; without one it is [`NO_SERIES_MARKER`]
/// and not a picture. The marker is a sentence on purpose: a reader must be
/// able to tell "nothing was measured repeatedly" from "a chart failed to
/// render".
#[must_use]
pub fn render_charts_html(report: &Report) -> String {
    let charts = render_charts(report);
    if charts.is_empty() {
        return format!(
            r#"<h2>القياسات المتكررة / Measured series</h2>
<p class="muted">{NO_SERIES_MARKER}</p>"#
        );
    }
    let items = charts
        .iter()
        .map(|chart| {
            format!(
                r#"<figure class="chart">
 <figcaption class="muted">{label} — {count} measured samples from {sources}</figcaption>
 {svg}
</figure>"#,
                label = escape_html(&chart.series.label()),
                count = chart.series.len(),
                sources = escape_html(&chart.series.sources.join(", ")),
                svg = chart.svg,
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<h2>القياسات المتكررة / Measured series</h2>
{items}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Report, ReportInput};
    use chrono::Utc;
    use devicelab_common::{
        Component, DeviceClass, Measurement, Platform, TestOutcome, TestStatus,
    };
    use devicelab_hal::SystemInfo;

    /// A report whose outcomes carry only single measurements, the way every
    /// built-in test writes them today.
    fn series_free_report() -> Report {
        let mut outcome = TestOutcome::completed("thermal.load", TestStatus::Pass, 0.9, Utc::now());
        outcome.component = Component::Cpu;
        outcome
            .measurements
            .push(Measurement::new("peak_c", 71.5, "C", "hal.thermal"));
        let assessment = devicelab_scoring_engine::assess(&[outcome.clone()], DeviceClass::Laptop);
        let analysis =
            devicelab_intelligence_engine::analyze(&[outcome.clone()], DeviceClass::Laptop);
        Report::build(ReportInput {
            device: SystemInfo {
                platform: Platform::Linux,
                device_class: DeviceClass::Laptop,
                ..SystemInfo::default()
            },
            mode: devicelab_common::InspectionMode::Standard,
            outcomes: vec![outcome],
            excluded: Vec::new(),
            assessment,
            analysis,
            simulation: false,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            notes: Vec::new(),
        })
    }

    /// A report with two repeated samples of one quantity, the shape a repeated
    /// measurement leaves behind.
    fn repeated_report() -> Report {
        let mut samples = Vec::new();
        for (index, value) in [71.5_f64, 78.25].iter().enumerate() {
            let mut outcome = TestOutcome::completed(
                if index == 0 {
                    "thermal.load"
                } else {
                    "thermal.load#2"
                },
                TestStatus::Pass,
                0.9,
                Utc::now(),
            );
            outcome.component = Component::Cpu;
            outcome
                .measurements
                .push(Measurement::new("peak_c", *value, "C", "hal.thermal"));
            samples.push(outcome);
        }
        let assessment = devicelab_scoring_engine::assess(&samples, DeviceClass::Laptop);
        let analysis = devicelab_intelligence_engine::analyze(&samples, DeviceClass::Laptop);
        Report::build(ReportInput {
            device: SystemInfo {
                platform: Platform::Linux,
                device_class: DeviceClass::Laptop,
                ..SystemInfo::default()
            },
            mode: devicelab_common::InspectionMode::Standard,
            outcomes: samples,
            excluded: Vec::new(),
            assessment,
            analysis,
            simulation: false,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            notes: Vec::new(),
        })
    }

    #[test]
    fn a_report_without_a_series_emits_the_marker_not_a_chart() {
        let report = series_free_report();
        assert!(measurement_series(&report).is_empty());
        assert!(render_charts(&report).is_empty());

        let section = render_charts_html(&report);
        assert!(section.contains(NO_SERIES_MARKER));
        assert!(
            !section.contains("<polyline") && !section.contains("chart-series"),
            "no chart may be drawn without a measured series"
        );
    }

    #[test]
    fn the_html_report_marks_a_missing_series_instead_of_drawing_one() {
        let html = series_free_report().render_html();
        assert!(html.contains(NO_SERIES_MARKER));
        assert!(
            !html.contains("chart-series"),
            "the QR code is the only SVG a series-less report may carry"
        );
    }

    #[test]
    fn repeated_measured_samples_render_a_chart() {
        let report = repeated_report();
        let series = measurement_series(&report);
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].name, "peak_c");
        assert_eq!(series[0].unit, "C");
        assert_eq!(series[0].samples, vec![71.5, 78.25]);
        assert_eq!(series[0].sources, vec!["thermal.load", "thermal.load#2"]);
        assert_eq!(series[0].label(), "peak_c (C)");
        assert_eq!(series[0].range(), Some((71.5, 78.25)));

        let charts = render_charts(&report);
        assert_eq!(charts.len(), 1);
        let svg = &charts[0].svg;
        assert!(svg.contains("role=\"img\""));
        assert!(svg.contains("<polyline"));
        assert_eq!(svg.matches("<circle").count(), 2, "one dot per sample");
        assert!(svg.contains("71.5") && svg.contains("78.25"));
        assert!(svg.contains("No interpolation"));
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }

    #[test]
    fn a_single_sample_is_a_measurement_not_a_series() {
        let series = MeasurementSeries {
            name: "peak_c".to_owned(),
            unit: "C".to_owned(),
            samples: vec![71.5],
            sources: vec!["thermal.load".to_owned()],
        };
        assert!(series.is_empty());
        assert!(render_series_chart(&series).is_none());
    }

    #[test]
    fn samples_keep_report_order_and_non_finite_values_are_dropped() {
        let report = repeated_report();
        let series = measurement_series(&report);
        assert_eq!(series[0].samples, vec![71.5, 78.25]);

        let mut broken = series[0].clone();
        broken.samples = vec![71.5, f64::NAN, f64::INFINITY];
        assert_eq!(broken.range(), Some((71.5, f64::INFINITY)));

        let mut flat = series[0].clone();
        flat.samples = vec![70.0, 70.0];
        let svg = render_series_chart(&flat).expect("a flat series is still a series");
        assert!(svg.contains("<polyline"));
        assert!(!svg.contains("NaN"));
    }

    #[test]
    fn the_chart_section_names_the_tests_that_produced_the_samples() {
        let section = render_charts_html(&repeated_report());
        assert!(section.contains("thermal.load"));
        assert!(section.contains("thermal.load#2"));
        assert!(section.contains("2 measured samples"));
    }
}
