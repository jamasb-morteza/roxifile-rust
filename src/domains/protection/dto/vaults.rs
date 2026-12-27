use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

pub const VAULT_PBKDF2_ITERATIONS: u32 = 600_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KeyWrap {
    iv: String,
    ciphertext: String,
}

/// Wrapped-key envelope produced by the browser. Unknown fields are rejected so a client
/// bug can never make the server persist plaintext secrets.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VaultEnvelope {
    version: u8,
    salt: String,
    iterations: u32,
    password: KeyWrap,
    recovery: KeyWrap,
}

#[derive(Serialize)]
pub struct VaultSummary {
    pub scope: String,
    pub connection_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_state: Option<String>,
    pub label: String,
    pub envelope: Option<VaultEnvelope>,
    pub updated_at_unix: Option<String>,
}

fn exact_base64(value: &str, expected_len: usize) -> bool {
    value.len() <= 128
        && STANDARD
            .decode(value)
            .ok()
            .is_some_and(|bytes| bytes.len() == expected_len && STANDARD.encode(&bytes) == value)
}

impl VaultEnvelope {
    pub fn validate(&self) -> bool {
        self.version == 1
            && self.iterations == VAULT_PBKDF2_ITERATIONS
            && exact_base64(&self.salt, 16)
            && [&self.password, &self.recovery]
                .iter()
                .all(|wrap| exact_base64(&wrap.iv, 12) && exact_base64(&wrap.ciphertext, 48))
    }
}
