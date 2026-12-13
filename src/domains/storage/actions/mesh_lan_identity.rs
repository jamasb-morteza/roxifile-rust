use ring::signature::{ED25519, UnparsedPublicKey};

pub(super) fn decode<const N: usize>(value: &str) -> Option<[u8; N]> {
    if value.len() != 2 * N || !value.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)) {
        return None;
    }
    let mut result = [0; N];
    for (out, pair) in result.iter_mut().zip(value.as_bytes().as_chunks::<2>().0) {
        *out = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(result)
}

pub(super) fn validate(
    device_id: i64,
    version: Option<i32>,
    key: Option<&str>,
    proof: Option<&str>,
) -> laravel::Result<(i32, Option<String>)> {
    let bad = || laravel::abort_with(422, "Invalid LAN identity capability or possession proof.");
    match (version.unwrap_or(0), key, proof) {
        (v @ (0 | 1), None, None) => Ok((v, None)),
        (2, Some(key), Some(proof)) => {
            let public = decode::<32>(key).ok_or_else(bad)?;
            let signature = decode::<64>(proof).ok_or_else(bad)?;
            let message = format!("roxifile/lan-identity/2:{device_id}:{key}");
            UnparsedPublicKey::new(&ED25519, public)
                .verify(message.as_bytes(), &signature)
                .map_err(|_| bad())?;
            Ok((2, Some(key.to_owned())))
        }
        _ => Err(bad()),
    }
}
