/// A conservative signature hint, not a decoder or proof of safe active content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentType {
    Unknown,
    Png,
    Jpeg,
    Gif,
    Pdf,
    Zip,
    Webp,
    Avif,
    Mp3,
    Ogg,
    Flac,
    Mp4,
    Wav,
}

impl ContentType {
    pub fn detect(prefix: &[u8]) -> Self {
        if prefix.starts_with(b"\x89PNG\r\n\x1a\n") {
            Self::Png
        } else if prefix.starts_with(b"\xff\xd8\xff") {
            Self::Jpeg
        } else if prefix.starts_with(b"GIF87a") || prefix.starts_with(b"GIF89a") {
            Self::Gif
        } else if prefix.starts_with(b"%PDF-") {
            Self::Pdf
        } else if prefix.starts_with(b"PK\x03\x04") || prefix.starts_with(b"PK\x05\x06") {
            Self::Zip
        } else if prefix.starts_with(b"RIFF") && prefix.get(8..12) == Some(b"WEBP") {
            Self::Webp
        } else if prefix.starts_with(b"RIFF") && prefix.get(8..12) == Some(b"WAVE") {
            Self::Wav
        } else if prefix.get(4..8) == Some(b"ftyp") && matches!(prefix.get(8..12), Some(b"avif" | b"avis")) {
            Self::Avif
        } else if prefix.starts_with(b"ID3")
            && prefix.len() >= 10
            && matches!(prefix[3], 2..=4)
            && prefix[4] != 255
            && prefix[6..10].iter().all(|n| *n < 128)
        {
            Self::Mp3
        } else if prefix.starts_with(b"OggS") {
            Self::Ogg
        } else if prefix.starts_with(b"fLaC") {
            Self::Flac
        } else if prefix.get(4..8) == Some(b"ftyp") && prefix.len() >= 12 {
            Self::Mp4
        } else {
            Self::Unknown
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Unknown => "application/octet-stream",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Pdf => "application/pdf",
            Self::Zip => "application/zip",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Mp3 => "audio/mpeg",
            Self::Ogg => "application/ogg",
            Self::Flac => "audio/flac",
            Self::Mp4 => "application/mp4",
            Self::Wav => "audio/wav",
        }
    }

    pub fn source(self) -> &'static str {
        if self == Self::Unknown { "unknown" } else { "signature" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_signatures_and_falls_back_safely() {
        assert_eq!(ContentType::detect(b"\x89PNG\r\n\x1a\nrest"), ContentType::Png);
        assert_eq!(ContentType::detect(b"\xff\xd8\xff\xe0"), ContentType::Jpeg);
        assert_eq!(ContentType::detect(b"RIFF\0\0\0\0WEBP"), ContentType::Webp);
        assert_eq!(ContentType::detect(b"RIFF\0\0\0\0WAVE"), ContentType::Wav);
        assert_eq!(ContentType::detect(b"fLaC\0\0\0\x22"), ContentType::Flac);
        assert_eq!(ContentType::detect(b"OggS\0\x02"), ContentType::Ogg);
        assert_eq!(ContentType::detect(b"\0\0\0\x18ftypisom"), ContentType::Mp4);
        assert_eq!(ContentType::detect(b"<svg></svg>"), ContentType::Unknown);
        assert_eq!(ContentType::Unknown.source(), "unknown");
        assert_eq!(ContentType::Png.mime(), "image/png");
        assert_eq!(ContentType::Png.source(), "signature");
    }
}
