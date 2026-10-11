//! Run-scoped minting — the 90% → 100% gap closure #1 from SPEC-PERCY.
//!
//! "No auto-mint wiring into scrape dispatch ('a scraper doesn't yet auto-mint
//! a persona per run') → rebuild adds `mint_for_run` API + CLI."
//!
//! [`mint_for_run`] is the single sanctioned path for a run to obtain a
//! persona: it generates deterministically from (seed, env, index), persists
//! it as Active (idempotent by vuuid), and hands a mint receipt to the
//! [`CustodyWriter`]. The scrape dispatch calls this — never the raw generator —
//! so every run's persona is custody-tracked from birth.

use crate::engine::PersonaGenerator;
use crate::epigenome::Epigenome;
use crate::receipts::{CustodyWriter, ReceiptKind};
use crate::store::{PersonaStore, StoredPersona};

/// Mint (or re-attach) the persona for a run and record custody from birth.
///
/// - `run_id` is the custody actor recorded on the receipt (e.g. a scrape run).
/// - `index` selects the deterministic persona for this run.
/// - Idempotent: if the persona already exists in the store, it is NOT
///   re-persisted and NO duplicate mint receipt is written; the existing
///   [`StoredPersona`] is returned.
pub fn mint_for_run(
    store: &PersonaStore,
    custody: &CustodyWriter,
    generator: &PersonaGenerator,
    run_id: &str,
    index: u32,
) -> anyhow::Result<StoredPersona> {
    let persona = generator.generate(index);
    let vuuid = persona.vuuid.clone();

    if let Some(existing) = store.get(&vuuid)? {
        return Ok(existing);
    }

    let payload_hash = {
        // Recompute the stored integrity hash via a dry persist-read cycle is
        // wasteful; instead persist first, then read back the stored record.
        store.persist(persona, &Epigenome::all_active())?;
        store
            .get(&vuuid)?
            .ok_or_else(|| anyhow::anyhow!("persona {vuuid} vanished after persist"))?
            .slot_data_hash
            .clone()
    };

    custody.record(ReceiptKind::Mint, &vuuid, run_id, &payload_hash)?;

    store
        .get(&vuuid)?
        .ok_or_else(|| anyhow::anyhow!("persona {vuuid} vanished after receipt"))
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;

    fn tmp(base: &str, ext: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "percyphonai_runs_{base}_{}.{ext}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn mint_for_run_persists_and_receipts() {
        let db = tmp("mint", "redb");
        let log = tmp("mint", "jsonl");
        let store = PersonaStore::open(&db).unwrap();
        let custody = CustodyWriter::open(&log).unwrap();
        let gen = PersonaGenerator::new("seed", "prod");

        let stored = mint_for_run(&store, &custody, &gen, "run-1", 5).unwrap();
        assert_eq!(stored.persona.index, 5);
        assert_eq!(stored.state, crate::store::PersonaState::Active);
        assert!(stored.verify_integrity());

        let receipts = crate::receipts::Receipts::open(&log).all().unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].kind, ReceiptKind::Mint);
        assert_eq!(receipts[0].actor, "run-1");
        assert_eq!(receipts[0].vuuid, stored.persona.vuuid);

        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&log);
    }

    #[test]
    fn mint_for_run_is_idempotent() {
        let db = tmp("idem", "redb");
        let log = tmp("idem", "jsonl");
        let store = PersonaStore::open(&db).unwrap();
        let custody = CustodyWriter::open(&log).unwrap();
        let gen = PersonaGenerator::new("seed", "prod");

        let a = mint_for_run(&store, &custody, &gen, "run-1", 5).unwrap();
        let b = mint_for_run(&store, &custody, &gen, "run-2", 5).unwrap();
        assert_eq!(a.persona.vuuid, b.persona.vuuid);
        // No duplicate mint receipt on re-attach.
        assert_eq!(
            crate::receipts::Receipts::open(&log).all().unwrap().len(),
            1
        );

        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&log);
    }
}
