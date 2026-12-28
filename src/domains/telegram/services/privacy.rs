//! Telegram privacy helpers: recognizable client device label, zeroizing secret
//! wrapper, and deterministic log/error redaction.
use std::fmt;
use std::sync::atomic::{Ordering, compiler_fence};

/// Recognizable session name shown in Telegram -> Settings -> Devices.
pub const TELEGRAM_CLIENT_DEVICE_MODEL: &str = "RoxiFile Web";

const MAX_REDACTED_LEN: usize = 512;

const SENSITIVE_KEYS: &[&str] = &[
    "password",
    "passwd",
    "pass",
    "code",
    "otp",
    "api_hash",
    "bot_token",
    "token",
    "owner_token",
    "session_id",
    "encrypted_snapshot",
    "cookie",
    "authorization",
    "secret",
];

/// Holds transient Telegram credentials (OTP codes, 2FA passwords, bot tokens)
/// without exposing them in `Debug`/`Display` output, wiping backing bytes on drop.
pub struct RedactedSecret(Vec<u8>);

impl RedactedSecret {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn from_string(value: String) -> Self {
        Self(value.into_bytes())
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl Drop for RedactedSecret {
    fn drop(&mut self) {
        self.0.fill(0);
        compiler_fence(Ordering::SeqCst);
    }
}

impl fmt::Debug for RedactedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for RedactedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Sanitize untrusted error/log text before writing to logs so OTP codes, 2FA
/// passwords, bot tokens, QR login tokens, proxy credentials, challenge IDs,
/// session identifiers, and encrypted snapshots never leak.
pub fn redact_log_text(raw: &str) -> String {
    let normalized: String = raw
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' | '\t' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();

    let s = redact_proxy_credentials(&normalized);
    let s = redact_tg_login_tokens(&s);
    let s = redact_roxi_tokens(&s);
    let s = redact_bot_tokens(&s);
    let s = redact_kv_secrets(&s);
    let s = redact_eyj_blobs(&s);

    if s.chars().count() > MAX_REDACTED_LEN {
        s.chars().take(MAX_REDACTED_LEN).collect()
    } else {
        s
    }
}

fn is_url_token_delim(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '"' | '\'' | '&' | ')' | ']' | ',' | ';' | '>' | '<')
}

fn redact_tg_login_tokens(input: &str) -> String {
    const NEEDLE: &str = "tg://login?token=";
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;

    while let Some(rel) = lower[pos..].find(NEEDLE) {
        let start = pos + rel;
        let val_start = start + NEEDLE.len();
        out.push_str(&input[pos..val_start]);
        out.push_str("[REDACTED]");
        let mut end = val_start;
        for (off, ch) in input[val_start..].char_indices() {
            if is_url_token_delim(ch) {
                break;
            }
            end = val_start + off + ch.len_utf8();
        }
        pos = end;
    }
    out.push_str(&input[pos..]);
    out
}

fn redact_proxy_credentials(input: &str) -> String {
    const SCHEMES: &[&str] = &["socks5h://", "socks5://", "https://", "http://"];
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;

    while pos < input.len() {
        let next = SCHEMES
            .iter()
            .filter_map(|scheme| lower[pos..].find(scheme).map(|rel| (pos + rel, scheme.len())))
            .min_by_key(|(idx, _)| *idx);
        let Some((start, scheme_len)) = next else {
            out.push_str(&input[pos..]);
            break;
        };
        let auth_start = start + scheme_len;
        let authority_end = input[auth_start..]
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '"' | '\'' | ')' | ']' | ',' | ';'))
            .map_or(input.len(), |rel| auth_start + rel);

        let authority = &input[auth_start..authority_end];
        if let Some(at_rel) = authority.rfind('@') {
            out.push_str(&input[pos..auth_start]);
            out.push_str("[REDACTED]@");
            pos = auth_start + at_rel + 1;
        } else {
            out.push_str(&input[pos..authority_end]);
            pos = authority_end;
        }
    }
    out
}

fn redact_roxi_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut pos = 0;

    while pos < bytes.len() {
        let rest = &input[pos..];
        let matched_len = if rest.starts_with("rxtg_auth_") {
            Some("rxtg_auth_".len())
        } else if rest.starts_with("rxtg_") {
            Some("rxtg_".len())
        } else {
            None
        };

        if let Some(prefix_len) = matched_len {
            let prev_is_word = pos > 0 && is_ident_byte(bytes[pos - 1]);
            let after_prefix = pos + prefix_len;
            let mut end = after_prefix;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if !prev_is_word && end > after_prefix {
                out.push_str("[REDACTED_TOKEN]");
                pos = end;
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn redact_bot_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut pos = 0;

    while pos < bytes.len() {
        if bytes[pos].is_ascii_digit() && (pos == 0 || !is_ident_byte(bytes[pos - 1])) {
            let mut digit_end = pos;
            while digit_end < bytes.len() && bytes[digit_end].is_ascii_digit() {
                digit_end += 1;
            }
            let digit_len = digit_end - pos;
            if (5..=16).contains(&digit_len) && digit_end < bytes.len() && bytes[digit_end] == b':' {
                let mut secret_end = digit_end + 1;
                while secret_end < bytes.len()
                    && (bytes[secret_end].is_ascii_alphanumeric() || matches!(bytes[secret_end], b'_' | b'-'))
                {
                    secret_end += 1;
                }
                let secret_len = secret_end - (digit_end + 1);
                let next_is_word = secret_end < bytes.len() && is_ident_byte(bytes[secret_end]);
                if secret_len >= 20 && !next_is_word {
                    out.push_str("[REDACTED_BOT_TOKEN]");
                    pos = secret_end;
                    continue;
                }
            }
        }

        let ch = input[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn redact_kv_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;

    while pos < bytes.len() {
        if is_key_start(bytes[pos]) && (pos == 0 || !is_ident_byte(bytes[pos - 1])) {
            let mut key_end = pos;
            while key_end < bytes.len() && (bytes[key_end].is_ascii_alphanumeric() || bytes[key_end] == b'_') {
                key_end += 1;
            }
            let key = &input[pos..key_end];
            let lower_key = key.to_ascii_lowercase();

            if SENSITIVE_KEYS.contains(&lower_key.as_str()) {
                let mut sep = key_end;
                while sep < bytes.len() && matches!(bytes[sep], b'"' | b'\'') {
                    sep += 1;
                }
                while sep < bytes.len() && bytes[sep] == b' ' {
                    sep += 1;
                }
                if sep < bytes.len() && matches!(bytes[sep], b'=' | b':') {
                    let mut val_start = sep + 1;
                    while val_start < bytes.len() && bytes[val_start] == b' ' {
                        val_start += 1;
                    }
                    let mut val_end = val_start;
                    if val_start < bytes.len() && matches!(bytes[val_start], b'"' | b'\'') {
                        let quote = bytes[val_start];
                        val_end = val_start + 1;
                        while val_end < bytes.len() && bytes[val_end] != quote {
                            if bytes[val_end] == b'\\' && val_end + 1 < bytes.len() {
                                val_end += 2;
                            } else {
                                val_end += 1;
                            }
                        }
                        if val_end < bytes.len() && bytes[val_end] == quote {
                            val_end += 1;
                        }
                    } else {
                        while val_end < bytes.len() {
                            let ch = input[val_end..].chars().next().unwrap();
                            if ch.is_whitespace() || matches!(ch, ',' | ';' | '&' | ')' | ']' | '}') {
                                break;
                            }
                            val_end += ch.len_utf8();
                        }
                    }

                    if val_end > val_start {
                        out.push_str(key);
                        out.push_str("=[REDACTED]");
                        pos = val_end;
                        continue;
                    }
                }
            }
        }

        let ch = input[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn redact_eyj_blobs(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;

    while pos < bytes.len() {
        if input[pos..].starts_with("eyJ") && (pos == 0 || !is_ident_byte(bytes[pos - 1])) {
            let mut end = pos;
            while end < bytes.len() && is_base64_blob_byte(bytes[end]) {
                end += 1;
            }
            if end - pos >= 40 {
                out.push_str("[REDACTED_SECRET]");
                pos = end;
                continue;
            }
        }

        let ch = input[pos..].chars().next().unwrap();
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_key_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_base64_blob_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_secret_hides_value_in_debug_and_display_and_clears_bytes() {
        let secret = RedactedSecret::from_string("super-secret-2fa-pw".to_owned());
        assert_eq!(secret.len(), 19);
        assert!(!secret.is_empty());
        assert_eq!(secret.as_str(), Some("super-secret-2fa-pw"));
        assert_eq!(secret.as_bytes(), b"super-secret-2fa-pw");
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
        assert_eq!(format!("{secret}"), "[REDACTED]");
        drop(secret);
    }

    #[test]
    fn redact_log_text_strips_all_telegram_secrets_and_control_chars() {
        assert_eq!(TELEGRAM_CLIENT_DEVICE_MODEL, "RoxiFile Web");

        let cases = [
            (
                "login url tg://login?token=AbCdEfGhIjKlMnOpQrStUvWxYz12345 failed",
                "AbCdEfGhIjKlMnOpQrStUvWxYz12345",
                "tg://login?token=[REDACTED]",
            ),
            (
                "proxy error socks5://alice:s3cr3tPass@proxy.example:1080 timeout",
                "s3cr3tPass",
                "socks5://[REDACTED]@proxy.example:1080",
            ),
            (
                "proxy http://user:pass@127.0.0.1:8080 refused",
                "user:pass",
                "http://[REDACTED]@127.0.0.1:8080",
            ),
            (
                "challenge rxtg_auth_0123456789abcdef0123456789abcdef expired",
                "0123456789abcdef0123456789abcdef",
                "[REDACTED_TOKEN]",
            ),
            (
                "invite rxtg_deadbeefcafebabe00112233445566778899aabbccddeeff rejected",
                "deadbeefcafebabe",
                "[REDACTED_TOKEN]",
            ),
            (
                "bot 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw invalid",
                "AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw",
                "[REDACTED_BOT_TOKEN]",
            ),
            (
                "failed code=54321 password=\"My2FAPassword!\" otp:987654",
                "My2FAPassword",
                "password=[REDACTED]",
            ),
            (
                "context api_hash=0123456789abcdef0123456789abcdef owner_token=abc-def-123 session_id:99412",
                "99412",
                "session_id=[REDACTED]",
            ),
            (
                "snapshot encrypted_snapshot=opaque-value authorization: Bearer xyz987 cookie=\"sid=abc\"",
                "opaque-value",
                "encrypted_snapshot=[REDACTED]",
            ),
            (
                "blob eyJpdiI6IjEyMzQ1Njc4OTAxMjM0NTYiLCJ2YWx1ZSI6InNlY3JldC1kYXRhIn0= end",
                "eyJpdiI6IjEyMzQ1Njc4",
                "[REDACTED_SECRET]",
            ),
        ];

        for (input, forbidden, expected_fragment) in cases {
            let clean = redact_log_text(input);
            assert!(!clean.contains(forbidden), "leaked {forbidden} in {clean}");
            assert!(
                clean.contains(expected_fragment),
                "expected {expected_fragment} in {clean}"
            );
        }

        let kv = redact_log_text("code=54321\notp:987654\tapi_hash=deadbeef\r\n");
        assert!(!kv.contains("54321"));
        assert!(!kv.contains("987654"));
        assert!(!kv.contains("deadbeef"));
        assert!(!kv.contains('\n') && !kv.contains('\r') && !kv.contains('\t'));

        let long_input = "a".repeat(900);
        assert_eq!(redact_log_text(&long_input).chars().count(), MAX_REDACTED_LEN);
    }
}
