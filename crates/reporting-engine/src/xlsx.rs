//! XLSX export.
//!
//! One workbook with five sheets: Summary, Components, Findings, Outcomes and
//! Excluded. The file is UTF-8 end to end, so both the English and Arabic text
//! of a finding are present; the fingerprint and evidence manifest are in the
//! Summary sheet so a spreadsheet can be checked against the sealed JSON.

use devicelab_common::TestStatus;
use rust_xlsxwriter::{
    Color, DocProperties, Format, FormatAlign, FormatBorder, Workbook, Worksheet,
};

use crate::{Report, ReportError};

const INK: u32 = 0x161616;
const MUTED: u32 = 0x666666;
const HEADER: u32 = 0x1F2933;
const CARD: u32 = 0xF2F2EE;
const PASS: u32 = 0x1A7F37;
const FAIL: u32 = 0xB3261E;
const WARN: u32 = 0x8A5A00;
const BLUE: u32 = 0x4A4A8A;

struct Formats {
    title: Format,
    subtitle: Format,
    section: Format,
    header: Format,
    label: Format,
    value: Format,
    pass: Format,
    fail: Format,
    warning: Format,
    neutral: Format,
    inconclusive: Format,
    score: Format,
    confidence: Format,
}

impl Formats {
    fn new() -> Self {
        let base = Format::new()
            .set_border(FormatBorder::Thin)
            .set_border_color(Color::RGB(0xD8D8D2));
        let header = Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(HEADER))
            .set_border(FormatBorder::Thin)
            .set_border_color(Color::RGB(0x3A4550))
            .set_align(FormatAlign::Left)
            .set_text_wrap();
        let status = |color: u32| {
            Format::new()
                .set_bold()
                .set_font_color(Color::RGB(color))
                .set_border(FormatBorder::Thin)
                .set_border_color(Color::RGB(0xD8D8D2))
        };
        Self {
            title: Format::new()
                .set_bold()
                .set_font_size(16)
                .set_font_color(Color::White)
                .set_background_color(Color::RGB(INK)),
            subtitle: Format::new().set_font_color(Color::RGB(MUTED)).set_italic(),
            section: Format::new()
                .set_bold()
                .set_font_size(11)
                .set_font_color(Color::RGB(INK))
                .set_background_color(Color::RGB(CARD)),
            header,
            label: Format::new().set_bold().set_font_color(Color::RGB(INK)),
            value: base.clone(),
            pass: status(PASS),
            fail: status(FAIL),
            warning: status(WARN),
            neutral: status(MUTED),
            inconclusive: status(BLUE),
            score: base.clone().set_num_format("0.0"),
            confidence: base.set_num_format("0.00"),
        }
    }

    fn status(&self, status: TestStatus) -> &Format {
        match status {
            TestStatus::Pass => &self.pass,
            TestStatus::Fail => &self.fail,
            TestStatus::Warning => &self.warning,
            TestStatus::Inconclusive => &self.inconclusive,
            TestStatus::NotAvailable | TestStatus::NotTested => &self.neutral,
        }
    }
}

fn sheet(
    workbook: &mut Workbook,
    name: &str,
    headers: &[&str],
    widths: &[f64],
    formats: &Formats,
) -> Result<(), ReportError> {
    let worksheet = workbook.add_worksheet();
    worksheet.set_name(name)?;
    for (column, (header, width)) in headers.iter().zip(widths).enumerate() {
        worksheet.write_string_with_format(0, column as u16, *header, &formats.header)?;
        worksheet.set_column_width(column as u16, *width)?;
    }
    worksheet.set_freeze_panes(1, 0)?;
    worksheet.set_row_height(0, 22.0)?;
    Ok(())
}

fn table_row(
    worksheet: &mut Worksheet,
    row: u32,
    values: &[String],
    formats: &Formats,
    status: Option<TestStatus>,
) -> Result<(), ReportError> {
    for (column, value) in values.iter().enumerate() {
        let format = if column == 1 {
            status.map_or(&formats.value, |status| formats.status(status))
        } else {
            &formats.value
        };
        worksheet.write_string_with_format(row, column as u16, value, format)?;
    }
    Ok(())
}

impl Report {
    /// Render the workbook. Every sheet is populated from real report data;
    /// nothing is a template placeholder.
    pub fn render_xlsx(&self) -> Result<Vec<u8>, ReportError> {
        let formats = Formats::new();
        let mut workbook = Workbook::new();
        workbook.set_properties(
            &DocProperties::new()
                .set_title("DeviceLab inspection report")
                .set_subject("Device inspection report")
                .set_author("ZeidexSoft")
                .set_company("ZeidexSoft")
                .set_keywords("DeviceLab, diagnostics, inspection")
                .set_category("Report"),
        );

        self.xlsx_summary(&mut workbook, &formats)?;
        self.xlsx_components(&mut workbook, &formats)?;
        self.xlsx_findings(&mut workbook, &formats)?;
        self.xlsx_outcomes(&mut workbook, &formats)?;
        self.xlsx_excluded(&mut workbook, &formats)?;

        workbook.save_to_buffer().map_err(ReportError::from)
    }

    fn xlsx_summary(&self, workbook: &mut Workbook, formats: &Formats) -> Result<(), ReportError> {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Summary")?;
        sheet.set_column_width(0, 26)?;
        sheet.set_column_width(1, 52)?;
        sheet.set_column_width(2, 22)?;
        sheet.set_column_width(3, 22)?;
        sheet.set_column_width(4, 18)?;
        sheet.set_column_width(5, 18)?;

        sheet.merge_range(
            0,
            0,
            0,
            5,
            "DeviceLab - technical inspection report",
            &formats.title,
        )?;
        sheet.set_row_height(0, 28.0)?;
        let subtitle = if self.simulation {
            "SIMULATION - deterministic simulator results, not physical hardware"
        } else {
            "Measured on physical hardware"
        };
        sheet.merge_range(1, 0, 1, 5, subtitle, &formats.subtitle)?;

        let identity = [
            ("Report ID", self.report_id.to_string()),
            ("Generated at", self.generated_at.to_rfc3339()),
            ("Tool version", self.tool_version.clone()),
            (
                "Schema / contract",
                format!("v{} / v{}", self.schema, devicelab_common::CONTRACT_VERSION),
            ),
            (
                "Device",
                format!(
                    "{} {}",
                    self.device.manufacturer.as_deref().unwrap_or("unreported"),
                    self.device.model.as_deref().unwrap_or("")
                )
                .trim()
                .to_owned(),
            ),
            (
                "Platform / mode",
                format!("{} / {}", self.platform.as_str(), self.mode.as_str()),
            ),
            (
                "OS / kernel",
                format!(
                    "{} / {}",
                    self.device.os,
                    self.device.kernel.as_deref().unwrap_or("-")
                ),
            ),
            (
                "Started / finished",
                format!(
                    "{} / {}",
                    self.started_at.to_rfc3339(),
                    self.finished_at.to_rfc3339()
                ),
            ),
        ];
        let mut row = 3u32;
        for (label, value) in &identity {
            sheet.write_string_with_format(row, 0, *label, &formats.label)?;
            sheet.merge_range(row, 1, row, 5, value, &formats.value)?;
            row += 1;
        }

        row += 1;
        sheet.merge_range(row, 0, row, 5, "Assessment", &formats.section)?;
        row += 1;
        let headers = [
            "Overall",
            "Grade",
            "Coverage",
            "Confidence",
            "Executed",
            "Planned",
        ];
        for (column, header) in headers.iter().enumerate() {
            sheet.write_string_with_format(row, column as u16, *header, &formats.header)?;
        }
        row += 1;
        let executed = self
            .outcomes
            .iter()
            .filter(|outcome| outcome.status.was_executed())
            .count() as f64;
        let planned = (self.outcomes.len() + self.excluded.len()) as f64;
        let values: [Option<f64>; 6] = [
            self.assessment.overall.map(f64::from),
            None,
            Some(f64::from(self.assessment.coverage) * 100.0),
            Some(f64::from(self.assessment.confidence)),
            Some(executed),
            Some(planned),
        ];
        for (column, value) in values.iter().enumerate() {
            if column == 1 {
                sheet.write_string_with_format(
                    row,
                    1,
                    &self.assessment.grade_en,
                    &formats.value,
                )?;
            } else if let Some(number) = value {
                let format = if column == 2 {
                    Format::new().set_num_format("0.0\"%\"")
                } else if column >= 3 {
                    formats.confidence.clone()
                } else {
                    formats.score.clone()
                };
                sheet.write_number_with_format(row, column as u16, *number, &format)?;
            } else {
                sheet.write_string_with_format(row, column as u16, "-", &formats.value)?;
            }
        }
        row += 2;

        sheet.merge_range(row, 0, row, 5, "Verdict counts", &formats.section)?;
        row += 1;
        let counts = [
            ("PASS", self.count(TestStatus::Pass)),
            ("FAIL", self.count(TestStatus::Fail)),
            ("WARNING", self.count(TestStatus::Warning)),
            ("INCONCLUSIVE", self.count(TestStatus::Inconclusive)),
            ("NOT TESTED", self.count(TestStatus::NotTested)),
            ("NOT AVAILABLE", self.count(TestStatus::NotAvailable)),
        ];
        for (column, (label, count)) in counts.iter().enumerate() {
            sheet.write_string_with_format(row, column as u16, *label, &formats.header)?;
            sheet.write_number_with_format(
                row + 1,
                column as u16,
                *count as f64,
                &formats.value,
            )?;
        }
        row += 3;

        sheet.merge_range(row, 0, row, 5, "Verification", &formats.section)?;
        row += 1;
        for (label, value) in [
            ("Fingerprint (SHA-256)", self.fingerprint.clone()),
            ("Evidence manifest", self.evidence_manifest_hash.clone()),
            ("Chain valid", self.evidence_chain.valid.to_string()),
            ("QR payload", self.verification_payload()),
        ] {
            sheet.write_string_with_format(row, 0, label, &formats.label)?;
            sheet.merge_range(row, 1, row, 5, &value, &formats.value)?;
            row += 1;
        }

        if !self.notes.is_empty() {
            row += 1;
            sheet.merge_range(row, 0, row, 5, "Notes", &formats.section)?;
            row += 1;
            for note in &self.notes {
                sheet.merge_range(row, 0, row, 5, note, &formats.value)?;
                row += 1;
            }
        }
        Ok(())
    }

    fn xlsx_components(
        &self,
        workbook: &mut Workbook,
        formats: &Formats,
    ) -> Result<(), ReportError> {
        let headers = [
            "Component",
            "Status",
            "Score",
            "Executed",
            "Passed",
            "Warnings",
            "Failed",
            "Inconclusive",
            "Not available",
            "Not tested",
            "Confidence",
        ];
        let widths = [
            20.0, 16.0, 10.0, 10.0, 10.0, 11.0, 9.0, 13.0, 14.0, 12.0, 12.0,
        ];
        sheet(workbook, "Components", &headers, &widths, formats)?;
        let sheet = workbook.worksheet_from_index(1)?;
        let mut row = 1u32;
        for score in &self.assessment.components {
            let values = [
                score.component.as_str().to_owned(),
                score.status.as_str().to_owned(),
                String::new(),
                score.executed.to_string(),
                score.passed.to_string(),
                score.warnings.to_string(),
                score.failed.to_string(),
                score.inconclusive.to_string(),
                score.not_available.to_string(),
                score.not_tested.to_string(),
                String::new(),
            ];
            table_row(sheet, row, &values, formats, None)?;
            if let Some(value) = score.score {
                sheet.write_number_with_format(row, 2, value, &formats.score)?;
            } else {
                sheet.write_string_with_format(row, 2, "-", &formats.value)?;
            }
            sheet.write_number_with_format(
                row,
                10,
                f64::from(score.confidence),
                &formats.confidence,
            )?;
            row += 1;
        }
        sheet.autofilter(0, 0, row.saturating_sub(1), 10)?;
        Ok(())
    }

    fn xlsx_findings(&self, workbook: &mut Workbook, formats: &Formats) -> Result<(), ReportError> {
        let headers = [
            "Rule",
            "Component",
            "Severity",
            "Confidence",
            "Title (EN)",
            "Title (AR)",
            "Detail (EN)",
            "Detail (AR)",
            "Recommendations (EN)",
            "Recommendations (AR)",
            "Tests",
        ];
        let widths = [
            26.0, 14.0, 10.0, 11.0, 42.0, 42.0, 70.0, 70.0, 55.0, 55.0, 30.0,
        ];
        sheet(workbook, "Findings", &headers, &widths, formats)?;
        let sheet = workbook.worksheet_from_index(2)?;
        let wrap = Format::new().set_text_wrap().set_border(FormatBorder::Thin);
        let mut row = 1u32;
        for finding in &self.analysis.findings {
            let values = [
                finding.rule_id.clone(),
                finding.component.as_str().to_owned(),
                finding.severity.as_str().to_owned(),
                String::new(),
                finding.title_en.clone(),
                finding.title_ar.clone(),
                finding.detail_en.clone(),
                finding.detail_ar.clone(),
                finding.recommendations_en.join("\n"),
                finding.recommendations_ar.join("\n"),
                finding.test_ids.join(", "),
            ];
            table_row(sheet, row, &values, formats, None)?;
            for column in [4, 5, 6, 7, 8, 9] {
                sheet.write_string_with_format(row, column, &values[column as usize], &wrap)?;
            }
            sheet.write_number_with_format(
                row,
                3,
                f64::from(finding.confidence),
                &formats.confidence,
            )?;
            row += 1;
        }
        sheet.autofilter(0, 0, row.saturating_sub(1), 10)?;
        Ok(())
    }

    fn xlsx_outcomes(&self, workbook: &mut Workbook, formats: &Formats) -> Result<(), ReportError> {
        let headers = [
            "Test",
            "Status",
            "Component",
            "Confidence",
            "Duration (ms)",
            "Measurements",
            "Evidence",
            "Notes",
        ];
        let widths = [34.0, 16.0, 16.0, 11.0, 13.0, 55.0, 10.0, 55.0];
        sheet(workbook, "Outcomes", &headers, &widths, formats)?;
        let sheet = workbook.worksheet_from_index(3)?;
        let mut row = 1u32;
        for outcome in &self.outcomes {
            let measurements = outcome
                .measurements
                .iter()
                .map(|item| format!("{} = {} {}", item.name, item.value, item.unit))
                .collect::<Vec<_>>()
                .join("; ");
            let values = [
                outcome.test_id.clone(),
                outcome.status.as_str().to_owned(),
                outcome.component.as_str().to_owned(),
                String::new(),
                outcome.duration_ms.to_string(),
                measurements,
                outcome.evidence.len().to_string(),
                outcome.notes.join("; "),
            ];
            table_row(sheet, row, &values, formats, Some(outcome.status))?;
            sheet.write_number_with_format(
                row,
                3,
                f64::from(outcome.confidence),
                &formats.confidence,
            )?;
            row += 1;
        }
        sheet.autofilter(0, 0, row.saturating_sub(1), 7)?;
        Ok(())
    }

    fn xlsx_excluded(&self, workbook: &mut Workbook, formats: &Formats) -> Result<(), ReportError> {
        let headers = ["Test", "Reason"];
        let widths = [40.0, 90.0];
        sheet(workbook, "Excluded", &headers, &widths, formats)?;
        let sheet = workbook.worksheet_from_index(4)?;
        let wrap = Format::new().set_text_wrap().set_border(FormatBorder::Thin);
        let mut row = 1u32;
        for item in &self.excluded {
            sheet.write_string_with_format(row, 0, &item.test_id, &formats.value)?;
            sheet.write_string_with_format(row, 1, &item.reason, &wrap)?;
            row += 1;
        }
        sheet.autofilter(0, 0, row.saturating_sub(1), 1)?;
        Ok(())
    }
}
