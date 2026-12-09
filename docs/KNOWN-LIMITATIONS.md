# Known limitations

This file is part of the deliverable, not an afterthought. Every item is a
known gap in `0.3.0`. Items that closed in this release say so; nothing is
listed as fixed unless a command or test in this repository exercised it.

## Scope of this release

1. **Linux is the supported platform, and only through the interfaces listed in
   [COMPATIBILITY.md](COMPATIBILITY.md).** The Linux adapter was run on one
   aarch64 container. Windows and macOS providers now exist and pass fixture
   tests, but have never run on real hardware; Android and iOS have no adapter.
2. **The console is a local HTML dashboard served by axum, not a desktop app.**
   Tauri/Slint was considered and deferred; the UI consists of embedded
   `index.html`, `app.css` and `app.js`, and requires a browser.
3. **No bootable USB image.** No Debian Live build, no kernel packaging, no
   Secure Boot handling.
4. **No mobile apps** and no Host Inspector.
5. **No Windows or macOS installer, and no AppImage here.** Linux `.tar.gz`,
   `.deb`, `.rpm`, SBOM and checksums were built and inspected. `appimagetool`
   was absent, so the AppImage path is skipped with a reason; no `.msi`, `.dmg`,
   APK, ISO or container image exists.
6. **No binary release has been published or signed.** The source repository is
   public, but there is no GitHub Release, no production release key and no
   pinned production update key. The release workflow can produce and sign a
   candidate, but that run is unobserved here and publication is a human
   decision.

## Diagnostics

7. **Extended mode adds one test, not a deeper suite.** `thermal.load` is the
   only Extended-only test. There is still no extended memory, storage, GPU or
   sustained stress pass.
8. **Benchmarks are microbenchmarks, not validated scores.** The engine measures
   single/multi-thread integer and float throughput, memory copy/read/write and
   an optional storage write. It reports median and spread but has no reference
   database, no cross-machine calibration and no thermal normalisation. A single
   run is not a measurement; compare repeated runs only on the same machine and
   configuration.
9. **The storage benchmark writes and deletes one scratch file.**
   It is off unless `--storage-dir` is passed, and it does not test sustained
   throughput, IOPS at depth, latency percentiles or NVMe health.
10. **No sustained stress test.** One bounded smoke test exists: 3 s of CPU load
    on at most four threads, stopped early at 92 °C. There is no multi-minute
    soak, no memory stress and no disk stress.
11. **SMART depends on an external helper and a readable device node.**
    `storage.health` calls `smartctl --json` (read-only, 1.5 s bound) when the
    binary exists and `/dev/<disk>` is accessible. In the PRoot-based Android
    environment used for validation, the device node is denied, so SMART stays
    `NOT_AVAILABLE` with the underlying reason recorded. Windows/macOS SMART is
    not probed and reports `NOT_AVAILABLE`.
12. **No battery discharge test.** Health is computed from reported capacities
    only; a worn battery can still report optimistic counters.
13. **Thermal response is a smoke test, not a curve.** `thermal.load` samples for
    at most four seconds; it cannot detect slow heatsink saturation, fan faults
    that appear after minutes, or throttling over a long session. Fan RPM and
    per-core sensors are not read.
14. **Display tests are identification only.** No pixel, uniformity, flicker,
    touch or burn-in tests.
15. **No camera, sensor, GNSS, cellular or port loopback tests.**
16. **Physical inspection is recorded, not measured.** The
    `physical.inspection` test reports what a technician entered via
    `--inspection <file>`; it has no hardware access and reports
    `NOT_AVAILABLE` when no checklist was supplied. It carries no reference
    severity model: `liquid_evidence` and `missing` fail, `damaged` warns,
    `intact` and `minor_wear` pass, and `uncertain` is inconclusive. Those
    mappings are engineering defaults, not a calibrated pre-purchase standard,
    and the area vocabulary is closed at 11 areas.
17. **No pre-purchase identity/tamper comparison.** Identity is collected, but no
    manufacturer database or reference profile comparison exists.
18. **No reference benchmark database content.** Tables exist; data does not.
19. **GPU/display fields are partial on Linux.** VRAM, refresh rate and HDR are
    unknown.
20. **RAM module details are merged.** `/proc/meminfo` gives a total, not
    per-slot modules; the adapter reports one synthetic module.

## Platforms

21. **Windows and macOS adapters are fixture-tested only.**
    `adapters/windows` (18 tests) and `adapters/macos` (15 tests) parse fixed
    CIM/PowerShell and system_profiler/sysctl/pmset/ioreg output. No Windows or
    macOS machine produced a report, and no installer is shipped.
22. **The Windows adapter does not probe ECC, memory errors or HDR.** Those are
    `NOT_AVAILABLE` with an explicit note; HDR is `false` because it is not
    probed, not because it was measured absent.
23. **The macOS adapter does not probe thermal load, CPU frequency, ECC or HDR.**
    Battery capacities are converted from mAh to mWh using the reported
    millivolts; if voltage is absent the adapter reports `NOT_AVAILABLE`.
24. **The Linux adapter under Termux/PRoot reports `Platform::Linux` and class
    `Phone`.** It does not use Android APIs, and sandbox denials are frequent.
25. **No x86_64 build was produced on this host.** The source is portable and CI
    builds the target, but the recorded runs are aarch64.
26. **Cross-compilation was not verified on this host.** `cargo check --target
    x86_64-pc-windows-msvc` was not a successful local check. Separate remote
    Windows, macOS and Linux compile checks on pull request #3 passed; this is
    compilation evidence, not real-hardware verification. No local x86_64
    package was produced on this aarch64 host.
27. **No native Android or iOS implementation.** Android runs only through the
    Linux adapter and PRoot; iOS has no code.

## Reports

28. **PDF and XLSX are real but shaped-script PDF depends on Chromium.** The
    native `printpdf` path is English-oriented; Arabic and other shaped scripts
    are correct only through headless Chromium. If Chromium or an
    Arabic-capable font is absent, the writer falls back and records the reason
    instead of silently claiming shaped output.
29. **Charts exist only where a measured series exists.** A chart is drawn
    only when the report carries at least two real samples of the same named
    quantity (thermal samples over the bounded load, repeated benchmark
    samples, a battery capacity series over time). Nothing is interpolated,
    smoothed or trend-fitted, a single sample gets no chart, and a report
    without a series prints `NO_SERIES_MARKER` instead of an empty frame.
    Displayed sample values keep their round-trip precision.
30. **QR code encodes a local verification URI**, not a cloud lookup. No online
    verification service exists.
31. **Fingerprint is integrity, not authenticity.** Anyone who rewrites the whole
    report can recompute it. A publisher-signature envelope now exists at the
    engine level (see [REPORTS.md](REPORTS.md)), but no publisher key is pinned
    and the CLI has no signing workflow, so the practical guarantee today is
    still integrity only. Update manifests are the signed path, and they too
    fail closed without a pinned key.
32. **Report language** is bilingual Arabic/English in HTML; CSV headers are
    English-only and JSON keeps Arabic/English text fields. PDF language
    coverage depends on the chosen path and installed fonts.
33. **XLSX has no formulas, pivot tables or styling beyond headers and widths.**
    It is a data workbook, not an interactive analysis template.

## Console

34. **No authentication and loopback only.** The console is read-only, but any
    local process can read it while it runs. It must not be exposed on a LAN.
    Both `api_server::serve` and the CLI guard refuse a non-loopback address.
35. **The console CSP has no inline exemption.** `index.html` loads
    `/app.css` and `/app.js`, so the policy is `script-src 'self';
    style-src 'self'` with neither `'unsafe-inline'` nor a nonce. A test asserts
    this. The cost is that the console is three embedded files rather than one,
    and changing any of them needs a rebuild.
36. **(Closed in 0.3.0.)** Report files used to be served inline under the
    console policy, so a hand-crafted HTML file in the reports directory could
    have scripted the console origin. Stored HTML is now returned with
    `Content-Security-Policy: sandbox; default-src 'none'; style-src
    'unsafe-inline'; img-src data:; font-src data:`. The report stays readable
    because its stylesheet is inline and it requests no subresources, while
    script, forms and navigation are blocked. A test asserts the policy, and a
    headless Chromium run of a report containing `<script>document.title=…` kept
    the document title and never set the DOM marker. Formats other than HTML are
    unaffected.
37. **Committed screenshots are at one viewport.** Captures are 1440×940.
    Rendered checks covered 1440, 1080, 860 and 480 px widths, but not every
    responsive screenshot, breakpoint boundary, mobile landscape, print or
    screen-reader condition. The 1080 px and 860 px committed breakpoints were
    not all captured; no separate mobile-browser hardware was tested.
38. **Automated accessibility checks are not independent certification.**
    `@axe-core/cli` 4.14.1 scans of all seven views in dark, light and Arabic
    found zero violations on the checked rendered states; one contrast item per
    page remained `incomplete` for manual review. No NVDA/JAWS/VoiceOver session,
    Lighthouse run, full contrast review or user study was run.
39. **The console uses three embedded files.** `index.html`, `app.css` and
    `app.js` are compiled into the binary with `include_str!`, keeping it
    self-contained without a JavaScript runtime or bundler. File-level
    modularity inside the HTML/CSS/JS remains limited.

## Local AI

40. **No inference runtime is bundled and no weights are committed.**
    `llama-server` is operator-supplied; `ai pull` downloads the pinned GGUF
    files. The model licence is the operator's responsibility, and the 3B model
    requires `--accept-license` because it is not Apache-2.0.
41. **CPU inference is slow.** A 2,238-token prompt plus ~135 generated tokens
    took about two minutes on the validation host; a full compose run can take
    over ten minutes. `--timeout` defaults to 900 s and can be raised.
42. **Model prose quality is not benchmarked.** The validator checks structure,
    ids, percentages and the repair verdict; it does not measure writing
    quality, factual depth or style. No BLEU, human rating or model comparison
    exists.
43. **The optional AI path can send the evidence package to any configured
    endpoint.** The default is localhost; `--no-model` avoids all egress. There
    is no endpoint allow-list, and a malicious model can still return poor prose
    (the validator only prevents invented facts, ids, percentages and verdicts).
44. **No automatic model update and no GPU offload management.** Those belong to
    the operator's llama.cpp build.
45. **A model-authored narrative is not guaranteed.** If two attempts fail
    validation, the deterministic fallback is used and the warnings explain why;
    the CLI exit code stays 0 because a usable narrative exists.

## Localisation

46. **All 16 locales have full key coverage, but only English and Arabic are
    reviewed.** The other 14 carry 180/180 keys with `Draft` status: translated,
    not signed off by a native speaker. `devicelab l10n check` reports coverage
    and the Language view shows the draft tag, so completeness is never
    presented as review.
47. **Locale negotiation covers `zh-Hant` → `zh-TW` only.** No general fallback
    chain beyond base-language resolution is implemented.
48. **Fluent messages take no arguments.** This avoided placeholder/RTL bugs but
    limits grammatical number and gender handling.

## Persistence

49. **The database is not encrypted.** It relies on OS file permissions.
    SQLCipher or an encrypted container is not integrated.
50. **`users`, `benchmark_records`, `reference_profiles` and
    `device_components` are created but not populated** by the current engine.
    `bench` writes JSON, not database rows.
51. **One migration only.** Schema v1 → v2 is implemented and tested; no v3
    exists.
52. **Anonymous comparison data separation is schema-level only.** No export or
    anonymisation pipeline exists.

## Security and updates

53. **Plugins are verified but not executed.** No IPC process boundary, no
    sandbox, no native or WASM runtime. The CLI checks a manifest, API version,
    entrypoint hash, Ed25519 signature and, since 0.4, a signed capability
    list that defaults to granting nothing. Design and the `wasmtime`/`wasmer`/
    `extism`/native-isolation cost comparison are in
    [security/PLUGIN_SANDBOX_DESIGN.md](security/PLUGIN_SANDBOX_DESIGN.md).
53a. **Report authenticity is engine- and CLI-tested but publisher-unverified.**
    The Ed25519 report signature envelope is implemented and exercised end to
    end from the CLI (`devicelab sign-report` + `devicelab verify --publisher
    --publisher-key --issuer`), and the wrong-key and wrong-issuer paths were
    run for real. No publisher key is pinned in this repository and none is
    built in, exactly like the update trust root, so a DeviceLab build does not
    authenticate its own reports until the owner pins a publishing key. Use a
    different key for report publishing than for update signing.
54. **The update trust root has no pinned production key.** `trust.json`
    contains `public_key: null`, so the official channel fails closed with exit
    2. A production key must be generated offline and pinned by the owner before
    any update can verify.
55. **No signed expiry or monotonic counter exists in update manifests.** An old
    signed manifest can hide a newer release (but cannot force a downgrade).
56. **`install` owns only a portable root.** A `.deb`/`.rpm` installation stays
    with `apt`/`dnf`; the updater never replaces package-manager files.
57. **No delta updates and no hosted update service.** Self-hosted signed
    manifests are supported; a service is out of scope.
58. **No fuzzing targets, no independent security audit.** The security document
    is an internal source review, not a pen test. A CycloneDX SBOM is now
    produced by the packaging script.
58a. **The security review is internal.** `docs/security/INDEPENDENT_SECURITY_REVIEW.md`
    records a deep internal review with file-level findings and their status. It is
    explicitly not a penetration test, a third-party audit or a certification, and no
    external reviewer, fuzzer or red team was involved. The register holds
    `SEC-01`..`SEC-20`: **9 fixed and tested** (`SEC-04`-`SEC-12`) and **11 open**
    (`SEC-01`-`SEC-03` and `SEC-13`-`SEC-20`), each open one naming the external
    resource it needs.
58b. **The production trust root is documented but not exercised.**
    `docs/security/UPDATE_TRUST_ROOT_PROCEDURE.md` is the owner procedure for offline
    key generation, pinning, backup, rotation and revocation. No step of it has been
    run, no key has been pinned, and rotation is not covered by any test.
59. **One unmaintained dependency is accepted.** `chrono` is unmaintained as a
    whole (RUSTSEC-2026-0543), has no maintained release and no known
    vulnerability. It stays in 0.3.0 because replacing it changes the serialized
    timestamp format; the advisory is the single explicit entry in `deny.toml`
    and `.cargo/audit.toml`, and migration to `jiff`/`time` is tracked in
    `SECURITY_AUDIT.md` (F13).
60. **Serial redaction happens when writing the database**, not when the Linux
    adapter reads DMI. A caller that prints `SystemInfo` directly can expose the
    raw serial; the CLI does not.
61. **Evidence and audit chains detect silent edits, not a full rewrite.** An
    attacker with write access can recompute a consistent chain.
62. **Download and install guards are tested, not penetration-tested.**
    Traversal, links, devices, expansion limits and hash mismatches have tests;
    no adversarial review of the extractor exists.
63. **The archive writer and reader are the same codebase.** A bug in both could
    pass the round trip; the reader tests use hand-built hostile archives as
    well as self-produced ones.

## Measurement validity

64. **Thresholds are uncalibrated.** 80% battery health, 85/95 °C thermal and the
    grade bands are engineering defaults. No reference-hardware study has been
    performed.
65. **No repeatability study.** The simulator is deterministic; real hardware
    repeatability has not been measured.
66. **No false-positive/false-negative measurement.** The specification targets
    (99% identity accuracy, 95% seeded-fault detection, <1% false FAIL) have not
    been measured.
67. **Confidence values are assigned per test, not statistically derived.**
68. **CPU frequency is a point-in-time policy sample.** It records current
    clocks, governor, driver and any policy cap; it does not prove sustained
    throttling.
69. **ECC counters exist only where EDAC does.** Absence is reported as
    `NOT_AVAILABLE`, never as "0 errors".
70. **SMART field coverage is partial.** NVMe wear/media errors and ATA
    attributes 5/9/194 are mapped; vendor-specific attributes and NVMe error-log
    entries are not interpreted.

## Performance

71. **No performance budget test in CI.** Startup time, memory footprint and
    report generation time are not asserted.
72. **Parallelism is bounded but untuned** for low-power devices.
73. **A rebuilt binary is not proven reproducible.** Two packaging runs of the
    same binary produced byte-identical `.tar.gz`, `.deb`, `.rpm`, SBOM and
    `SHA256SUMS` (see `PACKAGING.md`), but the Rust binary was not rebuilt with a
    second toolchain and compared; its hash identifies one local build. The
    toolchain file pins the channel, not a dated version.

## Project process

74. **Pull request checks are verified; release publication is not.** On pushed
    `engineering/devicelab-complete-audit`, pull request #3 has observed `CI`,
    `Docs`, `Security`, `AI`, `SonarCloud`, Windows/macOS/Linux checks,
    `Secret scan`, `Linux packages and SBOM`, advisory + licence checks;
    `gh pr checks 3` returned `CHECKS_EXIT=0`. The secret scan runs from a
    pinned `trufflehog:3.100.1` image over pull-request diffs and full history;
    the local full-history scan is recorded in [STATUS.md](STATUS.md). All 33
    workflow action references pin a full commit SHA; `actions/checkout` stays
    on v4.4.0 while v5-v7 remain unobserved on this repository. Non-blocking
    Node.js 20 deprecation annotations remain. The `master` SHA of
    `dtolnay/rust-toolchain` still needs manual refresh because Dependabot
    cannot track a SHA ref without a version comment. `release.yml` was not run;
    no production key, signed release or publication is claimed.
75. **No third-party review, no user testing, no field deployment.**
76. **The release workflow builds and signs candidate artifacts; attaching them
    to a release is a separate human decision.** No production key exists, so the
    signing job fails closed until `RELEASE_SIGNING_KEY` is configured.
