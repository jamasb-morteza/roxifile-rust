use crate::domains::catalog;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::domains::transfers) struct Registration {
    pub(in crate::domains::transfers) length: u64,
    connection_id: i64,
    directory_id: Option<i64>,
    filename: String,
    encryption_header: String,
    expected_sha256: String,
    protected_metadata: Option<OpaqueMetadata>,
    plaintext_mime: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::domains::transfers) struct OpaqueMetadata {
    version: u8,
    salt: String,
    iv: String,
    ciphertext: String,
}

pub(in crate::domains::transfers) struct Descriptor {
    pub(in crate::domains::transfers) length: u64,
    pub(in crate::domains::transfers) connection_id: i64,
    pub(in crate::domains::transfers) directory_id: Option<i64>,
    pub(in crate::domains::transfers) filename: String,
    pub(in crate::domains::transfers) plaintext_mime: Option<String>,
    pub(in crate::domains::transfers) header: Vec<u8>,
    pub(in crate::domains::transfers) digest: Vec<u8>,
    pub(in crate::domains::transfers) metadata: Option<String>,
}

fn canonical_base64(value: &str, max: usize) -> Option<Vec<u8>> {
    if value.len() > max {
        return None;
    }
    let bytes = STANDARD.decode(value).ok()?;
    (STANDARD.encode(&bytes) == value).then_some(bytes)
}

impl Registration {
    pub(in crate::domains::transfers) fn descriptor(self) -> Option<Descriptor> {
        if self.connection_id <= 0
            || self.directory_id.is_some_and(|id| id <= 0)
            || !catalog::valid_name(&self.filename)
        {
            return None;
        }
        let header = canonical_base64(&self.encryption_header, 88)?;
        let fixed: &[u8; 64] = header.as_slice().try_into().ok()?;
        if crate::domains::transfers::protected::ciphertext_size(fixed, self.connection_id as u64) != Some(self.length)
        {
            return None;
        }
        if self.expected_sha256.len() != 64
            || !self
                .expected_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let digest = (0..64)
            .step_by(2)
            .map(|i| u8::from_str_radix(&self.expected_sha256[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let metadata = if let Some(value) = &self.protected_metadata {
            if self.plaintext_mime.is_some()
                || self.filename.len() > 128
                || !self
                    .filename
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || value.version != 1
                || canonical_base64(&value.salt, 44)?.len() != 32
                || canonical_base64(&value.iv, 16)?.len() != 12
                || canonical_base64(&value.ciphertext, 100000)?.len() < 16
            {
                return None;
            }
            Some(serde_json::to_string(value).ok()?)
        } else {
            if let Some(mime) = &self.plaintext_mime {
                let (kind, sub) = mime.split_once('/')?;
                let valid = |s: &str| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b))
                };
                if mime.len() > 255 || !valid(kind) || !valid(sub) {
                    return None;
                }
            }
            None
        };
        Some(Descriptor {
            length: self.length,
            connection_id: self.connection_id,
            directory_id: self.directory_id,
            filename: self.filename,
            plaintext_mime: self.plaintext_mime,
            header,
            digest,
            metadata,
        })
    }
}

#[derive(Serialize)]
pub(in crate::domains::transfers) struct ProtectedMetadata {
    pub(in crate::domains::transfers) filename: String,
    pub(in crate::domains::transfers) connection_id: String,
    pub(in crate::domains::transfers) protected_metadata: OpaqueMetadata,
}
