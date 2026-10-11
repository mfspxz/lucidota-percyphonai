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
