//! percyphon-custody: persona lifecycle + custody receipts (Tier A native).
//!
//! Seven ops over the redb-backed PersonaStore + hash-chained receipt log:
//!   mint           {db_path, receipts_path, seed, env?, index?} -> persist + Mint receipt
//!   mint_for_run   {db_path, receipts_path, seed, env, run_id, index} -> the sanctioned run path
//!   hydrate        {db_path, receipts_path, vuuid, actor?} -> persona (REFUSES archived) + Hydrate receipt
//!   set_state      {db_path, receipts_path, vuuid, state, actor?} -> Transition receipt
//!   deprecate_slot {db_path, receipts_path, vuuid, slot, actor?} -> Transition receipt
//!   archive        {db_path, receipts_path, vuuid, reason, actor?} -> Valhalla + Archive receipt
//!   verify_receipts {receipts_path} -> {ok, count} (read-only)
//!
//! Lifecycle: Active -> Borrowed -> Deprecated -> Archived (Valhalla, terminal).
//! Hydration REFUSES archived personas — a burned persona never walks back in.
//! Every mutation writes a hash-chained custody receipt (Mint/Hydrate/Wear/
//! Archive/Transition); tamper breaks verify_chain.
//!
//! Execution personality: redb + JSONL under caller-supplied paths (fs
//! allowlist, `..` rejected). No network, no secrets. Suspend-first: redb is
//! crash-safe; suspend = finish current op, kill = drop in-flight (redb rolls
//! back; the receipt log is append-only).
//! Resource envelope: 1 cpu, 512 MB, 60 s wall-time.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

use crate::engine::PersonaGenerator;
use crate::epigenome::Epigenome;
use crate::receipts::{CustodyWriter, ReceiptKind, Receipts};
use crate::runs::mint_for_run;
use crate::store::{PersonaState, PersonaStore};

const CUSTODY_WRITE_CAP: &str = "percyphon.custody.write";

fn req_str(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| OrganelleError::failed(format!("missing required input: {key}")))
}

/// Caller-supplied path, confined (no "..").
fn confined_path(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let p = req_str(input, key)?;
    if p.contains("..") {
        return Err(OrganelleError::denied(format!("{key} must not contain ..")));
    }
    Ok(p)
}

fn open_store(path: &str) -> Result<PersonaStore, OrganelleError> {
    PersonaStore::open(path).map_err(|e| OrganelleError::failed(format!("open store: {e}")))
}

fn open_custody(path: &str) -> Result<CustodyWriter, OrganelleError> {
    CustodyWriter::open(path).map_err(|e| OrganelleError::failed(format!("open custody log: {e}")))
}

fn parse_state(raw: &str) -> Result<PersonaState, OrganelleError> {
    serde_json::from_value(Value::String(raw.to_string()))
        .map_err(|_| OrganelleError::failed(format!("invalid state {raw:?} (active|borrowed|deprecated|archived)")))
}

fn write_op(op: &str, desc: &str, schema: Value) -> Contract {
    Contract {
        op: op.to_string(),
        description: desc.to_string(),
        input_schema: schema,
        mutation_class: Some(MutationClass::Write),
        required_capability: Some(CUSTODY_WRITE_CAP.to_string()),
    }
}

fn manifest() -> OrganelleManifest {
    let paths = |required: Vec<&str>, mut extra: serde_json::Value| {
        let mut required_all = vec!["db_path", "receipts_path"];
        required_all.extend(required);
        let mut props = serde_json::Map::new();
        props.insert("db_path".to_string(), serde_json::json!({"type": "string"}));
        props.insert("receipts_path".to_string(), serde_json::json!({"type": "string"}));
        if let Some(e) = extra.as_object_mut() {
            for (k, v) in e.iter() {
                props.insert(k.clone(), v.clone());
            }
        }
        serde_json::json!({"type": "object", "required": required_all, "properties": Value::Object(props)})
    };
    let seed_props = serde_json::json!({
        "seed": {"type": "string"}, "env": {"type": "string"}, "index": {"type": "integer", "minimum": 0}
    });
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "percyphon-custody".to_string(),
        codon: "pu".to_string(),
        version: "0.1.0".to_string(),
        description: "persona custody: redb lifecycle (Active->Borrowed->Deprecated->Archived) + hash-chained custody receipts".to_string(),
        contracts: vec![
            write_op("mint", "generate, persist (idempotent by vuuid), write a Mint receipt",
                paths(vec!["seed"], seed_props.clone())),
            write_op("mint_for_run", "the sanctioned run path: mint (or re-attach) the persona for a run id",
                paths(vec!["seed", "env", "run_id", "index"], serde_json::json!({
                    "seed": {"type": "string"}, "env": {"type": "string"},
                    "run_id": {"type": "string"}, "index": {"type": "integer", "minimum": 0}
                }))),
            write_op("hydrate", "hydrate a persona for use; REFUSES archived (burned) personas",
                paths(vec!["vuuid"], serde_json::json!({
                    "vuuid": {"type": "string"}, "actor": {"type": "string"}
                }))),
            write_op("set_state", "transition lifecycle state (Archived is terminal)",
                paths(vec!["vuuid", "state"], serde_json::json!({
                    "vuuid": {"type": "string"},
                    "state": {"type": "string", "description": "active|borrowed|deprecated|archived"},
                    "actor": {"type": "string"}
                }))),
            write_op("deprecate_slot", "flip a slot's epigenome bit (e.g. after a WAF burn)",
                paths(vec!["vuuid", "slot"], serde_json::json!({
                    "vuuid": {"type": "string"}, "slot": {"type": "integer", "minimum": 0, "maximum": 127},
                    "actor": {"type": "string"}
                }))),
            write_op("archive", "retire a persona to Valhalla (terminal) with a reason",
                paths(vec!["vuuid", "reason"], serde_json::json!({
                    "vuuid": {"type": "string"}, "reason": {"type": "string"}, "actor": {"type": "string"}
                }))),
            Contract {
                op: "verify_receipts".to_string(),
                description: "verify the hash chain of the custody receipt log (read-only)".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["receipts_path"],
                    "properties": {"receipts_path": {"type": "string"}}
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate, // redb-backed stateful custody
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

pub struct Custody {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Custody { manifest: manifest() })
}

fn stored_json(s: &crate::store::StoredPersona) -> Value {
    serde_json::to_value(s).unwrap_or(Value::Null)
}

impl Organelle for Custody {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        let fail = |e: anyhow::Error| OrganelleError::failed(format!("{e}"));
        // Read-only op first.
        if op == "verify_receipts" {
            let rp = confined_path(&input, "receipts_path")?;
            let receipts = Receipts::open(&rp);
            return match receipts.verify_chain() {
                Ok(n) => Ok(serde_json::json!({"ok": true, "count": n})),
                Err(e) => Ok(serde_json::json!({"ok": false, "error": format!("{e}")})),
            };
        }
        let db_path = confined_path(&input, "db_path")?;
        let rp = confined_path(&input, "receipts_path")?;
        let store = open_store(&db_path)?;
        let custody = open_custody(&rp)?;
        let actor = input
            .get("actor")
            .and_then(|v| v.as_str())
            .unwrap_or(&ctx.caller)
            .to_string();
        match op {
            "mint" => {
                let seed = req_str(&input, "seed")?;
                let env = input.get("env").and_then(|v| v.as_str()).unwrap_or("organelle");
                let index = input.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let gen = PersonaGenerator::new(&seed, env);
                let stored = mint_for_run(&store, &custody, &gen, &actor, index).map_err(fail)?;
                Ok(serde_json::json!({"stored": stored_json(&stored)}))
            }
            "mint_for_run" => {
                let seed = req_str(&input, "seed")?;
                let env = req_str(&input, "env")?;
                let run_id = req_str(&input, "run_id")?;
                let index = input.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let gen = PersonaGenerator::new(&seed, &env);
                let stored = mint_for_run(&store, &custody, &gen, &run_id, index).map_err(fail)?;
                Ok(serde_json::json!({"stored": stored_json(&stored)}))
            }
            "hydrate" => {
                let vuuid = req_str(&input, "vuuid")?;
                let persona = store.hydrate(&vuuid).map_err(fail)?.ok_or_else(|| {
                    OrganelleError::failed(format!("unknown persona {vuuid}"))
                })?;
                let hash = store
                    .get(&vuuid)
                    .map_err(fail)?
                    .map(|s| s.slot_data_hash)
                    .unwrap_or_default();
                custody
                    .record(ReceiptKind::Hydrate, &vuuid, &actor, &hash)
                    .map_err(fail)?;
                Ok(serde_json::json!({"persona": serde_json::to_value(&persona).unwrap_or(Value::Null)}))
            }
            "set_state" => {
                let vuuid = req_str(&input, "vuuid")?;
                let state = parse_state(&req_str(&input, "state")?)?;
                store.set_state(&vuuid, state).map_err(fail)?;
                let hash = store
                    .get(&vuuid)
                    .map_err(fail)?
                    .map(|s| s.slot_data_hash)
                    .unwrap_or_default();
                custody
                    .record(ReceiptKind::Transition, &vuuid, &actor, &hash)
                    .map_err(fail)?;
                Ok(serde_json::json!({"vuuid": vuuid, "state": req_str(&input, "state")?}))
            }
            "deprecate_slot" => {
                let vuuid = req_str(&input, "vuuid")?;
                let slot = input.get("slot").and_then(|v| v.as_u64()).unwrap_or(999) as usize;
                if slot >= 128 {
                    return Err(OrganelleError::failed("slot must be 0..=127"));
                }
                store.deprecate_slot(&vuuid, slot).map_err(fail)?;
                let epi = store
                    .get(&vuuid)
                    .map_err(fail)?
                    .map(|s| s.epigenome_hex)
                    .unwrap_or_default();
                custody
                    .record(ReceiptKind::Transition, &vuuid, &actor, &epi)
                    .map_err(fail)?;
                Ok(serde_json::json!({"vuuid": vuuid, "slot": slot, "epigenome_hex": epi}))
            }
            "archive" => {
                let vuuid = req_str(&input, "vuuid")?;
                let reason = req_str(&input, "reason")?;
                store.archive(&vuuid, &reason).map_err(fail)?;
                custody
                    .record(ReceiptKind::Archive, &vuuid, &actor, &reason)
                    .map_err(fail)?;
                Ok(serde_json::json!({"vuuid": vuuid, "archived": true}))
            }
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: MIXED (R-7). Property: registration/serving behavior through the organelle host. Change-detection: static_manifest_validates pins the manifest JSON to the Rust code — expect breakage on manifest edits, not behavior changes. Never rewrite a property expectation to match a behavior change without adversarial sign-off.
    use super::*;
    use organelle_host::Host;
    use organelle_manifest::validate_manifest_json;

    fn manifest_json() -> Value {
        let txt = include_str!("../../organelles/percyphon-custody.manifest.json");
        serde_json::from_str(txt).expect("manifest JSON parses")
    }

    fn tmp(tag: &str, ext: &str) -> String {
        let p = std::env::temp_dir().join(format!("percyphon-custody-wave3-{tag}-{}.{ext}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn static_manifest_validates() {
        let v = manifest_json();
        let m = validate_manifest_json(&v).expect("static manifest must validate");
        assert_eq!(m.name, "percyphon-custody");
        assert_eq!(m.codon, "pu");
    }

    #[test]
    fn rust_manifest_matches_static_json() {
        let from_rust = serde_json::to_value(manifest()).unwrap();
        let from_file = manifest_json();
        assert_eq!(from_rust, from_file, "Rust manifest() and organelles/*.json must agree");
    }

    #[test]
    fn registers_and_serves_through_host_with_receipts() {
        let host = Host::new();
        host.register(organelle()).expect("registration must succeed");
        let ctx = CallContext::new("wave3-test", vec![CUSTODY_WRITE_CAP.to_string()]);
        let db = tmp("db", "redb");
        let log = tmp("log", "jsonl");
        let base = serde_json::json!({"db_path": db, "receipts_path": log});

        // mint -> hydrate -> deprecate_slot -> archive: the full custody lifecycle
        let minted = host
            .call(&ctx, "pu", "mint",
                serde_json::json!({"db_path": db, "receipts_path": log, "seed": "s", "env": "test", "index": 5}))
            .expect("mint");
        let vuuid = minted.output.get("stored").and_then(|s| s.get("persona"))
            .and_then(|p| p.get("vuuid")).and_then(|v| v.as_str())
            .expect("mint returns stored persona").to_string();
        assert!(!vuuid.is_empty());

        // mint is idempotent: same persona, no duplicate mint receipt
        let m2 = host
            .call(&ctx, "pu", "mint",
                serde_json::json!({"db_path": db, "receipts_path": log, "seed": "s", "env": "test", "index": 5}))
            .expect("mint again");
        assert_eq!(
            m2.output.get("stored").and_then(|s| s.get("persona")).and_then(|p| p.get("vuuid")).and_then(|v| v.as_str()),
            Some(vuuid.as_str())
        );

        let hyd = host
            .call(&ctx, "pu", "hydrate", serde_json::json!({"db_path": db, "receipts_path": log, "vuuid": vuuid}))
            .expect("hydrate");
        assert!(hyd.output.get("persona").and_then(|p| p.get("vuuid")).and_then(|v| v.as_str()).is_some());

        let dep = host
            .call(&ctx, "pu", "deprecate_slot",
                serde_json::json!({"db_path": db, "receipts_path": log, "vuuid": vuuid, "slot": 9}))
            .expect("deprecate_slot");
        assert_eq!(dep.output.get("slot"), Some(&Value::from(9)));

        let arch = host
            .call(&ctx, "pu", "archive",
                serde_json::json!({"db_path": db, "receipts_path": log, "vuuid": vuuid, "reason": "waf-burn test"}))
            .expect("archive");
        assert_eq!(arch.output.get("archived"), Some(&Value::Bool(true)));

        // hydration REFUSES archived personas
        assert!(host
            .call(&ctx, "pu", "hydrate", serde_json::json!({"db_path": db, "receipts_path": log, "vuuid": vuuid}))
            .is_err());

        // the custody receipt chain verifies (Mint/Hydrate/Transition/Archive)
        let vr = host
            .call(&ctx, "pu", "verify_receipts", serde_json::json!({"receipts_path": log}))
            .expect("verify_receipts");
        assert_eq!(vr.output.get("ok"), Some(&Value::Bool(true)));
        assert!(vr.output.get("count").and_then(|v| v.as_u64()).unwrap_or(0) >= 4);

        // write op without the capability is denied
        let ro_ctx = CallContext::new("wave3-ro", vec![]);
        assert!(host
            .call(&ro_ctx, "pu", "mint", serde_json::json!({"db_path": db, "receipts_path": log, "seed": "s", "index": 6}))
            .is_err());

        assert!(host.call(&ctx, "pu", "bogus", serde_json::json!({})).is_err());
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_file(&log);

        let n = host.verify_chain().expect("receipt chain must verify");
        assert!(n >= 9, "register + 8 calls = >=9 receipts, got {n}");
    }
}

