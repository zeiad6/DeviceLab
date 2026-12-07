# Contributing

## Non-negotiable project rules

1. **No fake implementations.** A function that pretends to read hardware is a
   bug, even if it compiles.
2. **No placeholders in a stable release.** Unfinished work is either behind an
   explicit `NOT_AVAILABLE`/error path or absent.
3. **No silent test failures.** A test that cannot run must be reported with a
   `DL-E-*` code and a coverage impact.
4. **No unverified hardware claims.** A platform is supported only after a real
   run is recorded in `docs/COMPATIBILITY.md`.
5. **No unsafe code.** The workspace forbids it.
6. **No new dependency without a licence and maintenance check.**
   `cargo-deny` must pass.
7. **Never treat `NOT_AVAILABLE` or `NOT_TESTED` as a pass.** This applies to
   code, tests and documentation.

## Before sending a change

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check        # if cargo-deny is installed
```

A change is ready when:

- every new behaviour has at least one test;
- every new failure path has a documented error code or an explicit
  `NOT_AVAILABLE` reason;
- public items have doc comments explaining the contract;
- the docs that describe behaviour are updated in the same change
  (`docs/TEST-METHODOLOGY.md`, `docs/STATUS.md`,
  `docs/KNOWN-LIMITATIONS.md`).

## Adding a diagnostic test

1. Add a `TestDefinition` with a stable `id`, bilingual names, component, mode,
   estimate, timeout, risk and privilege flag.
2. Implement `DiagnosticTest`; read hardware only through `HardwareProvider`.
3. Include evidence for every verdict, or an explicit note when no evidence can
   be captured.
4. Return `NOT_AVAILABLE` when the data source is missing; never return `PASS`.
5. Add tests for the PASS, FAIL/WARNING and missing-data paths.
6. Document the threshold and its source in `docs/TEST-METHODOLOGY.md`.

## Adding a platform adapter

Implement `HardwareProvider`. Do not add OS APIs to the engine or the tests.
Return `HalError::unsupported` for sources the platform cannot expose. Record
the real-hardware run in `docs/COMPATIBILITY.md` before calling the adapter
supported.

## Commits and releases

Use conventional commit prefixes (`feat:`, `fix:`, `docs:`, `test:`,
`refactor:`, `chore:`). Keep the change honest: if part of a feature is not
implemented, say so in the description and in `docs/STATUS.md`.
