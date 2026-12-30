use sha2::{Digest, Sha256};

/// A common lookup key for local interests and public playlist labels.
/// Predictable labels can be guessed, so fingerprints still require consent.
pub fn taste_fingerprint(label: &str) -> String {
    let normalized = label.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let digest = Sha256::digest(format!("roxifile-taste-v1:{normalized}"));
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(hex, "{byte:02x}").expect("writing to a string");
    }
    hex
}
