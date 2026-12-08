//! Native PDF rendering with printpdf's built-in Type 1 fonts.
//!
//! The built-in fonts are WinAnsi-encoded, so this renderer writes the English
//! edition of a report: bilingual fields use their English variant and
//! characters outside WinAnsi are replaced. The bilingual, fully shaped edition
//! is produced by [`crate::Report::render_pdf_chromium`] from the same HTML
//! document; the CLI prefers it whenever Chromium is installed.
//!
//! Layout is millimetre based, top-down, on A4. Tables repeat their header
//! after a page break and the footer carries the report fingerprint prefix, so
//! a printed page can always be traced back to the sealed JSON.

use devicelab_common::{RiskLevel, TestStatus};
use printpdf::{
    BuiltinFont, Color, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions,
    Point, Pt, Rect, Rgb, TextItem,
};
use qrcode::QrCode;

use crate::{Report, ReportError};

const PAGE_W: f32 = 210.0;
const PAGE_H: f32 = 297.0;
const MARGIN: f32 = 16.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;
const CONTENT_BOTTOM: f32 = 280.0;

type Rgba = (f32, f32, f32);

const INK: Rgba = (0.086, 0.086, 0.086);
const MUTED: Rgba = (0.420, 0.420, 0.420);
const CARD: Rgba = (0.965, 0.965, 0.957);
const BORDER: Rgba = (0.878, 0.878, 0.855);
const WHITE: Rgba = (1.0, 1.0, 1.0);
const HEADER_BG: Rgba = (0.086, 0.086, 0.086);
const PASS: Rgba = (0.102, 0.498, 0.216);
const FAIL: Rgba = (0.702, 0.149, 0.118);
const WARN: Rgba = (0.541, 0.353, 0.0);
const NA: Rgba = (0.373, 0.388, 0.408);
const INCONCLUSIVE: Rgba = (0.290, 0.290, 0.541);
const AMBER_BG: Rgba = (1.0, 0.953, 0.804);
const BLUE_BG: Rgba = (0.933, 0.949, 1.0);

fn color(rgb: Rgba) -> Color {
    Color::Rgb(Rgb {
        r: rgb.0,
        g: rgb.1,
        b: rgb.2,
        icc_profile: None,
    })
}

fn status_rgb(status: TestStatus) -> Rgba {
    match status {
        TestStatus::Pass => PASS,
        TestStatus::Fail => FAIL,
        TestStatus::Warning => WARN,
        TestStatus::NotAvailable | TestStatus::NotTested => NA,
        TestStatus::Inconclusive => INCONCLUSIVE,
    }
}

fn severity_rgb(severity: RiskLevel) -> Rgba {
    match severity {
        RiskLevel::High => FAIL,
        RiskLevel::Medium => WARN,
        RiskLevel::Low => INCONCLUSIVE,
        RiskLevel::Safe => PASS,
    }
}

/// Replace characters the built-in WinAnsi fonts cannot encode.
///
/// Everything printable in cp1252 is kept, the typographic punctuation that
/// commonly arrives from product copy is folded onto its cp1252 byte, and any
/// other script becomes `?`. Call sites use English fields, so this is the last
/// line of defence rather than the normal path.
#[must_use]
pub fn pdf_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\t' | '\n' | '\r' => out.push(' '),
            '\u{20AC}' => out.push('\u{80}'),
            '\u{201A}' => out.push('\u{82}'),
            '\u{0192}' => out.push('\u{83}'),
            '\u{201E}' => out.push('\u{84}'),
            '\u{2026}' => out.push('\u{85}'),
            '\u{2020}' => out.push('\u{86}'),
            '\u{2021}' => out.push('\u{87}'),
            '\u{02C6}' => out.push('\u{88}'),
            '\u{2030}' => out.push('\u{89}'),
            '\u{0160}' => out.push('\u{8A}'),
            '\u{2039}' => out.push('\u{8B}'),
            '\u{0152}' => out.push('\u{8C}'),
            '\u{017D}' => out.push('\u{8E}'),
            '\u{2018}' => out.push('\u{91}'),
            '\u{2019}' => out.push('\u{92}'),
            '\u{201C}' => out.push('\u{93}'),
            '\u{201D}' => out.push('\u{94}'),
            '\u{2022}' => out.push('\u{95}'),
            '\u{2013}' => out.push('\u{96}'),
            '\u{2014}' => out.push('\u{97}'),
            '\u{02DC}' => out.push('\u{98}'),
            '\u{2122}' => out.push('\u{99}'),
            '\u{0161}' => out.push('\u{9A}'),
            '\u{203A}' => out.push('\u{9B}'),
            '\u{0153}' => out.push('\u{9C}'),
            '\u{017E}' => out.push('\u{9E}'),
            '\u{0178}' => out.push('\u{9F}'),
            ' '..='~' => out.push(character),
            '\u{A0}'..='\u{FF}' => out.push(character),
            _ => out.push('?'),
        }
    }
    out
}

/// Estimated advance width of one character in millimetres.
fn char_width(character: char, size_pt: f32, bold: bool) -> f32 {
    let factor = match character {
        'i' | 'l' | 'j' | 't' | 'f' | 'r' | '.' | ',' | '\'' | ':' | ';' | '!' | '|' | '('
        | ')' | '[' | ']' => 0.30,
        'm' | 'w' | 'M' | 'W' => 0.86,
        ' ' => 0.30,
        'A'..='Z' => 0.67,
        '0'..='9' => 0.56,
        _ => 0.53,
    };
    factor * size_pt * 0.352_8 * if bold { 1.04 } else { 1.0 }
}

fn text_width(text: &str, size_pt: f32, bold: bool) -> f32 {
    text.chars()
        .map(|character| char_width(character, size_pt, bold))
        .sum()
}

fn truncate(text: &str, max_width: f32, size_pt: f32, bold: bool) -> String {
    if text_width(text, size_pt, bold) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "...";
    let budget = (max_width - text_width(ellipsis, size_pt, bold)).max(0.0);
    let mut out = String::new();
    let mut used = 0.0;
    for character in text.chars() {
        let width = char_width(character, size_pt, bold);
        if used + width > budget {
            break;
        }
        out.push(character);
        used += width;
    }
    out.push_str(ellipsis);
    out
}

fn wrap(text: &str, max_width: f32, size_pt: f32, bold: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0.0;
    for word in text.split_whitespace() {
        let width = text_width(word, size_pt, bold);
        let space = if line.is_empty() {
            0.0
        } else {
            char_width(' ', size_pt, bold)
        };
        if used + space + width > max_width && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            used = 0.0;
        }
        if width > max_width {
            // A single long token (a hash, a path) is hard-split instead of
            // overflowing the margin.
            let mut chunk = String::new();
            let mut chunk_width = 0.0;
            for character in word.chars() {
                let advance = char_width(character, size_pt, bold);
                if chunk_width + advance > max_width && !chunk.is_empty() {
                    if !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                    }
                    lines.push(std::mem::take(&mut chunk));
                    chunk_width = 0.0;
                }
                chunk.push(character);
                chunk_width += advance;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            line = chunk;
            used = chunk_width;
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
            used += space;
        }
        line.push_str(word);
        used += width;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Low-level page writer: rectangles, text, paragraph flow and page breaks.
struct Writer {
    pages: Vec<Vec<Op>>,
    ops: Vec<Op>,
    cursor: f32,
    page_number: usize,
}

/// Font size, weight and colour for one block of text.
#[derive(Clone, Copy)]
struct TextStyle {
    size: f32,
    bold: bool,
    rgb: Rgba,
}

impl TextStyle {
    const fn new(size: f32, bold: bool, rgb: Rgba) -> Self {
        Self { size, bold, rgb }
    }
}

impl Writer {
    fn new() -> Self {
        Self {
            pages: Vec::new(),
            ops: Vec::new(),
            cursor: MARGIN,
            page_number: 1,
        }
    }

    fn rect(&mut self, x: f32, top: f32, width: f32, height: f32, rgb: Rgba) {
        let rect = Rect {
            x: Pt::from(Mm(x)),
            y: Pt::from(Mm(PAGE_H - top)),
            width: Pt::from(Mm(width)),
            height: Pt::from(Mm(height)),
            mode: Some(PaintMode::Fill),
            winding_order: None,
        };
        self.ops.push(Op::SetFillColor { col: color(rgb) });
        self.ops.push(Op::DrawRectangle { rectangle: rect });
    }

    fn text(&mut self, x: f32, top: f32, value: &str, size: f32, bold: bool, rgb: Rgba) {
        let font = if bold {
            BuiltinFont::HelveticaBold
        } else {
            BuiltinFont::Helvetica
        };
        let baseline = top + size * 0.352_8 * 0.78;
        self.ops.push(Op::StartTextSection);
        self.ops.push(Op::SetFont {
            font: PdfFontHandle::Builtin(font),
            size: Pt(size),
        });
        self.ops.push(Op::SetFillColor { col: color(rgb) });
        self.ops.push(Op::SetTextCursor {
            pos: Point::new(Mm(x), Mm(PAGE_H - baseline)),
        });
        self.ops.push(Op::ShowText {
            items: vec![TextItem::Text(pdf_safe(value))],
        });
        self.ops.push(Op::EndTextSection);
    }

    fn text_right(&mut self, right: f32, top: f32, value: &str, size: f32, bold: bool, rgb: Rgba) {
        let width = text_width(value, size, bold);
        self.text((right - width).max(MARGIN), top, value, size, bold, rgb);
    }

    fn needs_break(&self, height: f32) -> bool {
        self.cursor + height > CONTENT_BOTTOM
    }

    fn page_break(&mut self) {
        self.pages.push(std::mem::take(&mut self.ops));
        self.page_number += 1;
        self.cursor = 24.0;
        self.text(
            MARGIN,
            12.0,
            "DeviceLab - Technical inspection report (continued)",
            8.0,
            false,
            MUTED,
        );
    }

    fn ensure(&mut self, height: f32) {
        if self.needs_break(height) {
            self.page_break();
        }
    }

    /// Draw a paragraph, breaking pages between lines when necessary.
    /// Returns the height consumed on the current page.
    fn paragraph(
        &mut self,
        x: f32,
        text: &str,
        style: TextStyle,
        max_width: f32,
        leading: f32,
    ) -> f32 {
        let mut consumed = 0.0;
        for line in wrap(text, max_width, style.size, style.bold) {
            if self.needs_break(leading) {
                self.page_break();
                consumed = 0.0;
            }
            self.text(x, self.cursor, &line, style.size, style.bold, style.rgb);
            self.cursor += leading;
            consumed += leading;
        }
        consumed
    }

    fn heading(&mut self, number: &str, title: &str) {
        self.ensure(14.0);
        self.rect(MARGIN, self.cursor + 1.0, 2.6, 2.6, INK);
        self.text(
            MARGIN + 5.0,
            self.cursor,
            &format!("{number}  {title}"),
            11.0,
            true,
            INK,
        );
        self.cursor += 8.0;
    }

    fn qr(&mut self, x: f32, top: f32, size_mm: f32, payload: &str) {
        let Ok(code) = QrCode::new(payload.as_bytes()) else {
            return;
        };
        let n = code.width();
        let colors = code.to_colors();
        let module = size_mm / n as f32;
        for row in 0..n {
            let mut run_start: Option<usize> = None;
            for column in 0..=n {
                let dark = column < n && colors[row * n + column] == qrcode::Color::Dark;
                match (dark, run_start) {
                    (true, None) => run_start = Some(column),
                    (false, Some(start)) => {
                        self.rect(
                            x + start as f32 * module,
                            top + row as f32 * module,
                            (column - start) as f32 * module,
                            module,
                            INK,
                        );
                        run_start = None;
                    }
                    _ => {}
                }
            }
        }
    }

    fn into_pages(mut self) -> Vec<Vec<Op>> {
        if !self.ops.is_empty() {
            self.pages.push(self.ops);
        }
        self.pages
    }
}

/// Append a footer to every page: contract, tool version, page number and the
/// short fingerprint, so a printed page can be matched to the sealed file.
fn add_footers(pages: &mut [Vec<Op>], report: &Report) {
    let total = pages.len();
    let short: String = report.fingerprint.chars().take(16).collect();
    for (index, ops) in pages.iter_mut().enumerate() {
        let top = PAGE_H - 14.0;
        let line = Rect {
            x: Pt::from(Mm(MARGIN)),
            y: Pt::from(Mm(PAGE_H - top)),
            width: Pt::from(Mm(CONTENT_W)),
            height: Pt::from(Mm(0.25)),
            mode: Some(PaintMode::Fill),
            winding_order: None,
        };
        ops.push(Op::SetFillColor { col: color(BORDER) });
        ops.push(Op::DrawRectangle { rectangle: line });
        let left = format!(
            "DeviceLab {} - report {} - sha256 {}",
            report.tool_version, report.report_id, short
        );
        let right = format!("page {} of {}", index + 1, total);
        let font = BuiltinFont::Helvetica;
        for (x, value) in [
            (MARGIN, left),
            (PAGE_W - MARGIN - text_width(&right, 6.8, false), right),
        ] {
            ops.push(Op::StartTextSection);
            ops.push(Op::SetFont {
                font: PdfFontHandle::Builtin(font),
                size: Pt(6.8),
            });
            ops.push(Op::SetFillColor { col: color(MUTED) });
            ops.push(Op::SetTextCursor {
                pos: Point::new(Mm(x), Mm(PAGE_H - (top + 4.0))),
            });
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(pdf_safe(&value))],
            });
            ops.push(Op::EndTextSection);
        }
    }
}

impl Report {
    /// Render the English edition as a native PDF.
    pub fn render_pdf(&self) -> Result<Vec<u8>, ReportError> {
        let mut writer = Writer::new();
        self.pdf_header(&mut writer);
        self.pdf_banners(&mut writer);
        self.pdf_identity(&mut writer);
        self.pdf_kpis(&mut writer);
        self.pdf_components(&mut writer);
        self.pdf_findings(&mut writer);
        self.pdf_outcomes(&mut writer);
        self.pdf_excluded(&mut writer);
        self.pdf_verification(&mut writer);

        let mut pages = writer.into_pages();
        add_footers(&mut pages, self);

        let mut doc = PdfDocument::new("DeviceLab - technical inspection report");
        doc.metadata.info.author = "ZeidexSoft".to_owned();
        doc.metadata.info.creator = "DeviceLab".to_owned();
        doc.metadata.info.producer = format!("DeviceLab {} (printpdf)", self.tool_version);
        doc.metadata.info.subject = "Device inspection report".to_owned();
        doc.metadata.info.keywords = vec![
            "DeviceLab".to_owned(),
            "diagnostics".to_owned(),
            "inspection".to_owned(),
        ];
        doc.metadata.info.identifier = self.report_id.to_string();
        doc.pages = pages
            .into_iter()
            .map(|ops| PdfPage::new(Mm(PAGE_W), Mm(PAGE_H), ops))
            .collect();

        let mut warnings = Vec::new();
        let bytes = doc.save(&PdfSaveOptions::default(), &mut warnings);
        if bytes.len() < 512 {
            return Err(ReportError::Pdf(
                "the PDF writer produced an empty document".to_owned(),
            ));
        }
        Ok(bytes)
    }

    fn pdf_header(&self, writer: &mut Writer) {
        writer.rect(0.0, 0.0, PAGE_W, 38.0, HEADER_BG);
        writer.rect(0.0, 38.0, PAGE_W, 0.6, PASS);
        writer.text(MARGIN, 11.0, "DeviceLab", 24.0, true, WHITE);
        writer.text(
            MARGIN,
            25.0,
            "Technical inspection report - English edition",
            9.0,
            false,
            (0.78, 0.78, 0.78),
        );
        writer.text_right(
            PAGE_W - MARGIN,
            12.0,
            &self.generated_at.format("%Y-%m-%d %H:%M UTC").to_string(),
            8.0,
            false,
            (0.78, 0.78, 0.78),
        );
        writer.text_right(
            PAGE_W - MARGIN,
            18.5,
            &format!("Report {}", self.report_id),
            7.5,
            false,
            (0.62, 0.62, 0.62),
        );
        writer.text_right(
            PAGE_W - MARGIN,
            25.0,
            &format!(
                "schema v{} - contract v{}",
                self.schema,
                devicelab_common::CONTRACT_VERSION
            ),
            7.5,
            false,
            (0.62, 0.62, 0.62),
        );
        writer.cursor = 46.0;
    }

    fn pdf_banners(&self, writer: &mut Writer) {
        if self.simulation {
            writer.rect(MARGIN, writer.cursor, CONTENT_W, 10.0, AMBER_BG);
            writer.rect(MARGIN, writer.cursor, 2.0, 10.0, WARN);
            writer.text(
                MARGIN + 5.0,
                writer.cursor + 3.0,
                "SIMULATION - results come from the deterministic simulator, not from physical hardware.",
                8.2,
                true,
                (0.35, 0.26, 0.0),
            );
            writer.cursor += 13.0;
        }
        if self.assessment.provisional {
            writer.rect(MARGIN, writer.cursor, CONTENT_W, 10.0, BLUE_BG);
            writer.rect(MARGIN, writer.cursor, 2.0, 10.0, INCONCLUSIVE);
            writer.text(
                MARGIN + 5.0,
                writer.cursor + 3.0,
                "PROVISIONAL - coverage is below 50%; the grade describes executed tests only.",
                8.2,
                true,
                (0.12, 0.16, 0.33),
            );
            writer.cursor += 13.0;
        }
    }

    fn pdf_identity(&self, writer: &mut Writer) {
        writer.rect(MARGIN, writer.cursor, CONTENT_W, 24.0, CARD);
        writer.rect(MARGIN, writer.cursor, 2.0, 24.0, INK);
        writer.text(
            MARGIN + 5.0,
            writer.cursor + 3.5,
            "Device identity",
            9.5,
            true,
            INK,
        );
        let name = match (
            self.device.manufacturer.as_deref(),
            self.device.model.as_deref(),
        ) {
            (Some(manufacturer), Some(model)) => format!("{manufacturer} {model}"),
            (Some(manufacturer), None) => manufacturer.to_owned(),
            (None, Some(model)) => model.to_owned(),
            (None, None) => "Unreported device".to_owned(),
        };
        writer.text(MARGIN + 5.0, writer.cursor + 9.5, &name, 9.0, false, INK);
        writer.text(
            MARGIN + 5.0,
            writer.cursor + 14.5,
            &format!(
                "{} - {} - mode {} - class {}",
                self.platform.as_str(),
                self.device.os,
                self.mode.as_str(),
                self.device.device_class.as_str()
            ),
            8.0,
            false,
            MUTED,
        );
        writer.text(
            MARGIN + 5.0,
            writer.cursor + 19.0,
            &format!(
                "Kernel {} - firmware {}",
                self.device.kernel.as_deref().unwrap_or("unreported"),
                self.device.firmware.as_deref().unwrap_or("unreported")
            ),
            8.0,
            false,
            MUTED,
        );
        writer.cursor += 28.0;
    }

    fn pdf_kpis(&self, writer: &mut Writer) {
        let gap = 3.5;
        let width = (CONTENT_W - 3.0 * gap) / 4.0;
        let executed = self
            .outcomes
            .iter()
            .filter(|outcome| outcome.status.was_executed())
            .count();
        let planned = self.outcomes.len() + self.excluded.len();
        let overall = self
            .assessment
            .overall
            .map_or_else(|| "-".to_owned(), |score| format!("{score:.1}"));
        let pass = self.count(TestStatus::Pass);
        let fail = self.count(TestStatus::Fail);
        let warning = self.count(TestStatus::Warning);
        let cells = [
            ("OVERALL", overall, self.assessment.grade_en.clone(), INK),
            (
                "COVERAGE",
                format!("{:.0}%", self.assessment.coverage * 100.0),
                format!("{executed}/{planned} executed"),
                INK,
            ),
            (
                "CONFIDENCE",
                format!("{:.2}", self.assessment.confidence),
                "coverage x mean test confidence".to_owned(),
                INK,
            ),
            (
                "PASS / FAIL / WARNING",
                format!("{pass} / {fail} / {warning}"),
                format!(
                    "NOT_TESTED {} - NOT_AVAILABLE {}",
                    self.count(TestStatus::NotTested),
                    self.count(TestStatus::NotAvailable)
                ),
                if fail > 0 { FAIL } else { INK },
            ),
        ];
        for (index, (label, value, sub, value_color)) in cells.iter().enumerate() {
            let x = MARGIN + index as f32 * (width + gap);
            writer.rect(x, writer.cursor, width, 18.0, CARD);
            writer.text(x + 3.0, writer.cursor + 3.0, label, 6.6, true, MUTED);
            writer.text(
                x + 3.0,
                writer.cursor + 8.0,
                value,
                14.0,
                true,
                *value_color,
            );
            writer.text(x + 3.0, writer.cursor + 15.0, sub, 6.2, false, MUTED);
        }
        writer.cursor += 24.0;
    }

    fn pdf_components(&self, writer: &mut Writer) {
        writer.heading("1", "Component scores");
        let columns: [(&str, f32, bool); 6] = [
            ("Component", 44.0, false),
            ("Status", 26.0, false),
            ("Score", 18.0, true),
            ("Executed", 20.0, true),
            ("Verdicts", 26.0, true),
            ("Confidence", 44.0, true),
        ];
        self.pdf_table_header(writer, &columns);
        for (index, score) in self.assessment.components.iter().enumerate() {
            if writer.needs_break(7.0) {
                writer.page_break();
                self.pdf_table_header(writer, &columns);
            }
            let top = writer.cursor;
            if index % 2 == 1 {
                writer.rect(MARGIN, top, CONTENT_W, 7.0, CARD);
            }
            let values = [
                score.component.as_str().to_owned(),
                score.status.as_str().to_owned(),
                score
                    .score
                    .map_or_else(|| "-".to_owned(), |value| format!("{value:.1}")),
                score.executed.to_string(),
                format!(
                    "{}P {}W {}F {}I",
                    score.passed, score.warnings, score.failed, score.inconclusive
                ),
                format!("{:.2}", score.confidence),
            ];
            let mut x = MARGIN + 1.5;
            for (column, ((_, width, right), value)) in
                columns.iter().zip(values.iter()).enumerate()
            {
                let rgb = if column == 1 {
                    status_rgb(component_status_as_test(score.status.as_str()))
                } else {
                    INK
                };
                let text = truncate(value, width - 3.0, 7.8, column == 1);
                if *right {
                    writer.text_right(x + width - 3.0, top + 1.8, &text, 7.8, false, rgb);
                } else {
                    writer.text(x, top + 1.8, &text, 7.8, false, rgb);
                }
                x += width;
            }
            writer.cursor += 7.0;
        }
        writer.cursor += 8.0;
    }

    fn pdf_table_header(&self, writer: &mut Writer, columns: &[(&str, f32, bool)]) {
        writer.ensure(8.0);
        let top = writer.cursor;
        writer.rect(MARGIN, top, CONTENT_W, 7.0, (0.925, 0.925, 0.910));
        let mut x = MARGIN + 1.5;
        for (name, width, _) in columns {
            writer.text(x, top + 1.8, name, 7.6, true, INK);
            x += width;
        }
        writer.cursor += 7.0;
    }

    fn pdf_findings(&self, writer: &mut Writer) {
        writer.heading("2", "Findings");
        if self.analysis.findings.is_empty() {
            writer.paragraph(
                MARGIN,
                "No findings recorded.",
                TextStyle::new(8.5, false, MUTED),
                CONTENT_W,
                4.5,
            );
            writer.cursor += 6.0;
            return;
        }
        for finding in &self.analysis.findings {
            let detail = wrap(&finding.detail_en, CONTENT_W - 12.0, 8.3, false);
            let recommendations = finding
                .recommendations_en
                .iter()
                .map(|text| wrap(text, CONTENT_W - 16.0, 8.1, false))
                .collect::<Vec<_>>();
            let mut height = 12.0 + detail.len() as f32 * 4.2;
            for lines in &recommendations {
                height += lines.len() as f32 * 4.2;
            }
            height += 4.0;
            writer.ensure(height.min(80.0));
            let top = writer.cursor;
            writer.rect(
                MARGIN,
                top,
                2.4,
                height.max(14.0),
                severity_rgb(finding.severity),
            );
            writer.text(
                MARGIN + 6.0,
                top,
                &truncate(&finding.title_en, CONTENT_W - 12.0, 10.0, true),
                10.0,
                true,
                INK,
            );
            writer.text(
                MARGIN + 6.0,
                top + 6.0,
                &format!(
                    "{} - {} - severity {} - confidence {:.2} - rule {}",
                    finding.component.as_str(),
                    finding.severity.as_str(),
                    finding.severity.as_str(),
                    finding.confidence,
                    finding.rule_id
                ),
                7.4,
                false,
                MUTED,
            );
            writer.cursor = top + 10.5;
            writer.paragraph(
                MARGIN + 6.0,
                &finding.detail_en,
                TextStyle::new(8.3, false, INK),
                CONTENT_W - 12.0,
                4.2,
            );
            for lines in &recommendations {
                let text = lines.join(" ");
                writer.paragraph(
                    MARGIN + 6.0,
                    &format!("- {text}"),
                    TextStyle::new(8.1, false, MUTED),
                    CONTENT_W - 12.0,
                    4.2,
                );
            }
            writer.rect(MARGIN, writer.cursor + 2.0, CONTENT_W, 0.2, BORDER);
            writer.cursor += 6.0;
        }
    }

    fn pdf_outcomes(&self, writer: &mut Writer) {
        writer.heading("3", "Test outcomes");
        let columns: [(&str, f32, bool); 6] = [
            ("Test", 50.0, false),
            ("Status", 24.0, false),
            ("Component", 22.0, false),
            ("Conf.", 16.0, true),
            ("ms", 18.0, true),
            ("Notes", 48.0, false),
        ];
        self.pdf_table_header(writer, &columns);
        for (index, outcome) in self.outcomes.iter().enumerate() {
            if writer.needs_break(6.5) {
                writer.page_break();
                self.pdf_table_header(writer, &columns);
            }
            let top = writer.cursor;
            if index % 2 == 1 {
                writer.rect(MARGIN, top, CONTENT_W, 6.5, CARD);
            }
            let notes = outcome.notes.join("; ");
            let values = [
                outcome.test_id.clone(),
                outcome.status.as_str().to_owned(),
                outcome.component.as_str().to_owned(),
                format!("{:.2}", outcome.confidence),
                outcome.duration_ms.to_string(),
                notes,
            ];
            let mut x = MARGIN + 1.5;
            for (column, ((_, width, right), value)) in
                columns.iter().zip(values.iter()).enumerate()
            {
                let rgb = if column == 1 {
                    status_rgb(outcome.status)
                } else {
                    INK
                };
                let bold = column == 1;
                let text = truncate(value, width - 3.0, 7.6, bold);
                if *right {
                    writer.text_right(x + width - 3.0, top + 1.6, &text, 7.6, false, rgb);
                } else {
                    writer.text(x, top + 1.6, &text, 7.6, bold, rgb);
                }
                x += width;
            }
            writer.cursor += 6.5;
        }
        writer.cursor += 8.0;
    }

    fn pdf_excluded(&self, writer: &mut Writer) {
        if self.excluded.is_empty() {
            return;
        }
        writer.heading("4", "Excluded tests");
        let columns: [(&str, f32, bool); 2] = [("Test", 70.0, false), ("Reason", 108.0, false)];
        self.pdf_table_header(writer, &columns);
        for (index, item) in self.excluded.iter().enumerate() {
            if writer.needs_break(6.5) {
                writer.page_break();
                self.pdf_table_header(writer, &columns);
            }
            let top = writer.cursor;
            if index % 2 == 1 {
                writer.rect(MARGIN, top, CONTENT_W, 6.5, CARD);
            }
            writer.text(
                MARGIN + 1.5,
                top + 1.6,
                &truncate(&item.test_id, 66.0, 7.6, false),
                7.6,
                false,
                INK,
            );
            writer.text(
                MARGIN + 71.5,
                top + 1.6,
                &truncate(&item.reason, 104.0, 7.6, false),
                7.6,
                false,
                MUTED,
            );
            writer.cursor += 6.5;
        }
        writer.cursor += 8.0;
    }

    fn pdf_verification(&self, writer: &mut Writer) {
        writer.heading("5", "Verification");
        writer.ensure(46.0);
        let top = writer.cursor;
        writer.rect(MARGIN, top, CONTENT_W, 44.0, CARD);
        writer.qr(MARGIN + 4.0, top + 4.0, 34.0, &self.verification_payload());
        let x = MARGIN + 44.0;
        let width = CONTENT_W - 50.0;
        writer.cursor = top + 5.0;
        writer.text(x, writer.cursor, "Sealed report", 9.0, true, INK);
        writer.cursor += 5.5;
        writer.paragraph(
            x,
            "The fingerprint is the SHA-256 of the canonical report content with the fingerprint field removed. Any edit after sealing changes it.",
            TextStyle::new(7.6, false, MUTED),
            width,
            3.9,
        );
        writer.cursor += 1.5;
        writer.text(x, writer.cursor, "Fingerprint", 7.4, true, MUTED);
        writer.cursor += 4.0;
        writer.paragraph(
            x,
            &self.fingerprint,
            TextStyle::new(7.2, false, INK),
            width,
            3.8,
        );
        writer.cursor += 1.0;
        writer.paragraph(
            x,
            &format!(
                "Evidence manifest {} - chain valid: {}",
                &self.evidence_manifest_hash[..self.evidence_manifest_hash.len().min(32)],
                self.evidence_chain.valid
            ),
            TextStyle::new(7.2, false, MUTED),
            width,
            3.8,
        );
        writer.cursor = top + 47.0;
        writer.paragraph(
            MARGIN,
            "This edition uses the built-in Latin PDF fonts. Install Chromium and run the report command again for the fully shaped bilingual edition.",
            TextStyle::new(7.2, false, MUTED),
            CONTENT_W,
            3.9,
        );
        if !self.notes.is_empty() {
            writer.cursor += 4.0;
            writer.heading("6", "Notes");
            for note in &self.notes {
                writer.paragraph(
                    MARGIN,
                    &format!("- {note}"),
                    TextStyle::new(8.2, false, INK),
                    CONTENT_W,
                    4.2,
                );
            }
        }
    }
}

/// The component score status is not a `TestStatus`; map it for colour only.
fn component_status_as_test(status: &str) -> TestStatus {
    match status {
        "PASS" => TestStatus::Pass,
        "FAIL" => TestStatus::Fail,
        "WARNING" => TestStatus::Warning,
        "NOT_AVAILABLE" => TestStatus::NotAvailable,
        "INCONCLUSIVE" => TestStatus::Inconclusive,
        _ => TestStatus::NotTested,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_safe_keeps_latin_and_folds_punctuation() {
        assert_eq!(pdf_safe("Plain ASCII"), "Plain ASCII");
        assert_eq!(
            pdf_safe("Francais \u{2013} caf\u{E9}"),
            "Francais \u{96} caf\u{E9}"
        );
        assert!(pdf_safe("battery \u{627}\u{644}\u{62F}\u{631}\u{629}").contains('?'));
    }

    #[test]
    fn wrap_never_exceeds_the_line_budget() {
        let lines = wrap(
            "a long sentence that must wrap cleanly across several lines without ever crossing the margin",
            40.0,
            9.0,
            false,
        );
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(text_width(line, 9.0, false) <= 40.0 + 0.01, "{line}");
        }
    }

    #[test]
    fn truncate_adds_an_ellipsis() {
        let value = truncate("a very long device identifier indeed", 30.0, 8.0, false);
        assert!(value.ends_with("..."));
        assert!(text_width(&value, 8.0, false) <= 30.5);
    }
}
