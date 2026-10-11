//! Persona → browser fingerprint bridge (Ghost Swarm RFC §5.2).
//!
//! RECONSTRUCTION: ported from SPEC-PERCY (documents mined pt-percyphon
//! fingerprint.rs). Turns a Percyphon persona into a coherent, DETERMINISTIC
//! browser fingerprint: the same persona always yields the same fingerprint (so
//! a lineage is stable), but different personas yield different coherent
//! fingerprints (so the swarm rotates identity).
//!
//! Coherence over synthesis: we SELECT from real-world fingerprint components
//! keyed by the persona's deterministic slot coordinates, rather than generating
//! random/impossible combinations (which are MORE detectable).
//!
//! ## R-2 honesty bounds (2026-10-10 brutal audit)
//!
//! What this guardrail catches: deterministic derivation integrity — the same
//! persona always yields the same fingerprint, and no fingerprint is an
//! impossible UA/platform combo (the detectable-by-nonsense class).
//! What it admits it CANNOT catch: real-world linkability. A deterministic
//! fingerprint is a STABLE identifier; coherence against bot-detection,
//! cross-session correlation, or behavioral fingerprinting is out of scope.
//! The component pools are sampled real-world values, not exhaustive coverage
//! of any browser population. Hardening past this bound (e.g. "evade
//! fingerprint-based attribution") is FROZEN — not a supported claim.

use crate::engine::Persona;
use serde::{Deserialize, Serialize};

/// A coherent browser fingerprint derived from a persona.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    /// User-Agent string.
    pub user_agent: String,
    /// Accept-Language header.
    pub accept_language: String,
    /// Platform hint (navigator.platform).
    pub platform: String,
    /// Screen "WxH" hint.
    pub screen: String,
    /// Which persona vuuid this was derived from (provenance).
    pub source_vuuid: String,
}

// Real-world coherent component pools. Each UA is paired with a platform that
// makes sense for it (no "Windows Chrome on a Linux platform" impossible combos).
struct UaProfile {
    ua: &'static str,
    platform: &'static str,
}

const UA_PROFILES: &[UaProfile] = &[
    UaProfile {
        ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        platform: "Win32",
    },
    UaProfile {
        ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        platform: "MacIntel",
    },
    UaProfile {
        ua: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        platform: "Linux x86_64",
    },
    UaProfile {
        ua: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:133.0) Gecko/20100101 Firefox/133.0",
        platform: "MacIntel",
    },
    UaProfile {
        ua: "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0",
        platform: "Win32",
    },
];

const LANGS: &[&str] = &["en-US,en;q=0.9", "en-CA,en;q=0.9", "en-GB,en;q=0.8"];
const SCREENS: &[&str] = &["1920x1080", "1440x900", "1366x768", "2560x1440", "1536x864"];

impl Fingerprint {
    /// Derive a coherent fingerprint from a persona. Deterministic: the choice is
    /// keyed by the persona's identity-trunk slot coordinates, so the same persona
    /// always presents the same fingerprint.
    pub fn from_persona(persona: &Persona) -> Self {
        // Use stable slot coords as selection indices. Slot 1 (name), slot 2
        // (stylography), slot 4 (role) form the identity trunk — good rotation keys.
        let key = |slot_idx: usize| -> usize {
            persona
                .slots
                .iter()
                .find(|s| s.index as usize == slot_idx)
                .and_then(|s| usize::from_str_radix(&s.coord[..8.min(s.coord.len())], 16).ok())
                .unwrap_or(0)
        };

        let ua_profile = &UA_PROFILES[key(1) % UA_PROFILES.len()];
        let accept_language = LANGS[key(2) % LANGS.len()].to_string();
        let screen = SCREENS[key(4) % SCREENS.len()].to_string();

        Fingerprint {
            user_agent: ua_profile.ua.to_string(),
            accept_language,
            platform: ua_profile.platform.to_string(),
            screen,
            source_vuuid: persona.vuuid.clone(),
        }
    }

    /// The stealth header fields as owned strings. Returns
    /// (user_agent, accept_language, source_vuuid).
    pub fn stealth_fields(&self) -> (String, String, String) {
        (
            self.user_agent.clone(),
            self.accept_language.clone(),
            self.source_vuuid.clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;
    use crate::engine::PersonaGenerator;

    #[test]
    fn fingerprint_is_deterministic_per_persona() {
        let g = PersonaGenerator::new("seed", "prod");
        let p = g.generate(1);
        let f1 = Fingerprint::from_persona(&p);
        let f2 = Fingerprint::from_persona(&p);
        assert_eq!(f1, f2, "same persona => same fingerprint (stable lineage)");
        assert_eq!(f1.source_vuuid, p.vuuid);
    }

    #[test]
    fn different_personas_rotate_fingerprints() {
        let g = PersonaGenerator::new("seed", "prod");
        // Across many personas we should see more than one UA (rotation works).
        let uas: std::collections::HashSet<String> = (0..50)
            .map(|i| Fingerprint::from_persona(&g.generate(i)).user_agent)
            .collect();
        assert!(uas.len() > 1, "the swarm must rotate UAs across personas");
    }

    #[test]
    fn ua_and_platform_are_coherent() {
        let g = PersonaGenerator::new("seed", "prod");
        for i in 0..30 {
            let f = Fingerprint::from_persona(&g.generate(i));
            // No impossible combos: a Windows UA must carry a Win32 platform, etc.
            if f.user_agent.contains("Windows NT") {
                assert_eq!(f.platform, "Win32");
            } else if f.user_agent.contains("Macintosh") {
                assert_eq!(f.platform, "MacIntel");
            } else if f.user_agent.contains("Linux") {
                assert_eq!(f.platform, "Linux x86_64");
            }
        }
    }
}
