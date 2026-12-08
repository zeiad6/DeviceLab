# Invention disclosure / defensive publication

Date: 2026-12-08
Author: ZeidexSoft (https://zeidexsoft.com)
Licence: Apache-2.0 (see `LICENSE`)

This document records mechanisms implemented in DeviceLab `0.3.0` so that they
are publicly dated. It is a defensive publication, not a patent application.
No patent search was performed, and no claim is made that any element is
globally novel. Several elements are individually known; the disclosure is
about the specific combinations and refusal rules.

## 1. Evidence-gated narrative composition

**Problem.** A language model writing about a diagnostic report can invent
findings, tests, percentages or a repair verdict, and the prose looks
authoritative.

**Mechanism.** The deterministic engine produces an *evidence package*: a
closed, serialisable projection of the report containing every finding id,
test id, supported percentage and the repair verdict. The model is asked for a
fixed JSON narrative shape that cites those ids. Before the narrative is
accepted, a validator checks:

- every `finding_id` exists in the package;
- every `test_id` exists in the package;
- every percentage in free text is within ±1.0 of a percentage present in the
  package;
- `recommend_repair` equals the package value exactly;
- banned absolute phrases are absent when the package contains a failure;
- schema, section count and length limits hold.

On rejection, the validator returns the full violation list, which is fed back
as a repair prompt for exactly one more attempt. A second failure, a transport
error or an absent model yields a deterministic fallback narrative, and the
composition records `source`, `attempts`, `model` and warnings. The fallback is
not an error path: the command exits 0 with an honest, usable narrative.

**Why it matters.** The model cannot promote a component, invent a measurement
or overturn the repair decision. The worst it can do is write poor prose from
true facts, or be discarded.

**Prior art note.** Constrained decoding, JSON schema validation and
retrieval-grounded generation are known. The disclosed combination is the
*closed evidence package as the sole allow-list*, the explicit
verdict-equality rule, the percentage allow-list derived from measurements,
and the one-repair-then-fallback protocol with provenance recorded in the
output.

## 2. Status-honesty diagnostic model with provisional grading

**Problem.** A diagnostic tool that treats "not measured" as "healthy" reports
a false all-clear, especially on locked-down platforms.

**Mechanism.** Every planned test carries one of six statuses: `PASS`, `FAIL`,
`WARNING`, `NOT_AVAILABLE`, `NOT_TESTED`, `INCONCLUSIVE`. Only `PASS` counts as
success. Health, coverage and confidence are three separate numbers; critical
failures cap the score (59) and critical warnings cap it (79); below 50%
coverage the grade is labelled *provisional* in JSON and HTML. Simulator runs
carry `simulation: true` and a visible banner. Missing data includes the
underlying reason (denied path, absent driver, timeout).

**Why it matters.** The report cannot show 100/100 on a device where two tests
ran, and an operator can see what was not measured.

**Prior art note.** Coverage/confidence reporting and three-axis scores exist in
other tools. The disclosed element is the status vocabulary coupled to hard
score caps plus the provisional label as a machine-readable field.

## 3. Verify-before-parse update manifest with channel floors

**Problem.** Update clients often parse untrusted metadata before checking its
signature, and may accept a higher-risk channel or a migration-skipping jump.

**Mechanism.** A detached Ed25519 signature covers the exact bytes of the
manifest file. The client reads the bytes, verifies the signature, and only
then parses JSON. The signed manifest pins each artifact's SHA-256 and exact
byte length. Selection is channel-aware (stable < beta < nightly, a client only
accepts at or below its own level), strictly non-downgrading, and blocked by an
optional `minimum_from` floor that is reported as a distinct outcome (exit 11)
rather than silently skipped. Release URLs must be absolute HTTPS. If no public
key is pinned in the build, verification fails closed with a usage error rather
than accepting anything.

**Why it matters.** Malformed or hostile metadata never reaches the
deserialiser before trust is established, and a client on stable cannot be
talked into a nightly build by a higher version number.

**Prior art note.** Signed manifests, hash pinning and staged rollout channels
are widely used (TUF, Sparkle, Omaha). The disclosed combination is the
explicit verify-bytes-before-parse ordering, the per-release migration floor as
a first-class outcome, and the fail-closed "no pinned key" behaviour in a
self-hosted verifier.

## 4. Dual PDF path for shaped scripts

**Problem.** A pure-Rust PDF writer with a standard font cannot shape Arabic;
a browser print path produces correct Arabic but depends on an external
binary.

**Mechanism.** The report writer exposes `render_pdf_preferred`: it uses
headless Chromium (`--headless --print-to-pdf`) when available for
bilingual/shaped output, and falls back to a native printpdf document otherwise.
The result records which path ran and why, instead of silently degrading.

**Prior art note.** Browser-based PDF generation is common. The disclosed
element is the *preference with recorded provenance* inside a report writer
that otherwise emits pure-Rust PDFs.

## 5. Reproducible capture contract for headless UI screenshots

**Problem.** Headless screenshots of animated interfaces capture entrance
transitions at partial opacity, producing images that do not represent the
settled UI.

**Mechanism.** The capture script passes
`--force-prefers-reduced-motion` together with
`--run-all-compositor-stages-before-draw`, and the UI disables transitions
under `prefers-reduced-motion: reduce`. Captures are made per theme and locale
through URL parameters (`?theme=`, `?locale=`).

**Prior art note.** Both flags are documented Chromium options. The disclosed
element is the pairing as a screenshot truthfulness contract for an animated
dashboard.

## 6. Benchmark plausibility guards

A benchmark harness counts completed iterations rather than derived values, and
rejects results above 1e12 Mops/s or 1e10 MFLOP/s as measurement errors. This
was added after a real bug produced 4.6e20 Mops/s. The guard is simple, but it
is the reason the bug could not ship silently.

## 7. Resumable hash-pinned acquisition with a guarded portable install

**Problem.** A resumable download can append bytes from a different or
tampered response; an installer can turn an archive into a path-traversal,
link or decompression-bomb primitive; a half-written pointer can leave a
machine with no active version.

**Mechanism.** One downloader serves model weights and release artifacts. It
writes `<file>.part`, resumes with a range request, hashes the complete file,
and renames it into place only when both the pinned byte length and SHA-256
match; a mismatch deletes the file rather than leaving corrupt bytes. The
installer hashes the archive against the signed manifest entry again before
touching the install root, then extracts with explicit guards: no absolute
paths, no `..`, no links or device nodes, at most 4,096 entries and 512 MiB of
expanded output, and a required `devicelab` file at the root. It writes
`versions/<version>/` and rewrites `install.json` atomically; the previous
version is kept for an explicit rollback, and a failed history write restores
the in-memory state.

**Why combined.** Each guard is individually known. The disclosure is the
combination of a single acquisition policy shared by two artifact classes, a
second hash check at install time, the archive-shape allow-list, and an atomic
active-version pointer that keeps the previous version usable.

## Statement

These mechanisms are published to establish a public date and to keep them
free for use under Apache-2.0. There is no pending application, no exclusivity
claim, and no assertion that the combinations are patentable. Corrections or
prior-art pointers are welcome via the project's issue tracker or the contact
in `Cargo.toml`.
