# Repository inventory

Snapshot: `9018fe8b6411ba9ce501c8373d96e7248574ecf7` (`main`, verified 2026-12-08).

## Workspace

- Rust workspace: **21 members**, edition `2024`, workspace version `0.3.0`.
- Primary language: Rust; embedded console uses HTML, CSS and browser JavaScript.
- `unsafe_code = forbid`; committed `Cargo.lock`.
- License: Apache-2.0; owner/developer: ZeidexSoft; website: https://zeidexsoft.com.

### Workspace members

| Crate | Version | Path | Description |
|---|---:|---|---|
| `devicelab-adapter-linux` | `0.3.0` | `adapters/linux` | Linux hardware provider reading procfs, sysfs and DMI |
| `devicelab-adapter-macos` | `0.3.0` | `adapters/macos` | macOS hardware provider reading system_profiler, sysctl, ioreg and ifconfig |
| `devicelab-adapter-windows` | `0.3.0` | `adapters/windows` | Windows hardware provider reading documented CIM/WMI classes through PowerShell |
| `devicelab-ai-engine` | `0.3.0` | `crates/ai-engine` | Evidence-grounded diagnostic narratives: model manager and strict composer |
| `devicelab-api-server` | `0.3.0` | `crates/api-server` | Local HTTP API and embedded operator UI for DeviceLab |
| `devicelab-benchmark-engine` | `0.3.0` | `crates/benchmark-engine` | Reproducible CPU, memory and storage measurements with cancellation and thermal guards |
| `devicelab-cli` | `0.3.0` | `apps/cli` | DeviceLab command line interface |
| `devicelab-common` | `0.3.0` | `crates/common` | Core domain types shared by every DeviceLab component |
| `devicelab-database` | `0.3.0` | `crates/database` | SQLite persistence for devices, runs, results, evidence, assessments, reports and audit logs |
| `devicelab-diagnostic-core` | `0.3.0` | `crates/diagnostic-core` | Test definitions, the diagnostic test trait and the built-in test suite |
| `devicelab-downloader` | `0.3.0` | `crates/downloader` | Resumable, hash-pinned HTTPS downloads for models and release artifacts |
| `devicelab-evidence-engine` | `0.3.0` | `crates/evidence-engine` | Tamper-evident chained evidence log with SHA-256 linkage and verification |
| `devicelab-hal` | `0.3.0` | `crates/hardware-abstraction` | Hardware abstraction layer: provider traits, models and a deterministic simulator |
| `devicelab-i18n` | `0.3.0` | `crates/i18n` | Fluent-based localisation with RTL metadata and coverage checks |
| `devicelab-intelligence-engine` | `0.3.0` | `crates/intelligence-engine` | Deterministic diagnostic rules that turn results into explained findings |
| `devicelab-orchestrator` | `0.3.0` | `crates/orchestrator` | Schedules diagnostic tests, enforces timeouts and thermal safety limits |
| `devicelab-plugin-api` | `0.3.0` | `crates/plugin-api` | Signed plugin manifests, API-version compatibility and entrypoint verification |
| `devicelab-reporting-engine` | `0.3.0` | `crates/reporting-engine` | Signed-fingerprint reports in JSON, CSV and HTML with QR verification |
| `devicelab-scoring-engine` | `0.3.0` | `crates/scoring-engine` | Component and overall health scoring with coverage and confidence separation |
| `devicelab-security` | `0.3.0` | `crates/security` | Path-traversal prevention, filename sanitisation and personal-data redaction |
| `devicelab-update-engine` | `0.3.0` | `crates/update-engine` | Signed update manifests: Ed25519 verification, channel selection and artifact hashing |

## Tracked files

219 files tracked at snapshot.

```text
.cargo/audit.toml
.github/dependabot.yml
.github/workflows/ai.yml
.github/workflows/ci.yml
.github/workflows/docs.yml
.github/workflows/release.yml
.github/workflows/security.yml
.gitignore
CHANGELOG.md
CODE_OF_CONDUCT.md
CONTRIBUTING.md
COPYRIGHT
Cargo.lock
Cargo.toml
LICENSE
NOTICE
README.ar.md
README.md
SECURITY.md
TRADEMARKS.md
adapters/linux/Cargo.toml
adapters/linux/src/lib.rs
adapters/macos/Cargo.toml
adapters/macos/src/lib.rs
adapters/macos/tests/fixtures/apple-silicon/arch.txt
adapters/macos/tests/fixtures/apple-silicon/audio.json
adapters/macos/tests/fixtures/apple-silicon/battery.txt
adapters/macos/tests/fixtures/apple-silicon/brand.code
adapters/macos/tests/fixtures/apple-silicon/brand.stderr
adapters/macos/tests/fixtures/apple-silicon/brand.txt
adapters/macos/tests/fixtures/apple-silicon/cpu.txt
adapters/macos/tests/fixtures/apple-silicon/features.code
adapters/macos/tests/fixtures/apple-silicon/features.stderr
adapters/macos/tests/fixtures/apple-silicon/features.txt
adapters/macos/tests/fixtures/apple-silicon/features7.code
adapters/macos/tests/fixtures/apple-silicon/features7.stderr
adapters/macos/tests/fixtures/apple-silicon/features7.txt
adapters/macos/tests/fixtures/apple-silicon/freqmax.code
adapters/macos/tests/fixtures/apple-silicon/freqmax.stderr
adapters/macos/tests/fixtures/apple-silicon/freqmax.txt
adapters/macos/tests/fixtures/apple-silicon/gpu.json
adapters/macos/tests/fixtures/apple-silicon/ifconfig.txt
adapters/macos/tests/fixtures/apple-silicon/memorymodules.json
adapters/macos/tests/fixtures/apple-silicon/memsize.txt
adapters/macos/tests/fixtures/apple-silicon/ports.txt
adapters/macos/tests/fixtures/apple-silicon/storage.json
adapters/macos/tests/fixtures/apple-silicon/system.json
adapters/macos/tests/fixtures/desktop/battery.txt
adapters/macos/tests/fixtures/desktop/system.json
adapters/macos/tests/fixtures/intel/arch.code
adapters/macos/tests/fixtures/intel/arch.stderr
adapters/macos/tests/fixtures/intel/arch.txt
adapters/macos/tests/fixtures/intel/brand.txt
adapters/macos/tests/fixtures/intel/cpu.txt
adapters/macos/tests/fixtures/intel/features.txt
adapters/macos/tests/fixtures/intel/features7.txt
adapters/macos/tests/fixtures/intel/freqmax.txt
adapters/macos/tests/fixtures/intel/memorymodules.json
adapters/macos/tests/fixtures/intel/memsize.txt
adapters/macos/tests/fixtures/intel/uname.txt
adapters/windows/Cargo.toml
adapters/windows/src/lib.rs
adapters/windows/tests/fixtures/desktop/audio.json
adapters/windows/tests/fixtures/desktop/battery.json
adapters/windows/tests/fixtures/desktop/cpu.json
adapters/windows/tests/fixtures/desktop/cpufreq.json
adapters/windows/tests/fixtures/desktop/disksmart.json
adapters/windows/tests/fixtures/desktop/display.json
adapters/windows/tests/fixtures/desktop/gpu.json
adapters/windows/tests/fixtures/desktop/memory.json
adapters/windows/tests/fixtures/desktop/network.json
adapters/windows/tests/fixtures/desktop/storage.json
adapters/windows/tests/fixtures/desktop/system.json
adapters/windows/tests/fixtures/desktop/thermal.json
adapters/windows/tests/fixtures/laptop/battery.json
adapters/windows/tests/fixtures/laptop/system.json
apps/cli/Cargo.toml
apps/cli/src/lib.rs
apps/cli/src/main.rs
assets/branding/app-icon.svg
assets/branding/favicon.ico
assets/branding/favicon.svg
assets/branding/icon-1024.png
assets/branding/icon-128.png
assets/branding/icon-16.png
assets/branding/icon-24.png
assets/branding/icon-256.png
assets/branding/icon-32.png
assets/branding/icon-48.png
assets/branding/icon-512.png
assets/branding/icon-64.png
assets/branding/icon.icns
assets/branding/logo-horizontal-dark.svg
assets/branding/logo-horizontal-light.svg
assets/branding/logo-stacked-dark.svg
assets/branding/logo-stacked-light.svg
assets/branding/mark-light.svg
assets/branding/mark-mono.svg
assets/branding/mark.svg
assets/branding/og-image.png
assets/branding/og-image.svg
assets/branding/og-image.webp
crates/ai-engine/Cargo.toml
crates/ai-engine/models/manifest.json
crates/ai-engine/src/client.rs
crates/ai-engine/src/lib.rs
crates/ai-engine/src/models.rs
crates/ai-engine/src/server.rs
crates/api-server/Cargo.toml
crates/api-server/src/lib.rs
crates/api-server/ui/app.css
crates/api-server/ui/app.js
crates/api-server/ui/index.html
crates/benchmark-engine/Cargo.toml
crates/benchmark-engine/src/lib.rs
crates/common/Cargo.toml
crates/common/src/canonical.rs
crates/common/src/error.rs
crates/common/src/lib.rs
crates/common/src/types.rs
crates/database/Cargo.toml
crates/database/src/lib.rs
crates/diagnostic-core/Cargo.toml
crates/diagnostic-core/src/builtin.rs
crates/diagnostic-core/src/lib.rs
crates/downloader/Cargo.toml
crates/downloader/src/lib.rs
crates/evidence-engine/Cargo.toml
crates/evidence-engine/src/lib.rs
crates/hardware-abstraction/Cargo.toml
crates/hardware-abstraction/src/exec.rs
crates/hardware-abstraction/src/json.rs
crates/hardware-abstraction/src/lib.rs
crates/hardware-abstraction/src/mock.rs
crates/hardware-abstraction/src/model.rs
crates/i18n/Cargo.toml
crates/i18n/locales/ar.ftl
crates/i18n/locales/de.ftl
crates/i18n/locales/en.ftl
crates/i18n/locales/es.ftl
crates/i18n/locales/fr.ftl
crates/i18n/locales/hi.ftl
crates/i18n/locales/id.ftl
crates/i18n/locales/it.ftl
crates/i18n/locales/ja.ftl
crates/i18n/locales/ko.ftl
crates/i18n/locales/pt.ftl
crates/i18n/locales/ru.ftl
crates/i18n/locales/tr.ftl
crates/i18n/locales/ur.ftl
crates/i18n/locales/zh-CN.ftl
crates/i18n/locales/zh-TW.ftl
crates/i18n/src/lib.rs
crates/intelligence-engine/Cargo.toml
crates/intelligence-engine/src/lib.rs
crates/orchestrator/Cargo.toml
crates/orchestrator/src/lib.rs
crates/plugin-api/Cargo.toml
crates/plugin-api/src/lib.rs
crates/reporting-engine/Cargo.toml
crates/reporting-engine/src/chromium.rs
crates/reporting-engine/src/lib.rs
crates/reporting-engine/src/pdf.rs
crates/reporting-engine/src/xlsx.rs
crates/scoring-engine/Cargo.toml
crates/scoring-engine/src/lib.rs
crates/security/Cargo.toml
crates/security/src/lib.rs
crates/update-engine/Cargo.toml
crates/update-engine/keys/trust.json
crates/update-engine/src/download.rs
crates/update-engine/src/install.rs
crates/update-engine/src/keygen.rs
crates/update-engine/src/lib.rs
data/test-definitions/builtin.json
deny.toml
docs/ARCHITECTURE.md
docs/BRAND_GUIDELINES.md
docs/COMPATIBILITY.md
docs/IMPLEMENTATION_PLAN.md
docs/INVENTION_DISCLOSURE.md
docs/KNOWN-LIMITATIONS.md
docs/PACKAGING.md
docs/PACKAGING_AND_DISTRIBUTION.md
docs/REQUIREMENTS_TRACEABILITY.md
docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md
docs/RESEARCH_REFERENCES.md
docs/STATUS.md
docs/TEST-METHODOLOGY.md
docs/TOOLS_AND_SKILLS.md
docs/UPDATE_SYSTEM.md
docs/ai/AI_ARCHITECTURE.md
docs/architecture/ARCHITECTURE_AUDIT.md
docs/architecture/DEPENDENCY_AUDIT.md
docs/assets/screenshots/about-dark.png
docs/assets/screenshots/catalogue-arabic.png
docs/assets/screenshots/catalogue-dark.png
docs/assets/screenshots/dashboard-arabic.png
docs/assets/screenshots/dashboard-dark.png
docs/assets/screenshots/dashboard-french.png
docs/assets/screenshots/dashboard-japanese.png
docs/assets/screenshots/dashboard-light.png
docs/assets/screenshots/languages-dark.png
docs/assets/screenshots/reports-dark.png
docs/audit/FULL_REPOSITORY_AUDIT.md
docs/platforms/PLATFORM_SUPPORT_MATRIX.md
docs/release/FINAL_IMPLEMENTATION_REPORT.md
docs/security/SECURITY_AUDIT.md
docs/testing/TEST_STRATEGY.md
docs/ui/UI_AUDIT.md
packaging/linux/devicelab.desktop
packaging/linux/devicelab.spec
rust-toolchain.toml
scripts/brand/build-brand-assets.py
scripts/capture-ui.sh
scripts/check-docs.py
scripts/package/build-appimage.sh
scripts/package/make-release-manifest.py
scripts/package/package-linux.sh
```
