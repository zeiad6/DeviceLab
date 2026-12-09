# Reports

DeviceLab writes five report formats: **JSON, HTML, CSV, PDF and XLSX**. This
document describes what each format carries, what the verification commands
prove, and what they do not.

## The two guarantees, kept separate

| Guarantee | Mechanism | Command | What it proves |
|---|---|---|---|
| **Integrity** | SHA-256 fingerprint over the canonical JSON report | `devicelab verify <report.json>` | The bytes on disk still hash to the stored fingerprint, so the report was not modified *after* it was written. It also re-checks the evidence hash chain and the evidence manifest. |
| **Authenticity** | Ed25519 publisher signature envelope (`crates/reporting-engine/src/publisher.rs`) | engine API (`sign_report` / `verify_report`); no publisher key is pinned | The report was signed by the holder of a specific Ed25519 key. A fingerprint alone cannot prove who produced a report. |

**Neither is a claim about the measurements.** A verified report proves the
bytes are intact and, when signed, who signed them. Whether the numbers are
correct is a separate question answered only by hardware coverage and
confidence, which the report states explicitly.

### Publisher signature envelope

Fields: `version`, `report_hash`, `schema_version`, `key_id`, `signature`,
`signed_at`, `issuer`. `PUBLISHER_SIGNATURE_VERSION = 1`; the signature is 64
bytes of Ed25519 over the canonical claim
`{"issuer":…,"report_hash":…,"schema_version":…}` (keys sorted, using the same
canonical serialisation as the rest of DeviceLab).

Verification **fails closed** and distinguishes:

| Error | Meaning |
|---|---|
| `Unsigned` | No signature was supplied. The report is unauthenticated; it is never presented as "verified without a signature". |
| `WrongKey` | The signature does not verify under the offered publishing key. |
| `KeyIdMismatch` | The envelope names a different key fingerprint than the key offered. |
| `SchemaMismatch` | The envelope covers a different report schema version. |
| `IssuerMismatch` | The envelope names a different issuer. |
| `MalformedSignature` | The hash binding does not match, or the hex/byte lengths are wrong. |
| `UnsupportedSignatureVersion` | The envelope version is not one this build understands. |

`PublisherSignature::covers()` is a display pre-filter only; it proves nothing
about authenticity.

**Status:** the envelope is `IMPLEMENTED_AND_TESTED` at the engine level
(sign → verify round trip, tampered bytes, recomputed binding, wrong key,
key-id mismatch, schema mismatch, issuer mismatch, unsigned, unsupported
version, malformed hex, envelope round trip, deterministic Ed25519, stable
attestation, canonical escaped claims). It is **`IMPLEMENTED_NOT_VERIFIED` at
the publisher/CLI level**: no publisher key exists in this repository, the same
`BLOCKED_WITH_REASON` blocker as the update trust root applies, and no signed
release artefact has been produced. No private key material is committed, and
the tests derive throwaway seeds from labels only.

## Charts

Charts exist only where the report carries a **measured series**: at least
`MIN_SERIES_SAMPLES = 2` real samples of the same named quantity — thermal
samples collected over the bounded load, repeated benchmark samples, a battery
capacity series taken over time. Nothing is interpolated, smoothed,
extrapolated, trend-fitted or spaced on an invented axis; a single sample is a
measurement, not a series, and gets no chart. Non-finite samples are dropped.
Displayed sample values keep their round-trip precision, because rounding
78.25 to 78.2 would publish a different number than the device reported.

When no series exists, the report prints `NO_SERIES_MARKER`
(`"no measurement series available"`). An empty chart frame is a lie about
coverage; a sentence is not.

## Format details

| Format | Carries | Notes |
|---|---|---|
| JSON | Full structured report, outcomes with evidence references, assessment, coverage, confidence, `simulation` flag | The canonical form the fingerprint covers. |
| HTML | Bilingual Arabic/English, RTL, QR code to the local verification path, status symbols as well as colour | Served under a strict `sandbox` CSP when it is opened from the console (`CSP: sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:`); script, forms and navigation are blocked. |
| CSV | One row per outcome, English headers | Leading spreadsheet formula triggers (`=`, `+`, `-`, `@`, tab, CR and whitespace variants) are prefixed with `'`; ordinary numeric negatives are preserved, and quoting is retained. |
| PDF | Print-ready layout with the ZeidexSoft attribution | The native `printpdf` path is English-oriented; shaped scripts (Arabic and friends) are correct only through headless Chromium, and the writer records which edition actually ran instead of claiming shaped output. |
| XLSX | Organised sheets, frozen headers, filters, column widths | No formulas, pivot tables or conditional formatting beyond real values; it is a data workbook, not an analysis template. |

Every format states the software version, generation timestamp, and the
explicit `simulation` flag, so a simulated inspection can never be mistaken for
a hardware run.

## Verification instructions

```bash
# Integrity, evidence chain and manifest of a stored report
devicelab verify <report.json>
```

`VERIFIED` means the fingerprint recomputed from the file matches the stored
one, the evidence chain linked by SHA-256 is intact over `N` records, and the
evidence manifest matches. It means nothing about who produced the report and
nothing about hardware correctness.

The QR code encodes a **local** verification URI, not a cloud lookup. No online
verification service exists, and no device data is uploaded.

## Known limits

- Report signing is engine-tested but publisher-unverified (see above).
- Shaped-script PDF depends on Chromium and an installed font; the fallback is
  recorded, not hidden.
- XLSX has no formulas or pivots.
- Serial numbers are redacted in database output; a caller that prints the raw
  `SystemInfo` can expose them, the CLI does not.
- No charts beyond the real measured series listed above, and no reference
  benchmark data to compare against.