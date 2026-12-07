use ring::hmac;
use sha2::{Digest, Sha256};

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub const TOTP_PERIOD_SECS: i64 = 30;
pub const TOTP_DIGITS: u32 = 6;

pub fn base32_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for &b in bytes {
        buffer = (buffer << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

pub fn base32_decode(raw: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(raw.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits: u8 = 0;
    for ch in raw.chars() {
        if ch == '=' || ch.is_ascii_whitespace() || ch == '-' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let val = BASE32_ALPHABET.iter().position(|&c| c as char == upper)? as u32;
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

pub fn generate_secret_base32() -> laravel::Result<String> {
    let mut raw = [0u8; 20];
    getrandom::fill(&mut raw).map_err(|_| laravel::abort_with(500, "Randomness unavailable."))?;
    Ok(base32_encode(&raw))
}

pub fn compute_totp_code(secret_bytes: &[u8], time_step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret_bytes);
    let msg = time_step.to_be_bytes();
    let sig = hmac::sign(&key, &msg);
    let mac = sig.as_ref();
    let offset = (mac[mac.len() - 1] & 0x0f) as usize;
    let binary = (u32::from(mac[offset] & 0x7f) << 24)
        | (u32::from(mac[offset + 1]) << 16)
        | (u32::from(mac[offset + 2]) << 8)
        | u32::from(mac[offset + 3]);
    let modulo = 10u32.pow(TOTP_DIGITS);
    format!("{:0width$}", binary % modulo, width = TOTP_DIGITS as usize)
}

/// Constant-time string comparison for 6-digit TOTP codes across [-1, 0, +1] steps,
/// enforcing `candidate_step > last_used_step` to block code replay within the same window.
pub fn verify_totp_code(secret_base32: &str, code: &str, unix_secs: i64, last_used_step: Option<i64>) -> Option<i64> {
    let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != TOTP_DIGITS as usize {
        return None;
    }
    let secret = base32_decode(secret_base32)?;
    let base_step = unix_secs.div_euclid(TOTP_PERIOD_SECS);
    for delta in [-1i64, 0, 1] {
        let step = base_step + delta;
        if let Some(last) = last_used_step
            && step <= last
        {
            continue;
        }
        let expected = compute_totp_code(&secret, step);
        if constant_time_eq(digits.as_bytes(), expected.as_bytes()) {
            return Some(step);
        }
    }
    None
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn build_otpauth_uri(issuer: &str, account_email: &str, secret_base32: &str) -> String {
    let enc_issuer = url::form_urlencoded::byte_serialize(issuer.as_bytes()).collect::<String>();
    let label = format!("{issuer}:{account_email}");
    let enc_label = url::form_urlencoded::byte_serialize(label.as_bytes()).collect::<String>();
    format!(
        "otpauth://totp/{enc_label}?secret={secret_base32}&issuer={enc_issuer}&algorithm=SHA1&digits={TOTP_DIGITS}&period={TOTP_PERIOD_SECS}"
    )
}

pub fn generate_recovery_codes() -> laravel::Result<Vec<String>> {
    const CHARSET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
    let mut codes = Vec::with_capacity(8);
    for _ in 0..8 {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).map_err(|_| laravel::abort_with(500, "Randomness unavailable."))?;
        let mut s = String::with_capacity(9);
        for (i, b) in raw.into_iter().enumerate() {
            if i == 4 {
                s.push('-');
            }
            s.push(CHARSET[(b as usize) % CHARSET.len()] as char);
        }
        codes.push(s);
    }
    Ok(codes)
}

pub fn hash_recovery_code(raw: &str) -> String {
    let normalized: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let digest = Sha256::digest(normalized.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_sha1_vector_and_replay_protection() {
        // RFC 6238 Appendix B test vector for SHA1 secret "12345678901234567890" at T = 59s (step = 1):
        // 8-digit vector is 94287082 -> 6-digit mod 1_000_000 is 287082.
        let secret_b32 = base32_encode(b"12345678901234567890");
        assert_eq!(secret_b32, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(compute_totp_code(b"12345678901234567890", 1), "287082");

        // Verified once at step 1 -> succeeds; second attempt at step 1 or earlier is blocked.
        let used_step = verify_totp_code(&secret_b32, "287082", 59, None);
        assert_eq!(used_step, Some(1));
        assert_eq!(verify_totp_code(&secret_b32, "287082", 59, used_step), None);

        // Wrong code fails closed.
        assert_eq!(verify_totp_code(&secret_b32, "000000", 59, None), None);
    }
}
