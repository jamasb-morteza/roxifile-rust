//! Distinct byte units at storage and wire boundaries, sharing ByteCount's invariant.
use super::{ByteCount, TransferError};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

macro_rules! byte_unit {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name(ByteCount);

        impl $name {
            pub const ZERO: Self = Self(ByteCount::ZERO);
            pub const MAX: Self = Self(ByteCount::MAX);

            pub fn new(value: u64) -> Result<Self, TransferError> {
                ByteCount::new(value).map(Self)
            }

            pub fn from_db(value: i64) -> Result<Self, TransferError> {
                ByteCount::from_db(value).map(Self)
            }

            pub const fn to_db(self) -> i64 {
                self.0.to_db()
            }

            pub const fn get(self) -> u64 {
                self.0.get()
            }

            pub const fn bytes(self) -> ByteCount {
                self.0
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(&self.get())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = String::deserialize(deserializer)?;
                ByteCount::parse_decimal(&value)
                    .map(Self)
                    .map_err(serde::de::Error::custom)
            }
        }
    };
}

byte_unit!(FileSize);
byte_unit!(ByteOffset);
byte_unit!(ByteLength);

impl ByteOffset {
    pub fn advance(self, length: ByteLength) -> Result<Self, TransferError> {
        self.0.checked_add(length.0).map(Self)
    }

    pub fn distance_from(self, start: Self) -> Result<ByteLength, TransferError> {
        self.0.checked_sub(start.0).map(ByteLength)
    }
}

/// Half-open range [start, end), including empty ranges at EOF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    start: ByteOffset,
    end: ByteOffset,
}

impl ByteRange {
    pub fn new(start: ByteOffset, length: ByteLength, size: FileSize) -> Result<Self, TransferError> {
        let end = start.advance(length)?;
        if end.get() > size.get() {
            return Err(TransferError::InvalidByteCount);
        }
        Ok(Self { start, end })
    }

    pub const fn start(self) -> ByteOffset {
        self.start
    }

    pub const fn end(self) -> ByteOffset {
        self.end
    }

    pub fn len(self) -> ByteLength {
        ByteLength(ByteCount(self.end.get() - self.start.get()))
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_bounds_and_checked_arithmetic() {
        assert_eq!(FileSize::from_db(i64::MAX).unwrap(), FileSize::MAX);
        assert_eq!(FileSize::MAX.to_db(), i64::MAX);
        assert!(FileSize::from_db(-1).is_err());
        assert!(ByteOffset::new(i64::MAX as u64 + 1).is_err());
        assert!(ByteOffset::MAX.advance(ByteLength::new(1).unwrap()).is_err());
        assert!(ByteOffset::ZERO.distance_from(ByteOffset::new(1).unwrap()).is_err());
    }

    #[test]
    fn ranges_are_half_open_and_bounded_by_file_size() {
        let size = FileSize::new(12).unwrap();
        let range = ByteRange::new(ByteOffset::new(8).unwrap(), ByteLength::new(4).unwrap(), size).unwrap();
        assert_eq!(range.end().get(), 12);
        assert_eq!(range.len().get(), 4);
        assert!(
            ByteRange::new(ByteOffset::new(12).unwrap(), ByteLength::ZERO, size)
                .unwrap()
                .is_empty()
        );
        assert!(ByteRange::new(ByteOffset::new(12).unwrap(), ByteLength::new(1).unwrap(), size).is_err());
        assert!(ByteRange::new(ByteOffset::new(13).unwrap(), ByteLength::ZERO, size).is_err());
    }

    #[test]
    fn json_preserves_exact_values_and_rejects_noncanonical_input() {
        for n in [0, 9_007_199_254_740_993, i64::MAX as u64] {
            let size = FileSize::new(n).unwrap();
            let wire = serde_json::to_string(&size).unwrap();
            assert_eq!(wire, format!("\"{n}\""));
            assert_eq!(serde_json::from_str::<FileSize>(&wire).unwrap(), size);
            assert_eq!(serde_json::from_str::<ByteOffset>(&wire).unwrap().get(), n);
            assert_eq!(serde_json::from_str::<ByteLength>(&wire).unwrap().get(), n);
        }
        for invalid in [
            "1",
            "null",
            "\"-1\"",
            "\"+1\"",
            "\"01\"",
            "\"1.0\"",
            "\"1e3\"",
            "\" 1\"",
            "\"\"",
            "\"9223372036854775808\"",
        ] {
            assert!(serde_json::from_str::<FileSize>(invalid).is_err(), "{invalid}");
        }
    }
}
