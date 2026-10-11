[Active R&D Lab] — no CI runs on record; active development, expect rough edges.

# percyphonai

Deterministic persona / identity engine — the "Ghost Swarm" core. A persona is
a deterministic 128-slot vector derived from (master seed, persona index, env)
via pure sha256/xxh3 arithmetic. Zero VRAM, no randomness, no network. Same
inputs → same persona, always.

## ⚠️ RECONSTRUCTION — NOT THE ORIGINAL

**Epistemic status: RECONSTRUCTION.** This crate was rebuilt 2026-10-08 from
[SPEC-PERCY](../../specs/percyphonai-spec.md) (long-001), which documents the
algorithms of Zackary's mined `PALANTOUR/crates/pt-percyphon` (90% whiteboard
state). It is a faithful re-implementation of the documented derivation — **not
the original bytes, not byte-proven recovery.** The derivation was verified
byte-identical to the mined original for generate/fingerprint/kronenberg across
12 (seed, env, index) combos (fidelity differential — evidence:
`~/workspace/full-send/waves/wave-27/percyphonai-rebuild.done.json`,
lane brief `~/workspace/full-send/waves/wave-27/briefs/percyphonai-rebuild.md`).
Per R-12: the claim rests on that lane receipt, not on this README's word.

## What's here (per the spec)

- `src/engine.rs` — `PersonaGenerator`: seed→sha256→salt→slot0 anchor word;
  slot0 + idx + env → sha256 → { coord: xxh3-128, ternary valence, role }.
  SLOT_COUNT=128, IDENTITY_TRUNK_END=28, 18 PERSONA_ROLES.
- `src/epigenome.rs` — 128-bit active/deprecated slot mask (+ lane masks).
- `src/fingerprint.rs` — persona → coherent browser fingerprint (deterministic).
- `src/kronenberg.rs` — copy-on-borrow of persona components (FACE/VOICE/WORDS/
  STYLE/HANDS/MIND), BorrowLink drift detection. Sources never mutated.
- `src/store.rs` — redb-backed `PersonaStore`: lifecycle Active → Borrowed →
  Deprecated → Archived (Valhalla); hydration REFUSES archived; Archived is
  terminal; integrity hash covers ALL slot fields.
- `src/wordlist.rs` — anchor wordlist + 25 permutations + content hash.
- `src/receipts.rs` — **NEW (100% gap):** CAS receipts. Hash-chained JSONL per
  mint/hydrate/wear/archive. `Receipts` is read-only (generation never writes
  custody state); `CustodyWriter` is the only append path; tamper breaks
  `verify_chain`.
- `src/runs.rs` — **NEW (100% gap):** `mint_for_run` — the sanctioned path for
  a scrape run to obtain a persona: generate → persist (idempotent) → mint
  receipt. Scrape dispatch calls this, never the raw generator.
- `src/bin/cli.rs` (`percy-cli`) — **NEW (100% gap):** mint, mint-for-run,
  hydrate, fingerprint, wear, archive, verify-receipts.
- `src/bin/mcp_server.rs` (`percy-mcp`) — **NEW (100% gap):** minimal stdio
  JSON-RPC 2.0 tool server. All 5 tools wired to the REAL engine (the mined
  pt-percyphon-mcp had stub handlers).

## Scope (from the operator)

This crate implements deterministic generation + epigenetic bookmark +
Kronenberg copy-on-borrow + the persona→fingerprint bridge + custody receipts.
It does NOT implement burner credentials, automated purchase, or Ed25519
offline command signing — out of scope until explicitly directed.

## Build / test

```sh
cargo build --offline   # deps vendored in ~/.cargo registry cache
cargo test --offline    # 39 tests green (33 lib + 6 MCP server)
cargo clippy --offline --all-targets  # zero warnings
```

CLI end-to-end (verified 2026-10-08):
```sh
percy-cli --db p.redb --log r.jsonl mint-for-run <seed> <env> <index> <run-id>
percy-cli --db p.redb --log r.jsonl mint <seed> <env> <index>
percy-cli --db p.redb --log r.jsonl hydrate <vuuid>
percy-cli --db p.redb --log r.jsonl fingerprint <vuuid>
percy-cli --db p.redb --log r.jsonl wear <base> <source> FACE
percy-cli --db p.redb --log r.jsonl archive <vuuid> <reason>
percy-cli --db p.redb --log r.jsonl verify-receipts
```

## Provenance

- Spec: `~/workspace/longtail/specs/percyphonai-spec.md` (SPEC-PERCY, long-001)
- Mined reference: `~/workspace/longtail/mine/PALANTOUR/crates/pt-percyphon`
- Lane: wave-27 `percyphonai-rebuild` (brief lint-passed)
