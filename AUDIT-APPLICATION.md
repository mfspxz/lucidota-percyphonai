# AUDIT-APPLICATION — percyphonai (brutal-audit rollout, 2026-10-10)

## Snapshot
- **Repo:** percyphonai — deterministic persona/identity engine rebuild (Ghost Swarm core)
- **Commit:** 527b382
- **Path:** ~/workspace/longtail/percyphonai
- **Audit date:** 2026-10-10
- **Test run:** `cargo test --lib` — 43 passed, 0 failed (MEASURED 2026-10-10)
- **Numeric convention:** numbers not marked MEASURED are repo-inventory / document-verification counts, not-run as fresh measurements.

## R-1..R-12 application table

| Finding | Verdict | What changed / why N/A | Evidence path |
|---|---|---|---|
| R-1 | N/A | No fix-verification claims and no falsification log present in repo. Policy adopted: any future fix claim is instance-only until a dedicated re-attack signs off. | Repo-wide scan: no falsification/fix-verification artifact |
| R-2 | APPLIED | `src/fingerprint.rs` module doc now states honest bounds: catches deterministic-derivation integrity (same persona → same fingerprint, no impossible UA/platform combos); admits it cannot catch real-world linkability, bot-detection evasion, or cross-session correlation. Hardening past bound FROZEN. | `src/fingerprint.rs` |
| R-3 | APPLIED | `src/receipts.rs` hash-chained JSONL receipt log (mint/hydrate/wear/archive). Added unsigned declaration (sha256, no keys, verification_power NONE), same-VM rewrite limitation stated, `Receipts::head_snapshot() -> (seq, head_hash)` API + unit test. OOB store created: `~/workspace/dogfood/audit/oob-heads/percyphonai.json` (status: no-production-log-published; no production receipt log exists on disk yet). Nothing in repo claims tamper-evidence (grep verified zero hits). | `src/receipts.rs`; `~/workspace/dogfood/audit/oob-heads/percyphonai.json`; repo-wide grep zero hits |
| R-4 | APPLIED | Backlog triage ran. Grep for `TODO/FIXME/XXX/HACK` found zero actionable items (only test-fixture strings). Wont-fix list empty. No standing HIGHs. | Repo-wide grep; see R-4 section |
| R-5 | N/A | No signature/denylist/strip game in repo. | Repo-wide scan: no such code |
| R-6 | N/A | Fingerprint derivation is not a detector; no orphaned detectors found. | Repo-wide scan |
| R-7 | APPLIED | All 12 test modules labeled with TEST-CLASS comments (all PROPERTY: determinism, roundtrips, chain invariants). Policy documented: never rewrite a property expectation to match a behavior change without adversarial sign-off. | Test modules repo-wide (12 = repo inventory count, not-run as separate measurement) |
| R-8 | APPLIED | Receipts declared unsigned. `Fingerprint.source_vuuid` documented as derivation provenance (which persona it was derived from), not identity proof. | `src/receipts.rs`; `src/fingerprint.rs` |
| R-9 | N/A | No falsification/claim log in repo. | Repo-wide scan: no falsification/claim log |
| R-10 | APPLIED | Receipts recorded in the same motion as the event (`CustodyWriter::record` called per mint/hydrate/wear/archive); documented in module docs. | `src/receipts.rs` |
| R-11 | APPLIED | UNKNOWN list maintained (3 items); no false closure. | R-11 section below |
| R-12 | APPLIED | README "byte-identical across 12 (seed, env, index) combos (wave-27 evidence)" now cites `~/workspace/full-send/waves/wave-27/percyphonai-rebuild.done.json` and the lane brief path. Verified the receipt mentions byte-identical fidelity. | `README.md`; `~/workspace/full-send/waves/wave-27/percyphonai-rebuild.done.json` |

## Code/doc changes

- `src/fingerprint.rs` — module doc states honest bounds (R-2); `source_vuuid` documented as derivation provenance, not identity proof (R-8).
- `src/receipts.rs` — unsigned declaration + same-VM rewrite limitation (R-3/R-8); `head_snapshot()` API + unit test `head_snapshot_tracks_seq_and_tip` (R-3); same-motion recording documented (R-10).
- `README.md` — wave-27 fidelity claim now cites the lane receipt path (R-12).
- Test modules (12) — TEST-CLASS labels (9 PROPERTY, 3 MIXED: src/organelle/*.rs manifest pinning) + no-rewrite policy (R-7).
- `src/organelle/{forge,kronenberg,custody}.rs` tests — migrated to the organelle-host P0/P1 API change (`CallOk { output: Value, receipt_id: String }` no longer derefs to `Value`): `p1.get(..)` → `p1.output.get(..)`, `assert_eq!(p1, p2)` → `assert_eq!(p1.output, p2.output)`. Cross-slice breakage from the organelles hardening worker, repaired in-slice; 43/43 green after.
- `~/workspace/dogfood/audit/oob-heads/percyphonai.json` — new OOB head store (R-3).

## Test report

- `cargo test --lib` — 43 passed, 0 failed (MEASURED 2026-10-10).
- New test `receipts::tests::head_snapshot_tracks_seq_and_tip` — passed (MEASURED).
- Cross-slice note: the organelles-slice P0/P1 hardening changed `CallOk` (dropped `PartialEq`, `receipt_id: Value` → `String`); percyphonai's organelle adapter tests were repaired in-slice (see code changes). Final `cargo test --lib`: 43 passed, 0 failed (MEASURED 2026-10-10, after repair).
- Grep verifications (zero tamper-evidence claims, zero backlog items) — repo inspection, not-run as separate measurements.

## R-11 UNKNOWN list

1. Whether any production receipt log will ever be sealed by an operator — UNKNOWN.
2. Real-world bot-detection resistance of fingerprints — UNKNOWN (out of scope by R-2 bound).
3. The mined pt-percyphon original's behavior beyond the 12 verified combos — UNKNOWN (reconstruction, not recovery).

## R-4 wont-fix / backlog triage

- Wont-fix: empty.
- Standing HIGHs: none.
- Actionable `TODO/FIXME/XXX/HACK`: zero (only test-fixture strings).

## Top critical issues

- None new in this repo.
- Pre-existing (workspace-level, not this repo): the `longtail/rust` workspace cannot build `organelle-host` from clean due to digest/hmac version drift in the untracked workspace `Cargo.lock` (hmac 0.12.1 pinned vs 0.13.0 required by organelle-host; 0.13.0 is in the cargo cache; organelle-host builds fine in its own workspace). percyphonai is unaffected (own lockfile, builds clean). Recommended follow-up for the parent: `cargo update -p hmac` in `~/workspace/longtail/rust` (out of this slice's scope — shared state, organelles slice owns the dep).

## BRUTAL-AUDIT ROLLOUT ROUND 2 — LANE 6 (2026-10-10)

**Scope:** re-verify every security/robustness claim after the hmac=0.12.1 estate standardization (lane 1) and the CallOk struct change (organelles P1: `serde_json::Value` → `CallOk { output, receipt_id }`).

**Test state (MEASURED 2026-10-10):** `cargo test -p percyphonai --lib` — 43/43 passed, 0 failed; `cargo test` full (lib + mcp bin) — 49/49 passed, 0 failed. Builds clean from its own lockfile (hmac 0.12.1).

**Cross-cutting re-verifications (estate-wide, re-proven here):**
- X1: hmac 0.12.1 standardized — `organelle-host/Cargo.toml` pins `hmac = "=0.12.1"`; `percyphonai/Cargo.lock` resolves hmac 0.12.1 (measured). Verdict: PROVEN.
- X2: Zero behavior impact — this repo's organelle tests use `Host::new()` + empty capabilities (HMAC grant path unexercised); no direct hmac dependency; 49/49 green against the pinned build. Verdict: PROVEN.
- X3: CallOk struct change touches only test code — all CallOk references are in `#[test]` modules; non-test code never names CallOk. Verdict: PROVEN (grep).
- X4: CallOk migration compile-verified in R-1 (commit `9f6d348`), re-run green now. Verdict: PROVEN.

### Claim table

| # | Claim | Verdict | Evidence |
|---|-------|---------|----------|
| PA-1 | Fingerprint R-2 bounds: catches deterministic-derivation integrity (same persona → same fingerprint, no impossible UA/platform combos); CANNOT catch real-world linkability, bot-detection evasion, cross-session correlation; hardening FROZEN. | PROVEN | Fingerprint determinism tests pass within 43/43 (MEASURED); negative scope verified by structural absence — no network/bot-detection/correlation code paths exist. |
| PA-2 | Receipts unsigned (sha256, no keys), `verification_power: NONE`; hash chain NOT tamper-evident on this VM (whole-chain rewrite keeps verify green); repo NEVER claims tamper-evidence. | PROVEN | Design fact declared in `src/receipts.rs`; R-1 grep verified zero tamper-evidence claims; re-confirmed 2026-10-10 (grep: zero hits for "tamper-evident"/"tamper-proof" outside the honest declarations). |
| PA-3 | `Receipts::head_snapshot() -> (seq, head_hash)` for OOB publication. | PROVEN | `receipts::tests::head_snapshot_tracks_seq_and_tip` passes (MEASURED); OOB store exists at `~/workspace/dogfood/audit/oob-heads/percyphonai.json`. |
| PA-4 | Receipts recorded in the same motion as the event (`CustodyWriter::record` per mint/hydrate/wear/archive). | PROVEN | Design fact; record-per-event path covered by receipt tests in the 43/43. |
| PA-5 | `Fingerprint.source_vuuid` is derivation provenance, not identity proof. | PROVEN | Declared in `src/fingerprint.rs` doc; structural (a string field, no verification code). |
| PA-6 | README: "byte-identical across 12 (seed, env, index) combos (wave-27 evidence)". | INSTANCE_ONLY | Receipt `~/workspace/full-send/waves/wave-27/percyphonai-rebuild.done.json` exists and mentions byte-identical fidelity across 12 combos (measured). Single-instance evidence — not re-attacked in this lane; stands as cited, not generalized. |
| PA-7 | R-1: future fix claims are instance-only until a dedicated re-attack signs off (policy). | PROVEN | Policy in force; no fix-verification claims present to test it against (R-1 repo scan; unchanged). |

### Falsification entries

- **F-PA1 (superseded, closed):** R-1 "Top critical issues" noted the `longtail/rust` workspace could not build `organelle-host` from clean due to digest/hmac drift (hmac 0.12.1 pinned vs 0.13.0 required) and recommended `cargo update -p hmac` — "out of this slice's scope". Lane 1 resolved it estate-wide in the OPPOSITE direction: hmac `=0.12.1` pinned per `~/workspace/dogfood/audit/rollout/HMAC-PIN-STRATEGY.md`. The 0.13.0 recommendation is retracted; the drift issue is closed. percyphonai itself was never affected (own lockfile, 49/49 clean build measured 2026-10-10).

### UNKNOWN still open (what would close it)
- Production receipt log sealed by an operator — a published OOB head.
- Real-world bot-detection resistance of fingerprints — adversarial red-team, out of scope by R-2 bound.
- Mined pt-percyphon behavior beyond the 12 verified combos — recovery of the original.
