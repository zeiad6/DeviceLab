# Plugin sandbox design

Status: decision record for the `engineering/devicelab-complete-audit` branch, date 2026-12-09.
Scope: `crates/plugin-api`. This document records a **feasibility decision**; it is not a
security certification and it does not claim that plugins are sandboxed.

## 1. Decision

| Area | Status | Evidence in this branch |
|---|---|---|
| Manifest verification (API version, entrypoint SHA-256, Ed25519 signature) | `IMPLEMENTED` (pre-existing, unchanged) | `TrustStore::verify`, 8 tests, all pre-existing and still passing |
| Manifest-level capability and permission model | `IMPLEMENTED` (this change, additive, no new dependency) | `Capability`, `CapabilityPolicy`, `granted_capabilities`, `TrustStore::verify_with_capabilities`, 15 new tests |
| Plugin **execution** — in-process, WASM/WASI, or any sandboxed runtime | `NOT_IMPLEMENTED` | no execution code exists in this crate; see §6 |
| Runtime enforcement of a capability against a running plugin | `NOT_IMPLEMENTED` | declarations are parsed and policy-checked only; nothing loads or runs a plugin |
| Revocation, expiry, trust-root rollover, tiering of plugin publishers | `NOT_IMPLEMENTED` (out of scope this round) | — |

**Chosen approach for this round: manifest-level capability declarations with a default-deny
host policy, and no sandbox runtime.** A plugin that declares nothing gets nothing; a plugin that
declares a capability gets it only if the host policy grants that exact capability, in the same
signed form. The declaration is covered by the signature, so a third party cannot add power to a
signed plugin.

## 2. What the verification layer already does (verified by reading `crates/plugin-api/src/lib.rs`)

Implemented before this change:

- API compatibility: plugin major must equal host major, plugin minor must not exceed the host's.
- Entrypoint integrity: SHA-256 of the entrypoint bytes must equal the manifest value.
- Authenticity: Ed25519 signature over the canonical (key-sorted, whitespace-free) JSON of the
  manifest minus `signature`, verified against every key in the local trust store.
- Helpers: `sign_manifest`, `signing_bytes`, `TrustStore::from_hex_keys`, `key_fingerprint`
  (SHA-256 of the key, used for log lines so keys are never printed).

Assumed but not implemented (honest gap list): execution of any kind, revoking a key after a
plugin was published, expiry/validity windows, backdating protection, any binding between a
manifest and the filesystem layout of the plugin folder, and enforcement of anything the manifest
declares. Manifest capabilities are *intent*, checked at load time; they are not a security
boundary until a runtime enforces them.

## 3. Capability model added in this round (no new dependency)

Design constraints that were honoured:

- **Additive.** One new optional field, `PluginManifest::capabilities`, with
  `#[serde(default, skip_serializing_if = "Vec::is_empty")]`. Old manifests parse unchanged, and
  an empty list is *omitted from the signed bytes*, so a manifest signed before this field
  existed still verifies. Proven by `legacy_manifest_without_capabilities_still_verifies`, which
  builds the pre-change JSON by hand and signs it.
- **Default-deny.** `CapabilityPolicy::default()` grants nothing. Absent, empty or unparseable
  declarations grant nothing; a declared capability that the policy does not grant is an error
  (`CapabilityNotGranted`), not a silent skip.
- **Strictly validated.** `Capability::parse` accepts only `<kind>` or `filesystem.read:<relative-path>`
  with a closed kind set (`measurement.read`, `network`, `process`, `filesystem.read`). Rejected:
  unknown or wrong-case kinds, empty strings, scopes on unscoped kinds, missing scopes, absolute
  paths, `..`/`.` path components, `//`, trailing `/`, backslashes, NUL and control characters,
  strings over 128 bytes, and manifests declaring more than 16 capabilities.
- **Signing still gates everything.** Capability checks run only after `TrustStore::verify`
  succeeds, inside `TrustStore::verify_with_capabilities`, so the order remains
  API version → entrypoint hash → signature → capabilities.
- **New failure paths are explicit.** `PluginError` gained `UnknownCapability`,
  `MalformedCapability`, `CapabilityTooLong`, `TooManyCapabilities`, `CapabilityNotGranted`, each
  with a test that reaches it.

What this does **not** do: it does not confine the entrypoint. If a future runtime ever runs
plugins, it should consume exactly this grant set (`Vec<Capability>` from
`verify_with_capabilities`) and refuse to start a plugin with an ungranted requirement.

## 4. Options evaluated (and why they are not in this round)

Every figure below is either read from this repository or is explicitly marked as upstream-reported
and unverified. No dependency was installed to evaluate this, and **no dependency was added**:
`crates/plugin-api/Cargo.toml` is untouched and its `Cargo.lock` entry is unchanged, so the default
binary, the aarch64 release build and the existing test suite are unaffected. (The lock file did
change during this session — `devicelab-reporting-engine` gained `ed25519-dalek` — but that edit
belongs to another agent.)

### 4.1 `wasmtime` + `wasmtime-wasi` (Bytecode Alliance, Apache-2.0)

Costs. Pulling Crane/`wasmtime` in transitively adds a large dependency tree (`wasmparser`,
`wasm-encoder`, `wasi-common`/`wasi`, `cap-std`, `rustix`, `object`, `gimli`, `regalloc2`, …),
roughly two orders of magnitude more source than this crate; upstream release notes have
historically reported a several-megabyte (release, unstripped) footprint growth for an embedder,
and users typically strip or LTO it back down. This was **not measured here** — no network access
in the audit environment, and installs were forbidden before the evaluation was written.
Maintenance: a new major engine in the bill of materials with its own security advisories, a
published MSRV well above DeviceLab's 1.89 (must be re-checked at adoption; unverified today),
and an aarch64 target that is supported but whose Cranelift path needs its own CI build to prove.
Cargo supports gating it behind an optional `wasm` feature, which would keep the default build
and tests clean — but it would also fork the security story, because the default binary would be
shipped without the one mechanism that is supposed to make plugins safe.

Guarantees: a real CPU-and-memory-level sandbox, deterministic fuel/fuel-metering, WASI
capability-style preopened directories, and a widely audited code base (it is the runtime behind
several serverless and edge products).

Does not guarantee: a plugin's device access beyond what the host deliberately maps in; the
plugin ABI itself (DeviceLab has none yet); throughput for measurement plugins that need raw
syscalls; or any protection against a malicious *policy*. WASI also does not give a plugin
bluetooth/USB/hardware access, which is the whole point of this product — the sandbox would be
solving a problem the product does not have while adding a large attack surface of its own.

### 4.2 `wasmer` and `extism`

Costs. `wasmer` (MIT / Apache-2.0, dual-licensed upstream) is comparable to `wasmtime` in
dependency weight and has had a slower release cadence, with several engine backends to pick from
and choose between (LLVM vs Cranelift vs singlepass) — an extra decision with no clear winner for
a hardare-inspection tool. `extism` (license: BSD-3-Clause per upstream; re-verify before
adoption) adds a plugin *language SDK* (it expects plugins built against the Extism PDK) and
would decide the plugin ABI for us, which is a product decision, not a technical one. Both are
again gate-able behind a feature but have the same "two binaries" split as §4.1.

Guarantees: isolation and ABI SDKs.

Does not guarantee: DeviceLab has not defined a plugin ABI, a language, or a runtime contract.
Adopting a runtime before the contract exists would freeze the contract into whichever engine we
picked, which is backwards.

### 4.3 Pure manifest capability declarations, no execution

Costs: ~250 lines of Rust, zero new dependencies, zero build-time and binary-size impact, no CI
matrix change. This is what was implemented in §3.

Guarantees: the *declared* intent of a plugin is signed, machine-checkable, closed-world and
default-deny; a future enforcement point has a canonical, already-authenticated grant set to
enforce; audit logs can state exactly what a publisher claimed.

Does not guarantee: isolation. Nothing stops a plugin, once something runs it, from doing anything
the OS permits. Therefore this round's status for execution is `NOT_IMPLEMENTED`, not
"implemented, capability-based".

### 4.4 Native process isolation (spawn + seccomp/pledge/landlock/rlimits)

Feasibility, assessed honestly: the mechanics work on Linux today — `no_new_privs`, an empty
capability set, `prlimit` for address space and file descriptors, a seccomp filter (hand-written
via `prctl`/`seccomp` or via `libseccomp`, which is a new C dependency and a new build step), and
optionally Landlock (Linux 5.13+; available on aarch64) for filesystem confinement — with the
plugin run as a separate executable, argv-only, output-capped, with a timeout. Costs: a host
subprocess boundary and an IPC protocol (the plugin has no ABI yet), a large amount of
platform-specific unsafe-free-but-syscall-heavy glue, and per-distro behaviour for seccomp filter
syntax and Landlock ABI versions. Portability: pledge is OpenBSD-only and does not exist on
Linux, macOS or Windows; seccomp and Landlock are Linux-only. DeviceLab already ships
`adapters/linux`, `adapters/macos` and `adapters/windows`, so a Linux-only confinement mechanism
would make the plugin story platform-dependent in a way the rest of the product is not, and a
Windows/macOS build would silently have no plugin isolation at all.

Guarantees: kernel-level MAC for a child process, real resource caps, no new language runtime.

Does not guarantee: any shared-state safety inside the plugin's own process, cross-platform
consistency, or a maintainable ABI — and it is the most code of the three options for the least
product value, because a plugin still needs a documented ABI before it can be executed at all.

## 5. Decision and migration path

Implement capability *declarations* now (done, §3) and defer every execution mechanism
(`NOT_IMPLEMENTED`) until three preconditions exist, in this order:

1. A plugin ABI and language contract (what a plugin calls, in and out). Nothing can be sandboxed
   before there is something to sandbox.
2. A host-side launch policy (CLI flag/config source) naming granted capabilities, so §3's
   `CapabilityPolicy` is driven by user configuration instead of test code.
3. A choice of execution mechanism against the criteria in §4 — the decision must then be taken
   with the measured cost of that engine on this workspace, not with the upstream figures quoted
   here, and behind an optional cargo feature so the default binary and tests stay as they are.

If a WASM runtime is chosen later, the migration path is mechanical: the manifest field stays,
`verify_with_capabilities` stays, and the returned `Vec<Capability>` becomes the input to the
runtime's preopen/allow lists. If native process isolation is chosen, the same grant set becomes
the seccomp/Landlock/rlimit configuration. In both cases the pre-open work in this round is what
makes that configuration trusted, because it is signed.

## 6. Explicit statement of what is absent

**Plugin execution is absent.** `crates/plugin-api` verifies identities and integrity and now
parses declared capabilities; it does not load, run, sandbox, `dlopen`, spawn or otherwise execute
any plugin code, in-process or otherwise. Any claim that DeviceLab plugins are sandboxed today
would be false. The capability model in §3 is a prerequisite and an audit aid, not a sandbox.

## 7. Verification performed on this change

All commands run in `/root/Downloads/DeviceLab` on branch `engineering/devicelab-complete-audit`,
on the aarch64 host, with the workspace `Cargo.lock` in use (`--locked`):

- `cargo test -p devicelab-plugin-api --locked` → 23 passed, 0 failed (8 pre-existing, 15 new).
- `cargo fmt --all -- --check` → clean (no file outside `crates/plugin-api/src/lib.rs` was
  reformatted by the `cargo fmt --all` run; the check flagged only this crate's own file).
- `cargo clippy -p devicelab-plugin-api --all-targets --locked -- -D warnings` → clean.
- `cargo test --workspace --locked` → 298 passed, 3 failed, measured at 2026-12-09 while other
  agents were mid-edit on the same tree. All 3 failures are in `devicelab-reporting-engine`
  (`charts::tests::repeated_measured_samples_render_a_chart`,
  `publisher::tests::claim_bytes_are_canonical_and_escaped`,
  `publisher::tests::tampered_report_hash_in_the_envelope_still_fails_the_crypto`), a crate that
  does not depend on `devicelab-plugin-api`. `devicelab-plugin-api` itself: 23 passed, 0 failed.
  Two earlier full-workspace runs during the same window could not complete because that crate did
  not compile (its new `publisher.rs`/`charts.rs` were being written); they were re-run, not
  worked around. The pre-change baseline for the whole workspace was 317 passed, 0 failed.
- `python3 scripts/check-docs.py` → clean.
- `git diff --check` → clean.
- No dependency was added: `git diff Cargo.lock` contains only `devicelab-reporting-engine`
  gaining `ed25519-dalek`, added by another agent; `crates/plugin-api/Cargo.toml` and the lock
  entry for `devicelab-plugin-api` are untouched. My changes are confined to
  `crates/plugin-api/src/lib.rs` and this new document; the other modified files in the working
  tree belong to concurrent agents on other crates.