use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::signature::{self, UnparsedPublicKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce,
    0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[derive(Debug, Deserialize)]
struct CollectedClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
    origin: String,
}

pub fn generate_challenge_b64() -> laravel::Result<String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|_| laravel::abort_with(500, "Randomness unavailable."))?;
    Ok(URL_SAFE_NO_PAD.encode(raw))
}

pub fn decode_b64_flexible(raw: &str) -> laravel::Result<Vec<u8>> {
    let trimmed = raw.trim().trim_end_matches('=');
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return Err(laravel::abort_with(422, "Invalid WebAuthn base64 payload."));
    }
    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(trimmed) {
        return Ok(bytes);
    }
    STANDARD
        .decode(raw.trim())
        .map_err(|_| laravel::abort_with(422, "Malformed base64 WebAuthn field."))
}

/// Accepts either a 65-byte uncompressed EC P-256 point (`0x04 || X || Y`) or a standard
/// 91-byte ASN.1 DER SubjectPublicKeyInfo (`getPublicKey()` output from browsers).
pub fn extract_p256_uncompressed_point(raw: &[u8]) -> Option<&[u8]> {
    if raw.len() == 65 && raw[0] == 0x04 {
        return Some(raw);
    }
    if raw.len() == P256_SPKI_PREFIX.len() + 65
        && raw.starts_with(&P256_SPKI_PREFIX)
        && raw[P256_SPKI_PREFIX.len()] == 0x04
    {
        return Some(&raw[P256_SPKI_PREFIX.len()..]);
    }
    None
}

pub fn verify_client_data(
    client_data_bytes: &[u8],
    expected_type: &str,
    expected_challenge_b64: &str,
) -> laravel::Result<()> {
    let parsed: CollectedClientData = serde_json::from_slice(client_data_bytes)
        .map_err(|_| laravel::abort_with(422, "Invalid WebAuthn clientDataJSON."))?;
    if parsed.kind != expected_type {
        return Err(laravel::abort_with(403, "Unexpected WebAuthn clientData type."));
    }
    if parsed.challenge != expected_challenge_b64 {
        return Err(laravel::abort_with(403, "WebAuthn challenge mismatch."));
    }
    if !(parsed.origin.starts_with("https://") || parsed.origin.starts_with("http://")) {
        return Err(laravel::abort_with(403, "Invalid WebAuthn origin."));
    }
    Ok(())
}

pub fn parse_authenticator_data(auth_data: &[u8]) -> laravel::Result<(u8, u32)> {
    if auth_data.len() < 37 {
        return Err(laravel::abort_with(422, "Truncated WebAuthn authenticatorData."));
    }
    let flags = auth_data[32];
    if (flags & 0x01) == 0 {
        return Err(laravel::abort_with(403, "WebAuthn user presence bit not set."));
    }
    let sign_count = u32::from_be_bytes([auth_data[33], auth_data[34], auth_data[35], auth_data[36]]);
    Ok((flags, sign_count))
}

pub fn verify_assertion_signature(
    public_key_bytes: &[u8],
    auth_data: &[u8],
    client_data_bytes: &[u8],
    signature_der: &[u8],
) -> laravel::Result<()> {
    let point = extract_p256_uncompressed_point(public_key_bytes)
        .ok_or_else(|| laravel::abort_with(422, "Unsupported WebAuthn P-256 public key."))?;
    let client_hash = Sha256::digest(client_data_bytes);
    let mut signed = Vec::with_capacity(auth_data.len() + client_hash.len());
    signed.extend_from_slice(auth_data);
    signed.extend_from_slice(&client_hash);

    UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point)
        .verify(&signed, signature_der)
        .map_err(|_| laravel::abort_with(403, "Invalid WebAuthn assertion signature."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};

    #[test]
    fn verifies_p256_webauthn_assertion_and_rejects_bad_challenge_or_sig() {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let pub_bytes = key_pair.public_key().as_ref();

        let challenge = generate_challenge_b64().unwrap();
        let client_json = serde_json::json!({
            "type": "webauthn.get",
            "challenge": challenge,
            "origin": "http://localhost:8000"
        })
        .to_string();

        let mut auth_data = vec![0u8; 37];
        auth_data[32] = 0x05; // UP + UV
        auth_data[33..37].copy_from_slice(&7u32.to_be_bytes());

        let client_hash = Sha256::digest(client_json.as_bytes());
        let mut signed = Vec::from(auth_data.as_slice());
        signed.extend_from_slice(&client_hash);
        let sig = key_pair.sign(&rng, &signed).unwrap();

        verify_client_data(client_json.as_bytes(), "webauthn.get", &challenge).unwrap();
        let (flags, count) = parse_authenticator_data(&auth_data).unwrap();
        assert_eq!(flags, 0x05);
        assert_eq!(count, 7);
        verify_assertion_signature(pub_bytes, &auth_data, client_json.as_bytes(), sig.as_ref()).unwrap();

        assert!(verify_assertion_signature(pub_bytes, &auth_data, b"{}", sig.as_ref()).is_err());
        assert!(verify_client_data(client_json.as_bytes(), "webauthn.create", &challenge).is_err());
    }
}
