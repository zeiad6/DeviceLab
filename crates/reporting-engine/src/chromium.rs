//! Chromium print-to-PDF backend.
//!
//! The native renderer in [`crate::pdf`] is limited to WinAnsi Type 1 fonts.
//! Chromium prints the same HTML report the browser shows, which gives full
//! Unicode, Arabic shaping and RTL layout. It is optional at runtime: the CLI
//! falls back to the native PDF and says which edition was written.
//!
//! The browser is treated as an external tool with a hard timeout. No network
//! access is required; the HTML file is self-contained.

use std::path::{Path, PathBuf};
use std::process::Command;

use uuid::Uuid;

use crate::{Report, ReportError};

/// Locate a Chromium-compatible browser on `PATH`, then at the paths the
/// supported distributions use.
#[must_use]
pub fn chromium_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("DEVICELAB_CHROMIUM")
        && Path::new(&path).is_file()
    {
        return Some(PathBuf::from(path));
    }
    let names = [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
    ];
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for name in names {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    [
        "/usr/local/bin/chromium",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/snap/bin/chromium",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|candidate| candidate.is_file())
}

#[must_use]
pub fn chromium_available() -> bool {
    chromium_binary().is_some()
}

fn work_dir() -> PathBuf {
    let base = std::env::temp_dir().join("opencode");
    if std::fs::create_dir_all(&base).is_ok() {
        base
    } else {
        std::env::temp_dir()
    }
}

impl Report {
    /// Render the bilingual HTML edition to PDF with Chromium.
    ///
    /// Returns [`ReportError::External`] when no browser is installed or when
    /// the browser exits without a usable PDF. The caller decides whether that
    /// is a hard error or a reason to fall back to [`Report::render_pdf`].
    pub fn render_pdf_chromium(&self) -> Result<Vec<u8>, ReportError> {
        let browser = chromium_binary().ok_or_else(|| {
            ReportError::External(
                "Chromium was not found; set DEVICELAB_CHROMIUM or install chromium".to_owned(),
            )
        })?;
        let directory = work_dir().join(format!("devicelab-pdf-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory)?;
        let html_path = directory.join("report.html");
        let pdf_path = directory.join("report.pdf");
        std::fs::write(&html_path, self.render_html())?;

        // A missing `timeout`, a browser crash or a browser that writes no PDF
        // are all reasons to fall back to the native edition, not reasons to
        // fail the report. Disk read errors keep their own `Io` variant.
        let result = print(&browser, &html_path, &pdf_path)
            .map_err(|error| {
                ReportError::External(format!("the PDF browser could not run: {error}"))
            })
            .and_then(|()| std::fs::read(&pdf_path).map_err(ReportError::from));
        let _ = std::fs::remove_dir_all(&directory);
        let bytes = result?;
        if !bytes.starts_with(b"%PDF") {
            return Err(ReportError::External(
                "Chromium produced a file that is not a PDF".to_owned(),
            ));
        }
        if bytes.len() < 1024 {
            return Err(ReportError::External(
                "Chromium produced an empty PDF".to_owned(),
            ));
        }
        Ok(bytes)
    }
}

fn print(browser: &Path, html: &Path, pdf: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(unix) {
        let mut command = Command::new("timeout");
        command.arg("120").arg(browser);
        command
    } else {
        Command::new(browser)
    };
    let status = command
        .arg("--headless=new")
        .arg("--no-sandbox")
        .arg("--disable-gpu")
        .arg("--disable-dev-shm-usage")
        .arg("--hide-scrollbars")
        .arg("--no-pdf-header-footer")
        .arg("--print-to-pdf-no-header")
        .arg(format!("--print-to-pdf={}", pdf.display()))
        .arg(format!("file://{}", html.display()))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "Chromium exited with status {status}"
        )));
    }
    if !pdf.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Chromium did not write the requested PDF",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_detection_is_consistent() {
        assert_eq!(chromium_available(), chromium_binary().is_some());
    }
}
