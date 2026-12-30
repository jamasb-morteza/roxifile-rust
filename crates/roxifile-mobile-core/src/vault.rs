use std::fmt;
use std::io::{Read, Write};
use std::num::NonZeroU32;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::pbkdf2::{PBKDF2_HMAC_SHA256, derive as pbkdf2_derive};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::error::{MobileCoreError, MobileResult};

pub const ROXIF001_MAGIC: &[u8; 8] = b"ROXIF001";
pub const ROXIF001_HEADER_SIZE: usize = 64;
pub const ROXIF001_CHUNK_SIZE: usize = 1024 * 1024;
pub const ROXIF001_TAG_SIZE: usize = 16;
pub const ROXIF001_MIME: &str = "application/x-roxifile-encrypted";
pub const VAULT_PBKDF2_ITERATIONS: u32 = 600_000;
pub const RECOVERY_KIT_FORMAT: &str = "roxifile-recovery-v1";
pub const RECOVERY_KIT_MAX_BYTES: usize = 16 * 1024;
pub const MAX_JS_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
pub const MAX_METADATA_PLAINTEXT_BYTES: usize = 74_984;
pub const MAX_METADATA_CIPHERTEXT_B64_CHARS: usize = 100_000;

struct RawKeyLen32;

impl KeyType for RawKeyLen32 {
    fn len(&self) -> usize {
        32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultScope {
    #[default]
    Connection,
    ManagedDrive,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultContext {
    pub user_id: u64,
    pub connection_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<VaultScope>,
}

impl VaultContext {
    pub fn connection(user_id: u64, connection_id: u64) -> Self {
        Self {
            user_id,
            connection_id,
            scope: None,
        }
    }

    pub fn managed_drive(user_id: u64, drive_id: u64) -> Self {
        Self {
            user_id,
            connection_id: drive_id,
            scope: Some(VaultScope::ManagedDrive),
        }
    }

    pub fn effective_scope(&self) -> VaultScope {
        self.scope.unwrap_or(VaultScope::Connection)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyWrap {
    pub iv: String,
    pub ciphertext: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEnvelope {
    pub version: u32,
    pub salt: String,
    pub iterations: u32,
    pub password: KeyWrap,
    pub recovery: KeyWrap,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryKit {
    pub format: String,
    pub user_id: u64,
    pub connection_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<VaultScope>,
    pub recovery_secret: String,
    pub envelope: VaultEnvelope,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedMetadata {
    pub name: String,
    pub mime: String,
    pub tags: Vec<String>,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataEnvelope {
    pub version: u32,
    pub salt: String,
    pub iv: String,
    pub ciphertext: String,
}

/// Non-serializable HKDF vault root key wiped from memory on drop.
pub struct VaultKey([u8; 32]);

impl fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VaultKey([REDACTED])")
    }
}

impl Drop for VaultKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

pub struct CreatedVault {
    pub envelope: VaultEnvelope,
    pub key: VaultKey,
    pub recovery_secret: String,
}

impl fmt::Debug for CreatedVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatedVault")
            .field("envelope", &self.envelope)
            .field("key", &self.key)
            .field("recovery_secret", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderSummary {
    pub plaintext_size: u64,
    pub connection_id: u64,
    pub chunk_size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedHeader {
    pub plaintext_size: u64,
    pub salt: [u8; 32],
    pub chunk_size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedPayload {
    pub header: [u8; ROXIF001_HEADER_SIZE],
    pub ciphertext: Vec<u8>,
    pub expected_sha256: String,
}

fn fill_random(dest: &mut [u8]) -> MobileResult<()> {
    getrandom::fill(dest).map_err(|err| MobileCoreError::Crypto(format!("random source failed: {err}")))
}

fn decode_canonical_base64(encoded: &str, expected_len: Option<usize>) -> MobileResult<Vec<u8>> {
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| MobileCoreError::Crypto("Invalid vault cryptographic encoding.".to_owned()))?;
    if let Some(len) = expected_len
        && bytes.len() != len
    {
        return Err(MobileCoreError::Crypto(
            "Invalid vault cryptographic encoding.".to_owned(),
        ));
    }
    if STANDARD.encode(&bytes) != encoded {
        return Err(MobileCoreError::Crypto(
            "Non-canonical base64 vault encoding.".to_owned(),
        ));
    }
    Ok(bytes)
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn context_label(ctx: &VaultContext) -> MobileResult<String> {
    if ctx.user_id < 1
        || ctx.user_id > MAX_JS_SAFE_INTEGER
        || ctx.connection_id < 1
        || ctx.connection_id > MAX_JS_SAFE_INTEGER
    {
        return Err(MobileCoreError::InvalidInput("Invalid vault identity.".to_owned()));
    }
    let prefix = match ctx.effective_scope() {
        VaultScope::ManagedDrive => "roxifile:managed-vault:1",
        VaultScope::Connection => "roxifile:vault:1",
    };
    Ok(format!("{prefix}:{}:{}", ctx.user_id, ctx.connection_id))
}

fn metadata_label(ctx: &VaultContext, identity: &str) -> MobileResult<String> {
    if identity.is_empty()
        || identity.len() > 128
        || !identity
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(MobileCoreError::InvalidInput(
            "Invalid protected file identity.".to_owned(),
        ));
    }
    Ok(format!("{}:metadata:1:{identity}", context_label(ctx)?))
}

fn is_valid_mime_token(part: &str) -> bool {
    !part.is_empty()
        && part.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'!' | b'#' | b'$' | b'&' | b'^' | b'_' | b'.' | b'+' | b'-')
        })
}

fn validate_metadata(value: &ProtectedMetadata) -> MobileResult<()> {
    let valid_name = !value.name.is_empty()
        && value.name.encode_utf16().count() <= 255
        && !value.name.contains('/')
        && value.name != "."
        && value.name != "..";
    let mut mime_parts = value.mime.split('/');
    let valid_mime = value.mime.len() <= 255
        && matches!(
            (mime_parts.next(), mime_parts.next(), mime_parts.next()),
            (Some(t), Some(sub), None) if is_valid_mime_token(t) && is_valid_mime_token(sub)
        );
    let valid_description = value.description.encode_utf16().count() <= 10_000;
    let valid_tags = value.tags.len() <= 100 && value.tags.iter().all(|tag| tag.encode_utf16().count() <= 255);
    if !valid_name || !valid_mime || !valid_description || !valid_tags {
        return Err(MobileCoreError::InvalidInput("Invalid protected metadata.".to_owned()));
    }
    Ok(())
}

pub fn encrypted_size(plaintext_size: u64) -> MobileResult<u64> {
    if plaintext_size > MAX_JS_SAFE_INTEGER {
        return Err(MobileCoreError::InvalidInput(
            "Unsupported plaintext file size.".to_owned(),
        ));
    }
    let chunks = chunk_count_for(plaintext_size)?;
    let header = ROXIF001_HEADER_SIZE as u64;
    let tags = u64::from(chunks)
        .checked_mul(ROXIF001_TAG_SIZE as u64)
        .ok_or_else(|| MobileCoreError::InvalidInput("Encrypted size overflow.".to_owned()))?;
    header
        .checked_add(plaintext_size)
        .and_then(|v| v.checked_add(tags))
        .ok_or_else(|| MobileCoreError::InvalidInput("Encrypted size overflow.".to_owned()))
}

fn chunk_count_for(plaintext_size: u64) -> MobileResult<u32> {
    let chunk_size = ROXIF001_CHUNK_SIZE as u64;
    let chunks = if plaintext_size == 0 {
        1
    } else {
        plaintext_size.div_ceil(chunk_size)
    };
    u32::try_from(chunks).map_err(|_| MobileCoreError::InvalidInput("Unsupported plaintext file size.".to_owned()))
}

fn build_header(plaintext_size: u64, ctx: &VaultContext) -> MobileResult<[u8; ROXIF001_HEADER_SIZE]> {
    encrypted_size(plaintext_size)?;
    context_label(ctx)?;
    let mut header = [0u8; ROXIF001_HEADER_SIZE];
    header[..8].copy_from_slice(ROXIF001_MAGIC);
    fill_random(&mut header[8..40])?;
    header[40..48].copy_from_slice(&plaintext_size.to_be_bytes());
    header[48..56].copy_from_slice(&ctx.connection_id.to_be_bytes());
    header[56..60].copy_from_slice(&(ROXIF001_CHUNK_SIZE as u32).to_be_bytes());
    header[60..64].copy_from_slice(&0u32.to_be_bytes());
    Ok(header)
}

pub fn peek_roxif001_header(header: &[u8]) -> MobileResult<HeaderSummary> {
    if header.len() != ROXIF001_HEADER_SIZE {
        return Err(MobileCoreError::Crypto(
            "Unsupported encrypted file header length.".to_owned(),
        ));
    }
    if &header[..8] != ROXIF001_MAGIC {
        return Err(MobileCoreError::Crypto("Unsupported encrypted file format.".to_owned()));
    }
    let plaintext_size = u64::from_be_bytes(header[40..48].try_into().expect("slice len 8"));
    let connection_id = u64::from_be_bytes(header[48..56].try_into().expect("slice len 8"));
    if plaintext_size > MAX_JS_SAFE_INTEGER || !(1..=MAX_JS_SAFE_INTEGER).contains(&connection_id) {
        return Err(MobileCoreError::Crypto(
            "Encrypted header metadata exceeds safe range.".to_owned(),
        ));
    }
    encrypted_size(plaintext_size)?;
    let chunk_size = u32::from_be_bytes(header[56..60].try_into().expect("slice len 4"));
    let reserved = u32::from_be_bytes(header[60..64].try_into().expect("slice len 4"));
    if chunk_size != ROXIF001_CHUNK_SIZE as u32 || reserved != 0 {
        return Err(MobileCoreError::Crypto(
            "Invalid encrypted file header metadata.".to_owned(),
        ));
    }
    Ok(HeaderSummary {
        plaintext_size,
        connection_id,
        chunk_size,
    })
}

pub fn parse_roxif001_header(header: &[u8], ctx: &VaultContext) -> MobileResult<ParsedHeader> {
    context_label(ctx)?;
    let summary = peek_roxif001_header(header)?;
    if summary.connection_id != ctx.connection_id {
        return Err(MobileCoreError::Crypto(
            "Invalid encrypted file header metadata.".to_owned(),
        ));
    }
    let mut salt = [0u8; 32];
    salt.copy_from_slice(&header[8..40]);
    Ok(ParsedHeader {
        plaintext_size: summary.plaintext_size,
        salt,
        chunk_size: summary.chunk_size,
    })
}

pub fn encode_roxif001_header_base64(header: &[u8; ROXIF001_HEADER_SIZE]) -> String {
    STANDARD.encode(header)
}

fn new_aes_key(raw: &[u8; 32]) -> MobileResult<LessSafeKey> {
    let unbound = UnboundKey::new(&AES_256_GCM, raw)
        .map_err(|_| MobileCoreError::Crypto("Failed to initialize AES-256-GCM key.".to_owned()))?;
    Ok(LessSafeKey::new(unbound))
}

fn derive_hkdf_aes_key(vault_key: &VaultKey, salt: &[u8], info: &[u8]) -> MobileResult<[u8; 32]> {
    let prk = Salt::new(HKDF_SHA256, salt).extract(&vault_key.0);
    let info_slices = [info];
    let okm = prk
        .expand(&info_slices, RawKeyLen32)
        .map_err(|_| MobileCoreError::Crypto("HKDF expansion failed.".to_owned()))?;
    let mut out = [0u8; 32];
    okm.fill(&mut out)
        .map_err(|_| MobileCoreError::Crypto("HKDF fill failed.".to_owned()))?;
    Ok(out)
}

fn derive_password_wrap_key(password: &str, salt: &[u8]) -> MobileResult<[u8; 32]> {
    let iterations = NonZeroU32::new(VAULT_PBKDF2_ITERATIONS).expect("PBKDF2 iterations constant is non-zero");
    let mut derived = [0u8; 32];
    pbkdf2_derive(PBKDF2_HMAC_SHA256, iterations, salt, password.as_bytes(), &mut derived);
    Ok(derived)
}

fn wrap_secret(raw_secret: &[u8; 32], wrapping_key: &[u8; 32], label: &str) -> MobileResult<KeyWrap> {
    let mut iv = [0u8; 12];
    fill_random(&mut iv)?;
    let key = new_aes_key(wrapping_key)?;
    let mut buf = raw_secret.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::from(label.as_bytes()), &mut buf)
        .map_err(|_| MobileCoreError::Crypto("Failed to wrap vault secret.".to_owned()))?;
    Ok(KeyWrap {
        iv: STANDARD.encode(iv),
        ciphertext: STANDARD.encode(buf),
    })
}

fn unwrap_secret(wrapped: &KeyWrap, wrapping_key: &[u8; 32], label: &str) -> MobileResult<[u8; 32]> {
    let iv_vec = decode_canonical_base64(&wrapped.iv, Some(12))?;
    let iv: [u8; 12] = iv_vec.try_into().expect("validated length 12");
    let mut buf = decode_canonical_base64(&wrapped.ciphertext, Some(48))?;
    let key = new_aes_key(wrapping_key)?;
    let plaintext = key
        .open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(label.as_bytes()), &mut buf)
        .map_err(|_| {
            MobileCoreError::Crypto("Could not unlock vault: invalid credential or corrupted envelope.".to_owned())
        })?;
    if plaintext.len() != 32 {
        return Err(MobileCoreError::Crypto(
            "Could not unlock vault: invalid credential or corrupted envelope.".to_owned(),
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(plaintext);
    buf.zeroize();
    Ok(out)
}

fn unwrap_vault_secret(
    envelope: &VaultEnvelope,
    credential: &str,
    ctx: &VaultContext,
    recovery: bool,
) -> MobileResult<[u8; 32]> {
    let label = context_label(ctx)?;
    if envelope.version != 1 || envelope.iterations != VAULT_PBKDF2_ITERATIONS {
        return Err(MobileCoreError::Crypto("Unsupported vault format.".to_owned()));
    }
    let salt = decode_canonical_base64(&envelope.salt, Some(16))?;
    let mut wrapping_key = if recovery {
        let mut recovery_bytes = decode_canonical_base64(credential.trim(), Some(32))?;
        let key: [u8; 32] = recovery_bytes.as_slice().try_into().expect("validated length 32");
        recovery_bytes.zeroize();
        key
    } else {
        derive_password_wrap_key(credential, &salt)?
    };
    let (wrap, suffix) = if recovery {
        (&envelope.recovery, "recovery")
    } else {
        (&envelope.password, "password")
    };
    let aad = format!("{label}:{suffix}");
    let result = unwrap_secret(wrap, &wrapping_key, &aad);
    wrapping_key.zeroize();
    result
}

pub fn create_vault(password: &str, ctx: &VaultContext) -> MobileResult<CreatedVault> {
    let label = context_label(ctx)?;
    if password.encode_utf16().count() < 12 {
        return Err(MobileCoreError::InvalidInput(
            "Use at least 12 characters for the vault password.".to_owned(),
        ));
    }
    let mut raw = [0u8; 32];
    let mut recovery = [0u8; 32];
    let mut salt = [0u8; 16];
    fill_random(&mut raw)?;
    fill_random(&mut recovery)?;
    fill_random(&mut salt)?;
    let mut pw_key = derive_password_wrap_key(password, &salt)?;
    let pw_wrap = wrap_secret(&raw, &pw_key, &format!("{label}:password"));
    pw_key.zeroize();
    let rec_wrap = wrap_secret(&raw, &recovery, &format!("{label}:recovery"));
    let recovery_secret = STANDARD.encode(recovery);
    recovery.zeroize();
    let (pw_wrap, rec_wrap) = match (pw_wrap, rec_wrap) {
        (Ok(p), Ok(r)) => (p, r),
        (Err(e), _) | (_, Err(e)) => {
            raw.zeroize();
            return Err(e);
        }
    };
    Ok(CreatedVault {
        envelope: VaultEnvelope {
            version: 1,
            salt: STANDARD.encode(salt),
            iterations: VAULT_PBKDF2_ITERATIONS,
            password: pw_wrap,
            recovery: rec_wrap,
        },
        key: VaultKey(raw),
        recovery_secret,
    })
}

pub fn unlock_vault(envelope: &VaultEnvelope, password: &str, ctx: &VaultContext) -> MobileResult<VaultKey> {
    let raw = unwrap_vault_secret(envelope, password, ctx, false)?;
    Ok(VaultKey(raw))
}

pub fn unlock_vault_with_recovery(
    envelope: &VaultEnvelope,
    recovery_secret: &str,
    ctx: &VaultContext,
) -> MobileResult<VaultKey> {
    let raw = unwrap_vault_secret(envelope, recovery_secret, ctx, true)?;
    Ok(VaultKey(raw))
}

pub fn change_vault_password(
    envelope: &VaultEnvelope,
    credential: &str,
    new_password: &str,
    ctx: &VaultContext,
    recovery: bool,
) -> MobileResult<VaultEnvelope> {
    if new_password.encode_utf16().count() < 12 {
        return Err(MobileCoreError::InvalidInput(
            "Use at least 12 characters for the new vault password.".to_owned(),
        ));
    }
    let label = context_label(ctx)?;
    let mut raw = unwrap_vault_secret(envelope, credential, ctx, recovery)?;
    let mut salt = [0u8; 16];
    if let Err(err) = fill_random(&mut salt) {
        raw.zeroize();
        return Err(err);
    }
    let mut pw_key = match derive_password_wrap_key(new_password, &salt) {
        Ok(k) => k,
        Err(err) => {
            raw.zeroize();
            return Err(err);
        }
    };
    let password_wrap = wrap_secret(&raw, &pw_key, &format!("{label}:password"));
    pw_key.zeroize();
    raw.zeroize();
    Ok(VaultEnvelope {
        version: envelope.version,
        salt: STANDARD.encode(salt),
        iterations: envelope.iterations,
        password: password_wrap?,
        recovery: envelope.recovery.clone(),
    })
}

pub fn create_recovery_kit(
    envelope: &VaultEnvelope,
    credential: &str,
    ctx: &VaultContext,
    recovery: bool,
) -> MobileResult<RecoveryKit> {
    let label = context_label(ctx)?;
    let mut raw = unwrap_vault_secret(envelope, credential, ctx, recovery)?;
    let mut secret = [0u8; 32];
    if let Err(err) = fill_random(&mut secret) {
        raw.zeroize();
        return Err(err);
    }
    let recovery_wrap = wrap_secret(&raw, &secret, &format!("{label}:recovery"));
    let recovery_secret = STANDARD.encode(secret);
    secret.zeroize();
    raw.zeroize();
    let scope = match ctx.effective_scope() {
        VaultScope::ManagedDrive => Some(VaultScope::ManagedDrive),
        VaultScope::Connection => None,
    };
    Ok(RecoveryKit {
        format: RECOVERY_KIT_FORMAT.to_owned(),
        user_id: ctx.user_id,
        connection_id: ctx.connection_id,
        scope,
        recovery_secret,
        envelope: VaultEnvelope {
            version: envelope.version,
            salt: envelope.salt.clone(),
            iterations: envelope.iterations,
            password: envelope.password.clone(),
            recovery: recovery_wrap?,
        },
    })
}

pub fn read_recovery_kit(contents: &str, ctx: &VaultContext) -> MobileResult<String> {
    if contents.len() > RECOVERY_KIT_MAX_BYTES {
        return Err(MobileCoreError::InvalidInput(
            "Recovery kit exceeds size limit.".to_owned(),
        ));
    }
    let parsed: RecoveryKit = serde_json::from_str(contents)
        .map_err(|_| MobileCoreError::InvalidInput("Invalid recovery kit or context mismatch.".to_owned()))?;
    let expected_scope = ctx.effective_scope();
    let kit_scope = parsed.scope.unwrap_or(VaultScope::Connection);
    if parsed.format != RECOVERY_KIT_FORMAT
        || parsed.user_id != ctx.user_id
        || parsed.connection_id != ctx.connection_id
        || kit_scope != expected_scope
    {
        return Err(MobileCoreError::InvalidInput(
            "Invalid recovery kit or context mismatch.".to_owned(),
        ));
    }
    let mut secret_bytes = decode_canonical_base64(&parsed.recovery_secret, Some(32))?;
    secret_bytes.zeroize();
    Ok(parsed.recovery_secret)
}

fn chunk_nonce(chunk_index: u32) -> [u8; 12] {
    let mut iv = [0u8; 12];
    iv[8..12].copy_from_slice(&chunk_index.to_be_bytes());
    iv
}

fn chunk_aad(header: &[u8; ROXIF001_HEADER_SIZE], chunk_index: u32) -> [u8; 68] {
    let mut aad = [0u8; 68];
    aad[..ROXIF001_HEADER_SIZE].copy_from_slice(header);
    aad[ROXIF001_HEADER_SIZE..68].copy_from_slice(&chunk_index.to_be_bytes());
    aad
}

fn derive_file_key(
    vault_key: &VaultKey,
    header: &[u8; ROXIF001_HEADER_SIZE],
    ctx: &VaultContext,
) -> MobileResult<LessSafeKey> {
    let info = format!("{}:contents:1", context_label(ctx)?);
    let mut raw = derive_hkdf_aes_key(vault_key, &header[8..40], info.as_bytes())?;
    let key = new_aes_key(&raw);
    raw.zeroize();
    key
}

pub fn encrypt_contents(plaintext: &[u8], vault_key: &VaultKey, ctx: &VaultContext) -> MobileResult<EncryptedPayload> {
    let mut cursor = std::io::Cursor::new(plaintext);
    let total_len = encrypted_size(plaintext.len() as u64)?;
    let mut ciphertext = Vec::with_capacity(
        usize::try_from(total_len)
            .map_err(|_| MobileCoreError::InvalidInput("Ciphertext exceeds platform memory limits.".to_owned()))?,
    );
    let (header, expected_sha256) =
        encrypt_stream(&mut cursor, plaintext.len() as u64, &mut ciphertext, vault_key, ctx)?;
    Ok(EncryptedPayload {
        header,
        ciphertext,
        expected_sha256,
    })
}

pub fn decrypt_contents(ciphertext: &[u8], vault_key: &VaultKey, ctx: &VaultContext) -> MobileResult<Vec<u8>> {
    if ciphertext.len() < ROXIF001_HEADER_SIZE {
        return Err(MobileCoreError::Crypto("Encrypted file header missing.".to_owned()));
    }
    let parsed = parse_roxif001_header(&ciphertext[..ROXIF001_HEADER_SIZE], ctx)?;
    let expected_len = encrypted_size(parsed.plaintext_size)?;
    if ciphertext.len() as u64 != expected_len {
        return Err(MobileCoreError::Crypto(
            "Encrypted file is truncated or has invalid length.".to_owned(),
        ));
    }
    let mut cursor = std::io::Cursor::new(ciphertext);
    let mut plaintext = Vec::with_capacity(
        usize::try_from(parsed.plaintext_size)
            .map_err(|_| MobileCoreError::InvalidInput("Plaintext exceeds platform memory limits.".to_owned()))?,
    );
    decrypt_stream(&mut cursor, &mut plaintext, vault_key, ctx)?;
    Ok(plaintext)
}

fn read_exact_or_eof<R: Read>(reader: &mut R, buf: &mut [u8]) -> MobileResult<usize> {
    let mut read_total = 0;
    while read_total < buf.len() {
        match reader.read(&mut buf[read_total..]) {
            Ok(0) => break,
            Ok(n) => read_total += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(read_total)
}

/// Streams a `ROXIF001` encrypted file using a single bounded 1 MiB chunk buffer.
pub fn encrypt_stream<R: Read, W: Write>(
    reader: &mut R,
    plaintext_size: u64,
    writer: &mut W,
    vault_key: &VaultKey,
    ctx: &VaultContext,
) -> MobileResult<([u8; ROXIF001_HEADER_SIZE], String)> {
    let header = build_header(plaintext_size, ctx)?;
    let aes_key = derive_file_key(vault_key, &header, ctx)?;
    let chunk_count = chunk_count_for(plaintext_size)?;

    let mut hasher = Sha256::new();
    writer.write_all(&header)?;
    hasher.update(header);

    let mut remaining = plaintext_size;
    let mut chunk_buf = Vec::with_capacity(ROXIF001_CHUNK_SIZE + ROXIF001_TAG_SIZE);
    for index in 0..chunk_count {
        let want = remaining.min(ROXIF001_CHUNK_SIZE as u64) as usize;
        chunk_buf.resize(want, 0);
        if want > 0 {
            let got = read_exact_or_eof(reader, &mut chunk_buf)?;
            if got != want {
                chunk_buf.zeroize();
                return Err(MobileCoreError::InvalidInput(
                    "Plaintext stream ended before declared size.".to_owned(),
                ));
            }
        }
        let aad = chunk_aad(&header, index);
        aes_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(chunk_nonce(index)),
                Aad::from(&aad),
                &mut chunk_buf,
            )
            .map_err(|_| MobileCoreError::Crypto("Chunk encryption failed.".to_owned()))?;
        writer.write_all(&chunk_buf)?;
        hasher.update(&chunk_buf);
        remaining -= want as u64;
    }
    chunk_buf.zeroize();

    let mut trailing = [0u8; 1];
    if read_exact_or_eof(reader, &mut trailing)? != 0 {
        return Err(MobileCoreError::InvalidInput(
            "Plaintext stream contained bytes beyond declared size.".to_owned(),
        ));
    }
    writer.flush()?;
    Ok((header, hex_digest(&hasher.finalize())))
}

/// Streams and authenticates a `ROXIF001` ciphertext using a single bounded 1 MiB chunk buffer.
pub fn decrypt_stream<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    vault_key: &VaultKey,
    ctx: &VaultContext,
) -> MobileResult<u64> {
    let mut header = [0u8; ROXIF001_HEADER_SIZE];
    let got_header = read_exact_or_eof(reader, &mut header)?;
    if got_header != ROXIF001_HEADER_SIZE {
        return Err(MobileCoreError::Crypto("Encrypted file header missing.".to_owned()));
    }
    let parsed = parse_roxif001_header(&header, ctx)?;
    let aes_key = derive_file_key(vault_key, &header, ctx)?;
    let chunk_count = chunk_count_for(parsed.plaintext_size)?;

    let mut remaining = parsed.plaintext_size;
    let mut chunk_buf = Vec::with_capacity(ROXIF001_CHUNK_SIZE + ROXIF001_TAG_SIZE);
    for index in 0..chunk_count {
        let expected_plain = remaining.min(ROXIF001_CHUNK_SIZE as u64) as usize;
        let cipher_len = expected_plain + ROXIF001_TAG_SIZE;
        chunk_buf.resize(cipher_len, 0);
        let got = read_exact_or_eof(reader, &mut chunk_buf)?;
        if got != cipher_len {
            chunk_buf.zeroize();
            return Err(MobileCoreError::Crypto(
                "Encrypted file is truncated or has invalid length.".to_owned(),
            ));
        }
        let aad = chunk_aad(&header, index);
        let plain = aes_key
            .open_in_place(
                Nonce::assume_unique_for_key(chunk_nonce(index)),
                Aad::from(&aad),
                &mut chunk_buf,
            )
            .map_err(|_| MobileCoreError::Crypto("Encrypted chunk authentication failed.".to_owned()))?;
        if plain.len() != expected_plain {
            chunk_buf.zeroize();
            return Err(MobileCoreError::Crypto("Decrypted chunk length mismatch.".to_owned()));
        }
        writer.write_all(plain)?;
        chunk_buf.zeroize();
        remaining -= expected_plain as u64;
    }

    let mut trailing = [0u8; 1];
    if read_exact_or_eof(reader, &mut trailing)? != 0 {
        return Err(MobileCoreError::Crypto(
            "Encrypted file is truncated or has invalid length.".to_owned(),
        ));
    }
    writer.flush()?;
    Ok(parsed.plaintext_size)
}

pub fn encrypt_metadata(
    value: &ProtectedMetadata,
    vault_key: &VaultKey,
    ctx: &VaultContext,
    identity: &str,
) -> MobileResult<MetadataEnvelope> {
    validate_metadata(value)?;
    let label = metadata_label(ctx, identity)?;
    let mut salt = [0u8; 32];
    let mut iv = [0u8; 12];
    fill_random(&mut salt)?;
    fill_random(&mut iv)?;
    let mut derived = derive_hkdf_aes_key(vault_key, &salt, label.as_bytes())?;
    let key = new_aes_key(&derived)?;
    derived.zeroize();

    let mut plaintext = serde_json::to_vec(value)?;
    if plaintext.len() > MAX_METADATA_PLAINTEXT_BYTES {
        plaintext.zeroize();
        return Err(MobileCoreError::InvalidInput(
            "Protected metadata is too large.".to_owned(),
        ));
    }
    let sealed = key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(iv),
        Aad::from(label.as_bytes()),
        &mut plaintext,
    );
    if sealed.is_err() {
        plaintext.zeroize();
        return Err(MobileCoreError::Crypto("Failed to seal protected metadata.".to_owned()));
    }
    let ciphertext = STANDARD.encode(&plaintext);
    plaintext.zeroize();
    Ok(MetadataEnvelope {
        version: 1,
        salt: STANDARD.encode(salt),
        iv: STANDARD.encode(iv),
        ciphertext,
    })
}

pub fn decrypt_metadata(
    envelope: &MetadataEnvelope,
    vault_key: &VaultKey,
    ctx: &VaultContext,
    identity: &str,
) -> MobileResult<ProtectedMetadata> {
    if envelope.version != 1 || envelope.ciphertext.len() > MAX_METADATA_CIPHERTEXT_B64_CHARS {
        return Err(MobileCoreError::InvalidInput(
            "Invalid protected metadata envelope.".to_owned(),
        ));
    }
    let label = metadata_label(ctx, identity)?;
    let salt = decode_canonical_base64(&envelope.salt, Some(32))?;
    let iv_vec = decode_canonical_base64(&envelope.iv, Some(12))?;
    let iv: [u8; 12] = iv_vec.try_into().expect("validated length 12");
    let mut buf = decode_canonical_base64(&envelope.ciphertext, None)?;

    let mut derived = derive_hkdf_aes_key(vault_key, &salt, label.as_bytes())?;
    let key = new_aes_key(&derived)?;
    derived.zeroize();

    let plaintext = key
        .open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(label.as_bytes()), &mut buf)
        .map_err(|_| MobileCoreError::Crypto("Protected metadata authentication failed.".to_owned()))?;
    let parsed: ProtectedMetadata = serde_json::from_slice(plaintext)
        .map_err(|_| MobileCoreError::InvalidInput("Invalid protected metadata payload.".to_owned()))?;
    buf.zeroize();
    validate_metadata(&parsed)?;
    Ok(parsed)
}
