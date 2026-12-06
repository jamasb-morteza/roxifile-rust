//! Public ROXIF001 geometry only; never decrypt or handle user keys.
pub(crate) const HEADER_BYTES: usize = 64;
const CHUNK_BYTES: u64 = 1024 * 1024;
const TAG_BYTES: u64 = 16;

pub(crate) fn ciphertext_size(header: &[u8; HEADER_BYTES], session: u64) -> Option<u64> {
    if &header[..8] != b"ROXIF001"
        || u64::from_be_bytes(header[48..56].try_into().ok()?) != session
        || session == 0
        || u64::from(u32::from_be_bytes(header[56..60].try_into().ok()?)) != CHUNK_BYTES
        || header[60..64] != [0; 4]
    {
        return None;
    }
    let plaintext = u64::from_be_bytes(header[40..48].try_into().ok()?);
    if plaintext > 9_007_199_254_740_991 {
        return None;
    }
    let chunks = plaintext.div_ceil(CHUNK_BYTES).max(1);
    if chunks > u64::from(u32::MAX) {
        return None;
    }
    plaintext
        .checked_add(HEADER_BYTES as u64)?
        .checked_add(chunks.checked_mul(TAG_BYTES)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ciphertext_size_includes_one_tag_even_for_empty_plaintext() {
        let mut header = [0; HEADER_BYTES];
        header[..8].copy_from_slice(b"ROXIF001");
        header[48..56].copy_from_slice(&7_u64.to_be_bytes());
        header[56..60].copy_from_slice(&(CHUNK_BYTES as u32).to_be_bytes());
        for (size, expected) in [
            (0, 80),
            (1, 81),
            (CHUNK_BYTES - 1, CHUNK_BYTES + 79),
            (CHUNK_BYTES, CHUNK_BYTES + 80),
            (CHUNK_BYTES + 1, CHUNK_BYTES + 97),
            (2 * CHUNK_BYTES, 2 * CHUNK_BYTES + 96),
        ] {
            header[40..48].copy_from_slice(&size.to_be_bytes());
            assert_eq!(ciphertext_size(&header, 7), Some(expected));
            assert_eq!(ciphertext_size(&header, 8), None);
        }
        for size in [u64::MAX, 9_007_199_254_740_992, u64::from(u32::MAX) * CHUNK_BYTES + 1] {
            header[40..48].copy_from_slice(&size.to_be_bytes());
            assert_eq!(ciphertext_size(&header, 7), None);
        }
        header[40..48].copy_from_slice(&0_u64.to_be_bytes());
        header[63] = 1;
        assert_eq!(ciphertext_size(&header, 7), None);
    }
}
