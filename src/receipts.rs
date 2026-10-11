//! CAS receipts — hash-chained JSONL per mint/hydrate/wear/archive.
//!
//! 90% → 100% gap closure #2 from SPEC-PERCY: "No CAS receipts (read_only
//! generation + custody_writer) → rebuild emits JSONL receipts per
//! mint/hydrate/wear/archive."
//!
//! Design:
//! - [`Receipts`] is the READ-ONLY side: it reads the receipt log, verifies the
//!   hash chain, and answers queries. It never writes. Persona generation itself
//!   is read-only on custody state — generating a persona does not touch the log.
//! - [`CustodyWriter`] is the WRITE side: the only type that can append. One
//!   writer per log path; it holds the chain tip in memory and appends under a
//!   process-local mutex. Every receipt carries `prev_hash` → `hash`
//!   (sha256 over the canonical receipt body), so tamper or reorder breaks
//!   [`Receipts::verify_chain`].
//!
//! Receipt log format: one canonical JSON object per line (compact serde_json,
//! key order = struct field order, which is stable).
//!
//! ## R-3/R-8 honesty declaration (2026-10-10 brutal audit)
//!
//! - These receipts are **unsigned**: `hash` is sha256, not a signature. No key
//!   ever signs a receipt. Verification power: structural only — a verifier
//!   can confirm the log is internally consistent, never that the events
//!   described are true. `verification_power: NONE` (per rigor doctrine).
//! - The hash chain is **not tamper-evident on this VM**: anything with write
//!   access to the log file can rewrite the whole chain (verify_chain() stays
//!   green) — proven pattern, not paranoia. This crate NEVER claims
//!   tamper-evidence.
//! - The ONLY integrity upgrade available is an **out-of-band head copy**: a
//!   store this crate (and the machine's own tooling) never writes to.
//!   [`Receipts::head_snapshot`] returns `(seq, head_hash)` for exactly that
//!   purpose. Publish it after every seal to
//!   `~/workspace/dogfood/audit/oob-heads/percyphonai.json` (or any
//!   out-of-band store): `{"repo": "percyphonai", "seq": N, "head_hash": "...",
//!   "ts": "...", "publisher": "..."}`. Until such a copy exists for a log,
//!   that log's integrity status is UNKNOWN — never PROVEN.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The lifecycle event a receipt records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    /// A persona was generated and persisted (or minted for a run).
    Mint,
    /// A persona was hydrated for use.
    Hydrate,
    /// Kronenberg wear produced a composite.
    Wear,
    /// A persona was archived to Valhalla.
    Archive,
    /// A slot was deprecated / persona state transitioned.
    Transition,
}

/// One CAS receipt. `hash` = sha256(canonical bytes of all other fields).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub kind: ReceiptKind,
    /// The persona vuuid this receipt concerns.
    pub vuuid: String,
    /// Who/what caused the event (run id, operator tag, CLI invocation).
    pub actor: String,
    /// RFC-3339 UTC timestamp.
    pub ts: String,
    /// Hash of the event payload (e.g. persona integrity hash, composite hash).
    pub payload_hash: String,
    /// Hash of the previous receipt in this log ("GENESIS" for the first).
    pub prev_hash: String,
    /// sha256 over the canonical JSON of every other field.
    pub hash: String,
}

impl Receipt {
    fn body_json(&self) -> String {
        // Canonical body: every field except `hash`, in declaration order.
        serde_json::json!({
            "kind": self.kind,
            "vuuid": self.vuuid,
            "actor": self.actor,
            "ts": self.ts,
            "payload_hash": self.payload_hash,
            "prev_hash": self.prev_hash,
        })
        .to_string()
    }

    fn compute_hash(&self) -> String {
        hex::encode(Sha256::digest(self.body_json().as_bytes()))
    }

    /// Build a receipt chained onto `prev_hash`. The writer supplies the tip.
    fn new(
        kind: ReceiptKind,
        vuuid: &str,
        actor: &str,
        payload_hash: &str,
        prev_hash: &str,
    ) -> Self {
        let mut r = Receipt {
            kind,
            vuuid: vuuid.to_string(),
            actor: actor.to_string(),
            ts: Utc::now().to_rfc3339(),
            payload_hash: payload_hash.to_string(),
            prev_hash: prev_hash.to_string(),
            hash: String::new(),
        };
        r.hash = r.compute_hash();
        r
    }

    /// Recompute and check the self-hash (does not check chain linkage).
    pub fn verify_self(&self) -> bool {
        self.hash == self.compute_hash()
    }
}

/// Read-only view over a receipt log. Never writes.
pub struct Receipts {
    path: PathBuf,
}

impl Receipts {
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    /// All receipts in log order. Missing file => empty log (not an error).
    pub fn all(&self) -> anyhow::Result<Vec<Receipt>> {
        let f = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for line in BufReader::new(f).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            out.push(serde_json::from_str::<Receipt>(&line)?);
        }
        Ok(out)
    }

    /// Verify the full chain: every self-hash valid, every prev_hash links.
    /// Returns Ok(count) on success, Err(describing the first break) on failure.
    pub fn verify_chain(&self) -> anyhow::Result<usize> {
        let receipts = self.all()?;
        let mut prev = "GENESIS".to_string();
        for (i, r) in receipts.iter().enumerate() {
            if !r.verify_self() {
                anyhow::bail!("receipt {i} (vuuid {}) has a bad self-hash", r.vuuid);
            }
            if r.prev_hash != prev {
                anyhow::bail!(
                    "receipt {i} (vuuid {}) breaks the chain: prev_hash {} != tip {}",
                    r.vuuid,
                    r.prev_hash,
                    prev
                );
            }
            prev = r.hash.clone();
        }
        Ok(receipts.len())
    }

    /// Receipts for one persona, in log order.
    pub fn for_vuuid(&self, vuuid: &str) -> anyhow::Result<Vec<Receipt>> {
        Ok(self
            .all()?
            .into_iter()
            .filter(|r| r.vuuid == vuuid)
            .collect())
    }

    /// Head snapshot for the out-of-band checkpoint (R-3).
    ///
    /// Returns `(seq, head_hash)`: `seq` = number of receipts, `head_hash` =
    /// the hash of the last receipt ("GENESIS" when the log is empty).
    /// Copy these two values (plus publisher + timestamp) to a store this
    /// crate never writes to — `~/workspace/dogfood/audit/oob-heads/percyphonai.json`.
    /// A later `verify_chain` success is only meaningful if the live head
    /// still matches the published one; a rewritten chain diverges from it.
    pub fn head_snapshot(&self) -> anyhow::Result<(u64, String)> {
        let receipts = self.all()?;
        let seq = receipts.len() as u64;
        let head = receipts
            .last()
            .map(|r| r.hash.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        Ok((seq, head))
    }
}

/// The ONLY writer to a receipt log. Holds the chain tip; appends are
/// serialized by a mutex. Generation paths never touch this — they call
/// [`CustodyWriter::record`] through an explicit custody handoff.
pub struct CustodyWriter {
    path: PathBuf,
    tip: Mutex<String>,
}

impl CustodyWriter {
    /// Open (or create) the log at `path` and recover the chain tip by
    /// verifying the existing chain. Fails closed on a broken chain.
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let n = Receipts::open(&path).verify_chain()?;
        let tip = if n == 0 {
            "GENESIS".to_string()
        } else {
            Receipts::open(&path)
                .all()?
                .last()
                .map(|r| r.hash.clone())
                .unwrap_or_else(|| "GENESIS".to_string())
        };
        Ok(Self {
            path,
            tip: Mutex::new(tip),
        })
    }

    /// Append one receipt. Returns the receipt (with its hash).
    pub fn record(
        &self,
        kind: ReceiptKind,
        vuuid: &str,
        actor: &str,
        payload_hash: &str,
    ) -> anyhow::Result<Receipt> {
        let prev = self.tip.lock().unwrap().clone();
        let r = Receipt::new(kind, vuuid, actor, payload_hash, &prev);
        let line = serde_json::to_string(&r)? + "\n";
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(line.as_bytes())?;
        f.flush()?;
        *self.tip.lock().unwrap() = r.hash.clone();
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;

    fn tmp_log(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "percyphonai_receipts_{name}_{}.jsonl",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn append_and_verify_chain() {
        let path = tmp_log("chain");
        let w = CustodyWriter::open(&path).unwrap();
        w.record(ReceiptKind::Mint, "0xabc", "run-1", "ph1")
            .unwrap();
        w.record(ReceiptKind::Hydrate, "0xabc", "run-1", "ph1")
            .unwrap();
        w.record(ReceiptKind::Wear, "0xabc", "run-2", "ph2")
            .unwrap();
        assert_eq!(Receipts::open(&path).verify_chain().unwrap(), 3);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn tamper_breaks_chain() {
        let path = tmp_log("tamper");
        let w = CustodyWriter::open(&path).unwrap();
        w.record(ReceiptKind::Mint, "0xabc", "run-1", "ph1")
            .unwrap();
        w.record(ReceiptKind::Mint, "0xdef", "run-1", "ph2")
            .unwrap();
        // Rewrite line 2 with a forged payload_hash (keeping the old hash).
        let lines: Vec<String> = std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .map(|s| s.to_string())
            .collect();
        let mut r2: Receipt = serde_json::from_str(&lines[1]).unwrap();
        r2.payload_hash = "forged".to_string();
        let mut out = lines.clone();
        out[1] = serde_json::to_string(&r2).unwrap();
        std::fs::write(&path, out.join("\n") + "\n").unwrap();
        assert!(
            Receipts::open(&path).verify_chain().is_err(),
            "tampered receipt must break verification"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reopening_recovers_tip_and_rejects_broken_chain() {
        let path = tmp_log("reopen");
        {
            let w = CustodyWriter::open(&path).unwrap();
            w.record(ReceiptKind::Mint, "0xabc", "run-1", "ph1")
                .unwrap();
        }
        // Reopen continues the chain (tip recovered).
        let w2 = CustodyWriter::open(&path).unwrap();
        let r = w2
            .record(ReceiptKind::Archive, "0xabc", "run-1", "ph1")
            .unwrap();
        assert_ne!(r.prev_hash, "GENESIS");
        assert_eq!(Receipts::open(&path).verify_chain().unwrap(), 2);
        // Corrupt the file; reopening must fail closed.
        std::fs::write(&path, "not json\n").unwrap();
        assert!(CustodyWriter::open(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn head_snapshot_tracks_seq_and_tip() {
        let path = tmp_log("head");
        let w = CustodyWriter::open(&path).unwrap();
        // Empty log: seq 0, GENESIS head.
        let (seq, head) = Receipts::open(&path).head_snapshot().unwrap();
        assert_eq!((seq, head.as_str()), (0, "GENESIS"));
        w.record(ReceiptKind::Mint, "0xa", "r", "p").unwrap();
        w.record(ReceiptKind::Mint, "0xb", "r", "p").unwrap();
        let (seq, head) = Receipts::open(&path).head_snapshot().unwrap();
        assert_eq!(seq, 2);
        // Head must equal the last receipt's hash, and the chain must verify.
        let last = Receipts::open(&path).all().unwrap().pop().unwrap();
        assert_eq!(head, last.hash);
        assert!(Receipts::open(&path).verify_chain().is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn for_vuuid_filters() {
        let path = tmp_log("filter");
        let w = CustodyWriter::open(&path).unwrap();
        w.record(ReceiptKind::Mint, "0xa", "r", "p").unwrap();
        w.record(ReceiptKind::Mint, "0xb", "r", "p").unwrap();
        w.record(ReceiptKind::Hydrate, "0xa", "r", "p").unwrap();
        assert_eq!(Receipts::open(&path).for_vuuid("0xa").unwrap().len(), 2);
        assert_eq!(Receipts::open(&path).for_vuuid("0xb").unwrap().len(), 1);
        let _ = std::fs::remove_file(&path);
    }
}
