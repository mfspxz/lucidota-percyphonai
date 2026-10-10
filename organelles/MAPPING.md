# percyphonai — organelle mapping decisions

Wave 3 (2026-10-10), corrected doctrine: decompose what the code ACTUALLY does.

percyphonai is the "Ghost Swarm" deterministic persona/identity engine. The
pre-staged skeleton made ONE organelle (`percyphonai`/`pa`) exposing only
`generate` + `fingerprint` — a single facade over a system whose signature
capabilities are identity decomposition (Kronenberg) and custody lifecycle
(store + receipts + runs). Per the wave-3 brief, the identity/persona
capabilities get careful decomposition, not a facade. Three organelles.

## Capability units found (from src/*.rs + src/bin/*)

### `percyphon-forge` (`pf`) — pure derivation, ReadOnly, Proven

| Unit | Source | Op |
|---|---|---|
| Deterministic 128-slot persona from (master seed, persona index, env) | `engine::PersonaGenerator` (+ `wordlist`) | `generate` |
| Persona -> coherent stealth browser fingerprint | `fingerprint::Fingerprint::from_persona` | `fingerprint` |

**Bespoke.** The derivation (seed->sha256->salt->slot0 anchor; slot0+idx+env
-> {coord: xxh3-128, ternary valence, role}) is percyphonai's core; no ref
organelle derives personas. The fingerprint is a pure projection of the same
derivation — one organelle, two ops (same indivisible core, cf. ledger-graph's
parse+view over one index).

### `percyphon-kronenberg` (`pk`) — identity decomposition, ReadOnly, Proven

| Unit | Source | Op |
|---|---|---|
| Copy-on-borrow composite: wear FACE/VOICE/WORDS/STYLE/HANDS/MIND components from source personas (sources NEVER mutated; BorrowLink per component with slot coords + component hash for cascade-taint) | `kronenberg::KronenbergEngine::wear` | `wear` |
| Drift detection: does the source still match the borrowed slots? | `kronenberg::KronenbergEngine::verify_link` | `verify_link` |

**Bespoke.** This is the Ghost Swarm's signature capability — identity as
borrowable components with provenance. No ref organelle models component
borrowing with cascade-taint bookkeeping.

### `percyphon-custody` (`pu`) — lifecycle + receipts, Write, Candidate

| Unit | Source | Op |
|---|---|---|
| Generate + persist (idempotent by vuuid) + Mint receipt | `runs::mint_for_run` | `mint`, `mint_for_run` (the sanctioned run path; scrape dispatch calls this, never the raw generator) |
| Hydrate a persona (REFUSES archived — a burned persona never walks back in; integrity-checked; epigenome applied) | `store::PersonaStore::hydrate` | `hydrate` (+ Hydrate receipt) |
| Lifecycle transition (Archived is terminal) | `store::PersonaStore::set_state` | `set_state` (+ Transition receipt) |
| Deprecate a slot's epigenome bit (e.g. after a WAF burn) | `store::PersonaStore::deprecate_slot` | `deprecate_slot` (+ Transition receipt) |
| Retire to Valhalla | `store::PersonaStore::archive` | `archive` (+ Archive receipt) |
| Verify the custody receipt chain | `receipts::Receipts::verify_chain` | `verify_receipts` (ReadOnly) |

**Bespoke.** Considered `ref-kv-store` for the redb store: rejected — the
store has lifecycle semantics (Active->Borrowed->Deprecated->Archived),
integrity hashes covering all slot fields, epigenome application on
hydration, and Valhalla terminality. A generic KV models none of that.
Considered `ref-ledger-append` for the receipts: rejected — it does plain
canonical-JSONL append with NO hash chaining; percyphonai's receipts are a
hash-chained custody log whose chain IS the tamper guarantee (Mint/Hydrate/
Wear/Archive/Transition kinds bound to vuuids). Adopting it would lose the
chain. `ref-hash-seal` seals one payload; this is a chained log. Bespoke,
justified.

All mutating ops are capability-gated (`percyphon.custody.write`);
`verify_receipts` is ReadOnly.

### Deliberate exclusions

- `src/bin/cli.rs` (`percy-cli`) and `src/bin/mcp_server.rs` (`percy-mcp`) —
  transport surfaces (CLI args, stdio JSON-RPC) over the same three
  organelles; no independent capability. Recorded, not dropped silently.
- `wordlist.rs`, `epigenome.rs` — support modules (feed the forge / the
  store), not independently callable units.

## Why three organelles, not one or seven

The split follows the code's actual seams: pure derivation (stateless,
Proven) vs. identity decomposition (stateless, Proven, but a distinct
identity capability with its own provenance model) vs. custody (stateful,
Write, Candidate). Kronenberg is not folded into the forge because its
capability is identity *composition*, not derivation — different contract,
different consumers. The seven custody ops share one redb store + one
receipt log — one organelle.

## Reference-organelle check (all 12 considered, 3 seriously, none adopted)

- `ref-kv-store`: generic KV; the PersonaStore has lifecycle + integrity +
  Valhalla semantics. Bespoke.
- `ref-ledger-append`: plain append, no chain; custody receipts are
  hash-chained with domain kinds. Bespoke.
- `ref-hash-seal`: seals one payload; custody is a chained log. Bespoke.
- `ref-text-transform`, `ref-json-validate`, others: no overlap.
- Verdict: genuinely bespoke. Nothing reinvented that already existed.

## Execution facts

- `pf`, `pk`: ReadOnly, Proven. No fs, no network, no secrets. Stateless:
  suspend = no-op, kill = drop. Envelopes: 1 cpu / 256 MB / 30 s.
- `pu`: Write (verify_receipts ReadOnly), Candidate, capability-gated.
  redb + JSONL under caller-supplied paths (`..` rejected); suspend =
  finish current op, kill = drop in-flight (redb rolls back; receipts
  append-only).
- Receipts: content-addressed sha256, chained; `verify_chain` green in tests
  for all three organelles.
