//! Anchor wordlist + permutation (25 permutations).
//!
//! RECONSTRUCTION: ported from SPEC-PERCY (documents mined pt-percyphon
//! wordlist.rs). The builtin wordlist mirrors the Python 200-seed fallback head;
//! for production, load `BOOKS/percyphon_wordlist.txt` via `with_wordlist`.

/// Permute an anchor word into one of 25 stable variants (RFC §2.1/2.2).
pub fn permute(word: &str, v: usize) -> String {
    let p: [String; 25] = [
        word.to_string(),
        format!("{word}light"),
        format!("neo{word}"),
        format!("{word}x"),
        format!("{word}_prime"),
        format!("{word}er"),
        format!("{word}ion"),
        format!("de{word}"),
        format!("{word}core"),
        format!("{word}wave"),
        format!("{word}byte"),
        format!("{word}node"),
        format!("{word}link"),
        format!("un{word}"),
        format!("{word}ate"),
        format!("re{word}"),
        format!("{word}ify"),
        format!("{word}sec"),
        format!("{word} line"),
        format!("{word}form"),
        format!("{word}gate"),
        format!("{word}shift"),
        format!("{word}mark"),
        format!("{word}drift"),
        format!("{word}zero"),
    ];
    p[v % 25].clone()
}

/// Builtin fallback wordlist (mirrors the Python 200-seed fallback head).
pub fn builtin() -> Vec<String> {
    [
        "anchor", "beacon", "cipher", "drift", "ember", "forge", "glimmer", "helix", "iris",
        "jade", "knell", "lumen", "mirage", "nexus", "onyx", "prism", "quill", "rune", "sigil",
        "thorn", "umber", "vector", "willow", "xenon", "yarrow", "zephyr", "aether", "basalt",
        "cobalt", "delta", "echo", "flux", "granite", "harbor", "ion", "juniper", "kelvin",
        "larch", "meridian", "nimbus", "obsidian", "pyre", "quartz", "ridge", "slate", "talon",
        "ursa", "verge", "warden", "yield",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Load a wordlist file (one word per line, >2 chars). Returns builtin on failure.
pub fn load_file(path: &str) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let words: Vec<String> = text
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| l.len() > 2)
                .collect();
            if words.is_empty() {
                builtin()
            } else {
                words
            }
        }
        Err(_) => builtin(),
    }
}

/// Deterministic content hash of a wordlist — 16 hex chars. Two engines with
/// the same wordlist produce the same hash; a single-char edit changes it, so
/// a caller can refuse to generate against a drifted wordlist and avoid
/// silently orphaning every persona in the DB.
pub fn wordlist_hash(words: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(words.join("\n").as_bytes());
    hex::encode(h.finalize())[..16].to_string()
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;

    #[test]
    fn permute_is_stable_and_bounded() {
        assert_eq!(permute("ghost", 0), "ghost");
        assert_eq!(permute("ghost", 2), "neoghost");
        // wraps at 25
        assert_eq!(permute("ghost", 25), permute("ghost", 0));
        assert_eq!(permute("ghost", 27), permute("ghost", 2));
    }

    #[test]
    fn wordlist_hash_is_stable_and_sensitive() {
        let a = builtin();
        assert_eq!(
            wordlist_hash(&a),
            wordlist_hash(&a),
            "same list => same hash"
        );
        let mut b = a.clone();
        b[0] = format!("{}X", b[0]); // single-char edit
        assert_ne!(
            wordlist_hash(&a),
            wordlist_hash(&b),
            "a single-char edit MUST change the hash (integrity)"
        );
        assert_eq!(wordlist_hash(&a).len(), 16);
    }
}
