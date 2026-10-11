//! Epigenetic bookmark — 128-bit active/deprecated slot mask (RFC §3).
//!
//! RECONSTRUCTION: ported from SPEC-PERCY (documents mined pt-percyphon
//! epigenome.rs). A compact 16-byte bitmask recording which of a persona's 128
//! slots are active (1) vs deprecated (0). When a slot is deprecated (e.g. after
//! a WAF block), flip its bit; on hydration, skip re-derivation of deprecated
//! slots. Stored as `bytea(16)` in `percyphon_personas.epigenome`.

use serde::{Deserialize, Serialize};

/// 128-bit slot mask. Bit i (0..=127) set = slot i active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Epigenome {
    bits: [u8; 16],
}

impl Default for Epigenome {
    /// All 128 slots active.
    fn default() -> Self {
        Self { bits: [0xFF; 16] }
    }
}

impl Epigenome {
    /// A fresh bookmark with every slot active.
    pub fn all_active() -> Self {
        Self::default()
    }

    /// A bookmark with every slot deprecated (nothing active).
    pub fn none_active() -> Self {
        Self { bits: [0x00; 16] }
    }

    /// Build from raw 16 bytes (e.g. loaded from the DB `bytea`).
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self { bits: bytes }
    }

    /// The raw 16 bytes for DB storage.
    pub fn as_bytes(&self) -> [u8; 16] {
        self.bits
    }

    /// Is slot `i` (0..=127) active?
    pub fn is_active(&self, i: usize) -> bool {
        if i >= 128 {
            return false;
        }
        (self.bits[i / 8] >> (i % 8)) & 1 == 1
    }

    /// Mark slot `i` active.
    pub fn activate(&mut self, i: usize) {
        if i < 128 {
            self.bits[i / 8] |= 1 << (i % 8);
        }
    }

    /// Mark slot `i` deprecated (e.g. after a WAF fingerprint burn).
    pub fn deprecate(&mut self, i: usize) {
        if i < 128 {
            self.bits[i / 8] &= !(1 << (i % 8));
        }
    }

    /// Count of active slots.
    pub fn active_count(&self) -> u32 {
        self.bits.iter().map(|b| b.count_ones()).sum()
    }

    /// Indices of all active slots — the ones worth re-deriving on hydration.
    pub fn active_slots(&self) -> Vec<usize> {
        (0..128).filter(|&i| self.is_active(i)).collect()
    }

    /// Lane mask for chameleon dispatch: derive a 16-byte mask keyed by lane
    /// name (deterministic). Used by `percyphon_lane_mask`.
    pub fn lane_mask(lane: &str) -> [u8; 16] {
        use sha2::{Digest, Sha256};
        let digest: [u8; 32] = Sha256::digest(lane.as_bytes()).into();
        let mut out = [0u8; 16];
        out.copy_from_slice(&digest[..16]);
        out
    }
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;

    #[test]
    fn default_is_all_active() {
        let e = Epigenome::all_active();
        assert_eq!(e.active_count(), 128);
        assert!(e.is_active(0));
        assert!(e.is_active(127));
        assert!(!e.is_active(128)); // out of range
    }

    #[test]
    fn deprecate_and_reactivate() {
        let mut e = Epigenome::all_active();
        e.deprecate(42);
        assert!(!e.is_active(42));
        assert_eq!(e.active_count(), 127);
        e.activate(42);
        assert!(e.is_active(42));
        assert_eq!(e.active_count(), 128);
    }

    #[test]
    fn roundtrip_bytes() {
        let mut e = Epigenome::all_active();
        e.deprecate(3);
        e.deprecate(100);
        let restored = Epigenome::from_bytes(e.as_bytes());
        assert_eq!(e, restored);
        assert!(!restored.is_active(3));
        assert!(!restored.is_active(100));
    }

    #[test]
    fn active_slots_lists_correctly() {
        let mut e = Epigenome::none_active();
        e.activate(0);
        e.activate(5);
        e.activate(127);
        assert_eq!(e.active_slots(), vec![0, 5, 127]);
    }

    #[test]
    fn lane_mask_is_deterministic_and_lane_keyed() {
        assert_eq!(Epigenome::lane_mask("LORA"), Epigenome::lane_mask("LORA"));
        assert_ne!(
            Epigenome::lane_mask("LORA"),
            Epigenome::lane_mask("WIFI_MESH")
        );
    }
}
