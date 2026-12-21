use ring::rand::{SecureRandom, SystemRandom};
use url::Url;

use crate::{MeshError, MeshResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPairingLink {
    pub server: String,
    pub code: String,
    pub name: Option<String>,
}

/// Parses a `roxifile://pair?server=...&code=rxp_...` pairing link, including when pasted
/// with surrounding whitespace or chat text.
pub fn parse_pairing_link(raw: &str) -> MeshResult<ParsedPairingLink> {
    let trimmed = raw.trim();
    let candidate = if let Some(start) = find_case_insensitive(trimmed, "roxifile://pair?") {
        trimmed[start..]
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
            .next()
            .unwrap_or("")
    } else {
        trimmed
    };

    if candidate.len() < "roxifile://pair?".len()
        || !candidate[.."roxifile://pair?".len()].eq_ignore_ascii_case("roxifile://pair?")
    {
        return Err(MeshError::Protocol(
            "invalid pairing link: expected roxifile://pair?server=...&code=rxp_...".to_owned(),
        ));
    }

    let query = &candidate["roxifile://pair?".len()..];
    let mut server: Option<String> = None;
    let mut code: Option<String> = None;
    let mut name: Option<String> = None;

    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "server" => server = Some(value.into_owned()),
            "code" => code = Some(value.into_owned()),
            "name" => name = Some(value.into_owned()),
            _ => {}
        }
    }

    let raw_server = server.as_deref().map(str::trim).unwrap_or("").trim_end_matches('/');
    let parsed_server = Url::parse(raw_server)
        .map_err(|_| MeshError::Protocol("pairing link contains an invalid server URL".to_owned()))?;
    if !matches!(parsed_server.scheme(), "http" | "https") || parsed_server.host().is_none() {
        return Err(MeshError::Protocol(
            "pairing link server URL must start with http:// or https://".to_owned(),
        ));
    }
    let clean_server = parsed_server.as_str().trim_end_matches('/').to_owned();

    let clean_code = code.as_deref().map(str::trim).unwrap_or("").to_owned();
    if !clean_code.starts_with("rxp_") || clean_code.len() > 128 {
        return Err(MeshError::Protocol(
            "pairing link must contain a valid rxp_ pairing code".to_owned(),
        ));
    }

    let clean_name = name.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        let clipped: String = s.chars().take(100).collect();
        clipped
    });

    Ok(ParsedPairingLink {
        server: clean_server,
        code: clean_code,
        name: clean_name,
    })
}

pub fn random_hex(byte_len: usize) -> MeshResult<String> {
    let mut bytes = vec![0u8; byte_len];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| MeshError::Protocol("failed to generate random bytes".to_owned()))?;
    Ok(crate::confined_fs::hex_lower(&bytes))
}

fn find_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    if haystack.len() < needle.len() {
        return None;
    }
    let lower_needle = needle.to_ascii_lowercase();
    let needle_len = lower_needle.len();
    for (idx, _) in haystack.char_indices() {
        if idx + needle_len <= haystack.len()
            && haystack.is_char_boundary(idx + needle_len)
            && haystack[idx..idx + needle_len].eq_ignore_ascii_case(&lower_needle)
        {
            return Some(idx);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_encoded_pairing_links() {
        let link = "roxifile://pair?server=https%3A%2F%2Ffiles.example.com%2F&code=rxp_abc123&name=My%20Linux";
        let parsed = parse_pairing_link(link).unwrap();
        assert_eq!(parsed.server, "https://files.example.com");
        assert_eq!(parsed.code, "rxp_abc123");
        assert_eq!(parsed.name.as_deref(), Some("My Linux"));
    }

    #[test]
    fn extracts_embedded_link_from_surrounding_text() {
        let raw = "  Click here: \"roxifile://pair?server=http://192.168.1.5:8000&code=rxp_xyz\"  ";
        let parsed = parse_pairing_link(raw).unwrap();
        assert_eq!(parsed.server, "http://192.168.1.5:8000");
        assert_eq!(parsed.code, "rxp_xyz");
        assert_eq!(parsed.name, None);
    }

    #[test]
    fn rejects_invalid_links_and_codes() {
        assert!(parse_pairing_link("https://files.example.com").is_err());
        assert!(parse_pairing_link("roxifile://pair?server=ftp://files.example.com&code=rxp_1").is_err());
        assert!(parse_pairing_link("roxifile://pair?server=https://files.example.com&code=bad_1").is_err());
        assert!(parse_pairing_link("roxifile://pair?server=not-a-url&code=rxp_1").is_err());
    }

    #[test]
    fn random_hex_generates_expected_length() {
        let token = random_hex(32).unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(token, random_hex(32).unwrap());
    }
}
