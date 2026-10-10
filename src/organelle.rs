//! percyphonai organelles (Tier A native migration) — see organelles/MAPPING.md.
//!
//! The Ghost Swarm deterministic persona/identity engine, decomposed into
//! three organelles (not a single facade):
//!   forge      — pure deterministic derivation (seed, env, index) -> persona + fingerprint
//!   kronenberg — copy-on-borrow identity components (FACE/VOICE/WORDS/STYLE/HANDS/MIND) + drift detection
//!   custody    — redb lifecycle (Active->Borrowed->Deprecated->Archived) + hash-chained custody receipts
//!
//! Wordlist + epigenome are support modules (feed the forge / the store), not
//! independent capability units. The CLI and MCP server binaries are transport
//! surfaces over these same organelles, not separate capabilities.

pub mod custody;
pub mod forge;
pub mod kronenberg;
