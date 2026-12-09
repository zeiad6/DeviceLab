# Git, branch and release audit

Snapshot date: 2026-12-09. Working branch: `engineering/devicelab-complete-audit`.
This file resolves the "git state contradiction" question from the 0.4 mission:
which revision is on `main`, which revisions are only local, what was pushed, what
GitHub Actions actually verified, and what remains blocked.

All statements below were produced by commands executed in this repository at
snapshot time. Nothing here is inferred from README prose alone.

## Remote and local topology

| Ref | Revision | Local | Remote | Meaning |
|---|---|---|---|---|
| `main` | `9018fe8b6411ba9ce501c8373d96e7248574ecf7` | yes | yes | Protected base branch; content of DeviceLab **0.3.0** |
| `feat/0.3-instrument-console` | `9018fe8b6411ba9ce501c8373d96e7248574ecf7` | yes | yes | **Merged** into `main` by pull request #1; no commits ahead of `main` |
| `engineering/devicelab-complete-audit` | `a72bb8477269e3b271b47fba69e77f8e2607e4d9` | yes | yes | Current work branch; pull request #3 |
| `dependabot/github_actions/github-actions-ed0ebdba5a` | (dependabot base) | no | yes | Pull request #2, untouched by this mission |

- Local HEAD == remote `engineering/devicelab-complete-audit` (verified with
  `git ls-remote`). Working tree clean; single worktree; no uncommitted changes.
- `git merge-base origin/main HEAD` == `origin/main` commit, i.e. the branch is a
  linear, fast-forwardable set of 5 commits on top of `main`.
- No tags: `git tag --list` returns nothing.
- No GitHub Releases: `gh release list` returns nothing.
- No `force-push` and no history rewriting occurred in this mission; all branch
  updates were ordinary `git push` fast-forwards.

## Resolution of the documentation contradiction

Earlier `docs/STATUS.md` and `docs/KNOWN-LIMITATIONS.md` stated that the 0.3
branch was unpushed and its GitHub Actions results were unverified. That is no
longer true and was corrected in commit `a72bb84` (`docs: reconcile verified PR
status`). Current state:

- 0.3.0 instrument console, local AI runtime, updater, packaging and pinned CI
  are **on `main`** through merged PR #1, so there is no contradiction between
  README's 0.3.0 claims and repository state.
- The 0.3.0 branch `feat/0.3-instrument-console` is fully merged:
  `git log origin/main..origin/feat/0.3-instrument-console` returns nothing and
  `git branch --contains origin/feat/0.3-instrument-console` lists `main` and the
  engineering branch.
- Current verification evidence refers to PR #3, whose head is pushed and whose
  checks were observed on GitHub.
- `grep` over the living docs now returns **no** stale "branch was not pushed" /
  "not observed on GitHub Actions" statements.

## What GitHub Actions has actually verified

On PR #3 head `a72bb8477269e3b271b47fba69e77f8e2607e4d9`, `gh pr checks 3` returned
`CHECKS_EXIT=0` with **10/10 checks passed**:

1. `Format, lint and test (Linux)`
2. `Compile check (windows-latest)`
3. `Compile check (macos-latest)`
4. `Linux packages and SBOM`
5. `Dependency and licence audit`
6. `Dependency advisories and policy`
7. `Secret scan`
8. `Evidence grounding without a model`
9. `Links and screenshot inventory`
10. `SonarCloud Code Analysis` — quality gate `OK`, 0 open issues, hotspot review 100

Interpretation boundary, stated explicitly:

- `Compile check (windows-latest)` / `Compile check (macos-latest)` prove
  **compilation only**. They are not Windows or macOS hardware verification and
  not native-package verification.
- `Linux packages and SBOM` verifies package contents, checksums and SBOM on CI.
- `SonarCloud` is automated static analysis, not an independent security audit.

## What is not published and why

| Item | State | Reason |
|---|---|---|
| Production update trust key | `BLOCKED_WITH_REASON` | `crates/update-engine/keys/trust.json` has `public_key: null`; owner must generate an Ed25519 key offline and pin the public half. No private key exists in this repository and none was created here. |
| `RELEASE_SIGNING_KEY` | not configured | Owner secret; must never be committed or logged. |
| Signed GitHub Release | not published | `release.yml` has not been run; publication requires all gates + owner approval. |
| Windows/macOS/Android/iOS/bootable packages | `NOT_IMPLEMENTED` | No real hardware validation and no native installer work; creating one would be a false support claim. |
| Stable version tag | not created | Version follows verified completion, not a target number. No tag or release bump was made. |

## Decided engineering position

1. `main` is the authoritative baseline and must not be pushed to directly.
2. No release is tagged or published until the blocked items above are resolved
   and the owner explicitly authorizes publication.
3. PR #2 (dependabot actions update) is left for the owner; it was not modified.
4. PR #3 stays open and is not merged in this mission.
5. No branch is created or force-pushed; no history is rewritten.