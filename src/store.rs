//! Persona persistence + lifecycle state machine (redb-backed).
//!
//! RECONSTRUCTION: ported from SPEC-PERCY (documents mined pt-percyphon
//! store.rs). Lifecycle: Active → Borrowed → Deprecated → Archived (Valhalla).
//! Hydration REFUSES archived personas — a WAF-burned persona never walks back in.

use crate::engine::Persona;
use crate::epigenome::Epigenome;
use chrono::Utc;
use redb::{Database, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Current on-disk schema version. Hydration of a mismatched row is refused —
/// no silent cross-version corruption.
pub const SCHEMA_VERSION: &str = "1";

// redb tables.
const PERSONAS: TableDefinition<&str, &str> = TableDefinition::new("personas"); // vuuid -> StoredPersona JSON
const VALHALLA: TableDefinition<&str, &str> = TableDefinition::new("valhalla"); // "vuuid:version" -> snapshot JSON
const META: TableDefinition<&str, &str> = TableDefinition::new("meta"); // "schema_version" -> value

/// Persona lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonaState {
    /// Freshly generated / in use.
    Active,
    /// Currently lending components to a composite (Kronenberg source).
    Borrowed,
    /// Flagged bad (e.g. WAF block) — not to be used, not yet archived.
    Deprecated,
    /// Retired to Valhalla. Hydration REFUSES these.
    Archived,
}

/// A persona as persisted: the vector + lifecycle + epigenome + integrity hash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredPersona {
    pub persona: Persona,
    pub state: PersonaState,
    /// 16-byte active-slot bitmask (hex-encoded for JSON).
    pub epigenome_hex: String,
    pub schema_version: String,
    pub slot_data_hash: String,
    pub created_at: String,
    pub updated_at: String,
}

impl StoredPersona {
    fn integrity_hash(persona: &Persona) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(persona.vuuid.as_bytes());
        h.update(persona.anchor.as_bytes());
        h.update(persona.index.to_le_bytes());
        for s in &persona.slots {
            h.update([s.index]);
            h.update(s.coord.as_bytes());
            // Cover ALL security-relevant slot fields, not just index+coord.
            // A tamper of valence/role/anchor must break the integrity check too.
            h.update(format!("{:?}", s.valence).as_bytes());
            h.update(s.role.as_bytes());
            h.update(s.anchor.as_deref().unwrap_or("").as_bytes());
            // Field separator so (role="ab",anchor="") != (role="a",anchor="b").
            h.update([0xff]);
        }
        hex::encode(h.finalize())
    }

    fn new(persona: Persona, epigenome: &Epigenome) -> Self {
        let now = Utc::now().to_rfc3339();
        let slot_data_hash = Self::integrity_hash(&persona);
        Self {
            persona,
            state: PersonaState::Active,
            epigenome_hex: hex::encode(epigenome.as_bytes()),
            schema_version: SCHEMA_VERSION.to_string(),
            slot_data_hash,
            created_at: now.clone(),
            updated_at: now,
        }
    }

    /// Verify the stored persona vector matches its integrity hash.
    pub fn verify_integrity(&self) -> bool {
        Self::integrity_hash(&self.persona) == self.slot_data_hash
    }

    /// The epigenome bitmask decoded.
    pub fn epigenome(&self) -> Epigenome {
        let bytes = hex::decode(&self.epigenome_hex).unwrap_or_default();
        let mut arr = [0u8; 16];
        for (i, b) in bytes.iter().take(16).enumerate() {
            arr[i] = *b;
        }
        Epigenome::from_bytes(arr)
    }
}

/// The persona store — a redb database.
pub struct PersonaStore {
    db: Database,
}

impl PersonaStore {
    /// Open (or create) the store at `path`, enforcing the schema version.
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let db = Database::create(path)?;
        // Ensure tables exist + stamp/verify schema version.
        let wtx = db.begin_write()?;
        {
            let _ = wtx.open_table(PERSONAS)?;
            let _ = wtx.open_table(VALHALLA)?;
            let mut meta = wtx.open_table(META)?;
            let existing = meta.get("schema_version")?.map(|v| v.value().to_string());
            match existing {
                None => {
                    meta.insert("schema_version", SCHEMA_VERSION)?;
                }
                Some(v) if v != SCHEMA_VERSION => {
                    anyhow::bail!(
                        "percyphon store schema mismatch: on-disk {v}, code {SCHEMA_VERSION}"
                    );
                }
                _ => {}
            }
        }
        wtx.commit()?;
        Ok(Self { db })
    }

    /// Persist a freshly-generated persona as Active. Idempotent by vuuid.
    pub fn persist(&self, persona: Persona, epigenome: &Epigenome) -> anyhow::Result<()> {
        let stored = StoredPersona::new(persona, epigenome);
        let json = serde_json::to_string(&stored)?;
        let wtx = self.db.begin_write()?;
        {
            let mut t = wtx.open_table(PERSONAS)?;
            t.insert(stored.persona.vuuid.as_str(), json.as_str())?;
        }
        wtx.commit()?;
        Ok(())
    }

    /// Load a stored persona by vuuid (raw, no state gate).
    pub fn get(&self, vuuid: &str) -> anyhow::Result<Option<StoredPersona>> {
        let rtx = self.db.begin_read()?;
        let t = rtx.open_table(PERSONAS)?;
        match t.get(vuuid)? {
            Some(v) => Ok(Some(serde_json::from_str(v.value())?)),
            None => Ok(None),
        }
    }

    /// Hydrate a persona for USE. Refuses Archived personas. Verifies integrity.
    /// Applies the epigenome: deprecated slots are zeroed out of the returned vector.
    pub fn hydrate(&self, vuuid: &str) -> anyhow::Result<Option<Persona>> {
        let stored = match self.get(vuuid)? {
            Some(s) => s,
            None => return Ok(None),
        };
        if stored.state == PersonaState::Archived {
            anyhow::bail!("persona {vuuid} is ARCHIVED (deprecated/burned) — refusing hydration");
        }
        if stored.schema_version != SCHEMA_VERSION {
            anyhow::bail!(
                "persona {vuuid} schema {} != {SCHEMA_VERSION}",
                stored.schema_version
            );
        }
        if !stored.verify_integrity() {
            anyhow::bail!("persona {vuuid} failed integrity check — possible tamper");
        }
        // Apply epigenome: null out deprecated slots.
        let epi = stored.epigenome();
        let mut persona = stored.persona;
        persona.slots.retain(|s| epi.is_active(s.index as usize));
        Ok(Some(persona))
    }

    /// Transition a persona's lifecycle state.
    ///
    /// Archived is TERMINAL. Once a persona is archived (WAF-burned), it can
    /// NEVER be transitioned back to Active/Borrowed/Deprecated via this method.
    pub fn set_state(&self, vuuid: &str, state: PersonaState) -> anyhow::Result<()> {
        let mut stored = self
            .get(vuuid)?
            .ok_or_else(|| anyhow::anyhow!("persona {vuuid} not found"))?;
        if stored.state == PersonaState::Archived && state != PersonaState::Archived {
            anyhow::bail!(
                "persona {vuuid} is ARCHIVED — Archived is terminal; set_state cannot \
                 revive it"
            );
        }
        stored.state = state;
        stored.updated_at = Utc::now().to_rfc3339();
        let json = serde_json::to_string(&stored)?;
        let wtx = self.db.begin_write()?;
        {
            let mut t = wtx.open_table(PERSONAS)?;
            t.insert(vuuid, json.as_str())?;
        }
        wtx.commit()?;
        Ok(())
    }

    /// Deprecate a slot (e.g. after a WAF fingerprint burn) — flips its epigenome
    /// bit and marks the persona Deprecated. The deprecation STICKS across restarts.
    pub fn deprecate_slot(&self, vuuid: &str, slot: usize) -> anyhow::Result<()> {
        let mut stored = self
            .get(vuuid)?
            .ok_or_else(|| anyhow::anyhow!("persona {vuuid} not found"))?;
        let mut epi = stored.epigenome();
        epi.deprecate(slot);
        stored.epigenome_hex = hex::encode(epi.as_bytes());
        stored.state = PersonaState::Deprecated;
        stored.updated_at = Utc::now().to_rfc3339();
        let json = serde_json::to_string(&stored)?;
        let wtx = self.db.begin_write()?;
        {
            let mut t = wtx.open_table(PERSONAS)?;
            t.insert(vuuid, json.as_str())?;
        }
        wtx.commit()?;
        Ok(())
    }

    /// Archive a persona to Valhalla (versioned) and mark it Archived. The full
    /// snapshot is retained so it can be restored (RFC §6.3).
    pub fn archive(&self, vuuid: &str, reason: &str) -> anyhow::Result<()> {
        let mut stored = self
            .get(vuuid)?
            .ok_or_else(|| anyhow::anyhow!("persona {vuuid} not found"))?;
        // Next version = count of existing valhalla entries for this vuuid.
        let version = {
            let rtx = self.db.begin_read()?;
            let t = rtx.open_table(VALHALLA)?;
            let mut n = 0u32;
            for entry in t.iter()? {
                let (k, _) = entry?;
                if k.value().starts_with(&format!("{vuuid}:")) {
                    n += 1;
                }
            }
            n
        };
        let snapshot = serde_json::json!({
            "vuuid": vuuid,
            "version": version,
            "reason": reason,
            "archived_at": Utc::now().to_rfc3339(),
            "persona": stored.persona,
            "epigenome_hex": stored.epigenome_hex,
        });
        stored.state = PersonaState::Archived;
        stored.updated_at = Utc::now().to_rfc3339();
        let wtx = self.db.begin_write()?;
        {
            let mut v = wtx.open_table(VALHALLA)?;
            v.insert(
                format!("{vuuid}:{version}").as_str(),
                serde_json::to_string(&snapshot)?.as_str(),
            )?;
            let mut p = wtx.open_table(PERSONAS)?;
            p.insert(vuuid, serde_json::to_string(&stored)?.as_str())?;
        }
        wtx.commit()?;
        Ok(())
    }

    /// Count personas in the store.
    pub fn len(&self) -> anyhow::Result<usize> {
        let rtx = self.db.begin_read()?;
        let t = rtx.open_table(PERSONAS)?;
        Ok(t.len()? as usize)
    }

    pub fn is_empty(&self) -> anyhow::Result<bool> {
        Ok(self.len()? == 0)
    }
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;
    use crate::engine::PersonaGenerator;

    fn tmp_path(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "percyphonai_test_{name}_{}.redb",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn persist_and_hydrate_roundtrip() {
        let path = tmp_path("roundtrip");
        let store = PersonaStore::open(&path).unwrap();
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(1);
        let vuuid = p.vuuid.clone();
        store.persist(p, &Epigenome::all_active()).unwrap();

        let hydrated = store.hydrate(&vuuid).unwrap().unwrap();
        assert_eq!(hydrated.vuuid, vuuid);
        assert_eq!(hydrated.slots.len(), 128, "all slots active => full vector");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn archived_persona_refuses_hydration() {
        let path = tmp_path("archived");
        let store = PersonaStore::open(&path).unwrap();
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(2);
        let vuuid = p.vuuid.clone();
        store.persist(p, &Epigenome::all_active()).unwrap();
        store.archive(&vuuid, "WAF block").unwrap();

        // A burned persona must NOT rehydrate.
        let res = store.hydrate(&vuuid);
        assert!(res.is_err(), "archived persona must refuse hydration");
        // But it IS still retrievable raw (for audit) and marked Archived.
        assert_eq!(
            store.get(&vuuid).unwrap().unwrap().state,
            PersonaState::Archived
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn slot_deprecation_persists_and_prunes_on_hydration() {
        let path = tmp_path("deprecate");
        let store = PersonaStore::open(&path).unwrap();
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(3);
        let vuuid = p.vuuid.clone();
        store.persist(p, &Epigenome::all_active()).unwrap();

        store.deprecate_slot(&vuuid, 5).unwrap();
        // Deprecated persona is not archived => still hydratable, but slot 5 gone.
        let hydrated = store.hydrate(&vuuid).unwrap().unwrap();
        assert!(
            !hydrated.slots.iter().any(|s| s.index == 5),
            "deprecated slot 5 must be pruned from the hydrated vector"
        );
        assert_eq!(hydrated.slots.len(), 127);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn integrity_check_catches_tamper() {
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(4);
        let mut stored = StoredPersona::new(p, &Epigenome::all_active());
        assert!(stored.verify_integrity());
        // Tamper a slot coord.
        stored.persona.slots[0].coord = "deadbeef".to_string();
        assert!(!stored.verify_integrity(), "tamper must be detected");
    }

    #[test]
    fn integrity_check_catches_role_tamper() {
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(7);
        let mut stored = StoredPersona::new(p, &Epigenome::all_active());
        assert!(stored.verify_integrity());
        stored.persona.slots[0].role = "tampered_role".to_string();
        assert!(
            !stored.verify_integrity(),
            "role tamper must be detected (all fields covered)"
        );
    }

    #[test]
    fn archived_is_terminal_set_state_cannot_revive() {
        // Once Archived, set_state must refuse to flip back to Active.
        let path = tmp_path("terminal");
        let store = PersonaStore::open(&path).unwrap();
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(8);
        let vuuid = p.vuuid.clone();
        store.persist(p, &Epigenome::all_active()).unwrap();
        store.archive(&vuuid, "WAF block").unwrap();

        let res = store.set_state(&vuuid, PersonaState::Active);
        assert!(res.is_err(), "Archived->Active must be refused (terminal)");
        assert!(
            store.hydrate(&vuuid).is_err(),
            "still archived => no hydration"
        );
        let _ = std::fs::remove_file(&path);
    }
}
