//! percyphonai — deterministic persona / identity engine (Ghost Swarm core).
//!
//! A persona is a deterministic 128-slot vector derived from a master seed + a
//! persona index. Pure CPU hash arithmetic — no VRAM, no randomness, no network.
//! Same seed + index + env => same persona, always. Aligned to the Ghost Swarm
//! RFC §2.2 contract.
//!
//! ```text
//!   seed + index ─sha256─▶ salt ─▶ slot0 anchor word (1 of N × 25 permutations)
//!        slot0 + idx + env ─sha256─▶ slot_data ─▶ { coord: xxh3-128, ternary: -1/0/+1, persona }
//! ```
//!
//! RECONSTRUCTION (2026-10-08): re-implemented from SPEC-PERCY, which documents
//! the mined PALANTOUR pt-percyphon derivation. Not the original bytes.
//!
//! NOTE on determinism: the Python original mixed `time.time()` into generation,
//! which made it non-reproducible and contradicted its own "no randomness" claim.
//! This port takes `env` as an explicit input so a persona is fully reproducible
//! from (seed, index, env). Pass a stable `env` (e.g. a deployment tag) for
//! reproducibility, or a rotating one when you deliberately want a fresh lineage.

mod organelle;
pub mod engine;
pub mod epigenome;
pub mod fingerprint;
pub mod kronenberg;
pub mod receipts;
pub mod runs;
pub mod store;
pub mod wordlist;

pub use engine::{Persona, PersonaGenerator, Slot, SlotValence};
pub use epigenome::Epigenome;
pub use fingerprint::Fingerprint;
pub use kronenberg::{BorrowLink, ComponentType, Composite, KronenbergEngine};
pub use receipts::{CustodyWriter, Receipt, ReceiptKind, Receipts};
pub use runs::mint_for_run;
pub use store::{PersonaState, PersonaStore, StoredPersona};

/// The fixed slot count for every persona (RFC: 128 slots, 0..=127).
pub const SLOT_COUNT: usize = 128;
/// Slots 0..IDENTITY_TRUNK_END are the fixed identity trunk (RFC §2.1: 1–28).
pub const IDENTITY_TRUNK_END: usize = 28;
/// The 18 procedural persona roles a slot can carry (RFC §2.2 pick_from_18).
pub const PERSONA_ROLES: [&str; 18] = [
    "ledger", "runner", "scout", "ghost", "forge", "cipher", "herald", "warden", "broker",
    "mirror", "anchor", "drift", "sentinel", "weaver", "probe", "relay", "vault", "oracle",
];
