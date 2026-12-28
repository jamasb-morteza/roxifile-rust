//! Bounded, pure-Rust EXIF and image dimension parser for verified raster images.

pub const MAX_EXIF_INSPECT_BYTES: usize = 256 * 1024;
const MAX_CONTAINER_SEGMENTS: usize = 256;
const MAX_RIFF_CHUNKS: usize = 128;
const MAX_IFD_ENTRIES: usize = 256;
const MAX_DIMENSION: i32 = 65_535;
const MAX_ISO: i32 = 10_000_000;
const MAX_TEXT_CHARS: usize = 120;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtractedMediaMetadata {
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub orientation: Option<i16>,
    pub taken_at: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub iso: Option<i32>,
    pub f_number: Option<f64>,
    pub exposure_time: Option<String>,
    pub focal_length_mm: Option<f64>,
    pub gps_latitude: Option<f64>,
    pub gps_longitude: Option<f64>,
}

impl ExtractedMediaMetadata {
    pub fn is_empty(&self) -> bool {
        self.width.is_none()
            && self.height.is_none()
            && self.orientation.is_none()
            && self.taken_at.is_none()
            && self.camera_make.is_none()
            && self.camera_model.is_none()
            && self.lens_model.is_none()
            && self.iso.is_none()
            && self.f_number.is_none()
            && self.exposure_time.is_none()
            && self.focal_length_mm.is_none()
            && self.gps_latitude.is_none()
            && self.gps_longitude.is_none()
    }
}

pub fn extract_image_metadata(bytes: &[u8], mime_hint: &str) -> ExtractedMediaMetadata {
    if mime_hint.eq_ignore_ascii_case("image/svg+xml")
        || (!mime_hint.is_empty() && !mime_hint.to_ascii_lowercase().starts_with("image/"))
    {
        return ExtractedMediaMetadata::default();
    }

    let data = &bytes[..bytes.len().min(MAX_EXIF_INSPECT_BYTES)];
    let mut out = ExtractedMediaMetadata::default();

    if data.starts_with(b"\xff\xd8\xff") {
        parse_jpeg(data, &mut out);
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        parse_png(data, &mut out);
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        parse_webp(data, &mut out);
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        parse_gif(data, &mut out);
    } else if is_tiff_header(data) {
        parse_tiff(data, &mut out);
    }

    if out.width.is_some_and(|w| !(1..=MAX_DIMENSION).contains(&w)) {
        out.width = None;
    }
    if out.height.is_some_and(|h| !(1..=MAX_DIMENSION).contains(&h)) {
        out.height = None;
    }
    out
}

fn parse_jpeg(data: &[u8], out: &mut ExtractedMediaMetadata) {
    let mut pos = 2_usize;
    let mut exif_parsed = false;

    for _ in 0..MAX_CONTAINER_SEGMENTS {
        let Some(&b) = data.get(pos) else { break };
        if b != 0xff {
            break;
        }
        while data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let Some(&marker) = data.get(pos) else { break };
        pos += 1;

        if marker == 0xd9 || marker == 0xda {
            break;
        }
        if marker == 0x00 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }

        let Some(len_u16) = read_u16_be(data, pos) else { break };
        let seg_len = usize::from(len_u16);
        if seg_len < 2 {
            break;
        }
        let payload_start = pos.saturating_add(2);
        let Some(payload_end) = pos.checked_add(seg_len) else {
            break;
        };
        let Some(payload) = data.get(payload_start..payload_end) else {
            break;
        };

        if marker == 0xe1
            && !exif_parsed
            && let Some(tiff) = payload.strip_prefix(b"Exif\0\0")
        {
            parse_tiff(tiff, out);
            exif_parsed = true;
        } else if is_jpeg_sof(marker)
            && payload.len() >= 5
            && let (Some(h), Some(w)) = (read_u16_be(payload, 1), read_u16_be(payload, 3))
        {
            set_dimension(&mut out.width, i32::from(w));
            set_dimension(&mut out.height, i32::from(h));
        }

        pos = payload_end;
    }
}

fn is_jpeg_sof(marker: u8) -> bool {
    matches!(
        marker,
        0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
    )
}

fn parse_png(data: &[u8], out: &mut ExtractedMediaMetadata) {
    let mut pos = 8_usize;
    let mut exif_parsed = false;

    for _ in 0..MAX_CONTAINER_SEGMENTS {
        let Some(len_u32) = read_u32_be(data, pos) else { break };
        let Some(chunk_type) = data.get(pos.saturating_add(4)..pos.saturating_add(8)) else {
            break;
        };
        let data_start = pos.saturating_add(8);
        let Some(chunk_len) = usize::try_from(len_u32).ok() else {
            break;
        };
        let Some(data_end) = data_start.checked_add(chunk_len) else {
            break;
        };
        let Some(payload) = data.get(data_start..data_end) else {
            break;
        };

        if chunk_type == b"IHDR" && payload.len() >= 8 {
            if let (Some(w), Some(h)) = (read_u32_be(payload, 0), read_u32_be(payload, 4)) {
                if let Ok(wi) = i32::try_from(w) {
                    set_dimension(&mut out.width, wi);
                }
                if let Ok(hi) = i32::try_from(h) {
                    set_dimension(&mut out.height, hi);
                }
            }
        } else if chunk_type == b"eXIf" && !exif_parsed {
            let tiff = payload.strip_prefix(b"Exif\0\0").unwrap_or(payload);
            parse_tiff(tiff, out);
            exif_parsed = true;
        } else if chunk_type == b"IEND" {
            break;
        }

        let Some(next) = data_end.checked_add(4) else { break };
        pos = next;
    }
}

fn parse_webp(data: &[u8], out: &mut ExtractedMediaMetadata) {
    let mut pos = 12_usize;
    let mut exif_parsed = false;

    for _ in 0..MAX_RIFF_CHUNKS {
        let Some(fourcc) = data.get(pos..pos.saturating_add(4)) else {
            break;
        };
        let Some(size_u32) = read_u32_le(data, pos.saturating_add(4)) else {
            break;
        };
        let Ok(size) = usize::try_from(size_u32) else {
            break;
        };
        let payload_start = pos.saturating_add(8);
        let Some(payload_end) = payload_start.checked_add(size) else {
            break;
        };
        let Some(payload) = data.get(payload_start..payload_end) else {
            break;
        };

        match fourcc {
            b"VP8X" if payload.len() >= 10 => {
                if let (Some(w), Some(h)) = (read_u24_le(payload, 4), read_u24_le(payload, 7)) {
                    set_dimension(&mut out.width, i32::try_from(w.saturating_add(1)).unwrap_or(0));
                    set_dimension(&mut out.height, i32::try_from(h.saturating_add(1)).unwrap_or(0));
                }
            }
            b"VP8 " if payload.len() >= 10 && payload.get(3..6) == Some(&[0x9d, 0x01, 0x2a]) => {
                if let (Some(w), Some(h)) = (read_u16_le(payload, 6), read_u16_le(payload, 8)) {
                    set_dimension(&mut out.width, i32::from(w & 0x3fff));
                    set_dimension(&mut out.height, i32::from(h & 0x3fff));
                }
            }
            b"VP8L" if payload.len() >= 5 && payload[0] == 0x2f => {
                if let Some(bits) = read_u32_le(payload, 1) {
                    let w = (bits & 0x3fff).saturating_add(1);
                    let h = ((bits >> 14) & 0x3fff).saturating_add(1);
                    set_dimension(&mut out.width, i32::try_from(w).unwrap_or(0));
                    set_dimension(&mut out.height, i32::try_from(h).unwrap_or(0));
                }
            }
            b"EXIF" if !exif_parsed => {
                let tiff = payload.strip_prefix(b"Exif\0\0").unwrap_or(payload);
                parse_tiff(tiff, out);
                exif_parsed = true;
            }
            _ => {}
        }

        let padded = size.saturating_add(size & 1);
        let Some(next) = payload_start.checked_add(padded) else {
            break;
        };
        pos = next;
    }
}

fn parse_gif(data: &[u8], out: &mut ExtractedMediaMetadata) {
    if let (Some(w), Some(h)) = (read_u16_le(data, 6), read_u16_le(data, 8)) {
        set_dimension(&mut out.width, i32::from(w));
        set_dimension(&mut out.height, i32::from(h));
    }
}

fn is_tiff_header(data: &[u8]) -> bool {
    data.len() >= 8 && (data.starts_with(b"II\x2a\x00") || data.starts_with(b"MM\x00\x2a"))
}

#[derive(Clone, Copy)]
enum ByteOrder {
    Little,
    Big,
}

impl ByteOrder {
    fn u16(self, data: &[u8], offset: usize) -> Option<u16> {
        match self {
            Self::Little => read_u16_le(data, offset),
            Self::Big => read_u16_be(data, offset),
        }
    }

    fn u32(self, data: &[u8], offset: usize) -> Option<u32> {
        match self {
            Self::Little => read_u32_le(data, offset),
            Self::Big => read_u32_be(data, offset),
        }
    }
}

fn parse_tiff(tiff: &[u8], out: &mut ExtractedMediaMetadata) {
    let order = if tiff.starts_with(b"II") {
        ByteOrder::Little
    } else if tiff.starts_with(b"MM") {
        ByteOrder::Big
    } else {
        return;
    };

    if order.u16(tiff, 2) != Some(42) {
        return;
    }
    let Some(ifd0_off) = order.u32(tiff, 4).and_then(|v| usize::try_from(v).ok()) else {
        return;
    };
    if ifd0_off < 8 || ifd0_off >= tiff.len() {
        return;
    }

    let mut exif_ifd: Option<usize> = None;
    let mut gps_ifd: Option<usize> = None;
    let mut ifd0_datetime: Option<String> = None;
    let mut tiff_width: Option<i32> = None;
    let mut tiff_height: Option<i32> = None;

    for_each_ifd_entry(tiff, order, ifd0_off, |tag, field_type, count, val_off| match tag {
        0x0100 => {
            if let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off) {
                tiff_width = Some(v);
            }
        }
        0x0101 => {
            if let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off) {
                tiff_height = Some(v);
            }
        }
        0x010f => {
            if out.camera_make.is_none() {
                out.camera_make = read_ascii(tiff, order, field_type, count, val_off);
            }
        }
        0x0110 => {
            if out.camera_model.is_none() {
                out.camera_model = read_ascii(tiff, order, field_type, count, val_off);
            }
        }
        0x0112 => {
            if out.orientation.is_none()
                && let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off)
                && (1..=8).contains(&v)
            {
                out.orientation = i16::try_from(v).ok();
            }
        }
        0x0132 => {
            if ifd0_datetime.is_none() {
                ifd0_datetime = read_ascii(tiff, order, field_type, count, val_off);
            }
        }
        0x8769 => {
            if exif_ifd.is_none()
                && let Some(ptr) = read_u32_pointer(tiff, order, field_type, count, val_off)
                && ptr != ifd0_off
                && ptr >= 8
                && ptr < tiff.len()
            {
                exif_ifd = Some(ptr);
            }
        }
        0x8825 => {
            if gps_ifd.is_none()
                && let Some(ptr) = read_u32_pointer(tiff, order, field_type, count, val_off)
                && ptr != ifd0_off
                && ptr >= 8
                && ptr < tiff.len()
            {
                gps_ifd = Some(ptr);
            }
        }
        _ => {}
    });

    let mut original_dt: Option<String> = None;
    let mut digitized_dt: Option<String> = None;
    let mut offset_original: Option<String> = None;
    let mut exif_width: Option<i32> = None;
    let mut exif_height: Option<i32> = None;

    if let Some(off) = exif_ifd {
        for_each_ifd_entry(tiff, order, off, |tag, field_type, count, val_off| match tag {
            0x829a => {
                if out.exposure_time.is_none()
                    && let Some((num, den)) = read_rational(tiff, order, field_type, count, val_off, 0)
                {
                    out.exposure_time = format_exposure_time(num, den);
                }
            }
            0x829d => {
                if out.f_number.is_none()
                    && let Some((num, den)) = read_rational(tiff, order, field_type, count, val_off, 0)
                    && den > 0
                {
                    let val = f64::from(num) / f64::from(den);
                    if val.is_finite() && val > 0.0 && val <= 1000.0 {
                        out.f_number = Some(round_decimals(val, 2));
                    }
                }
            }
            0x8827 => {
                if out.iso.is_none()
                    && let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off)
                    && (1..=MAX_ISO).contains(&v)
                {
                    out.iso = Some(v);
                }
            }
            0x9003 => {
                if original_dt.is_none() {
                    original_dt = read_ascii(tiff, order, field_type, count, val_off);
                }
            }
            0x9004 => {
                if digitized_dt.is_none() {
                    digitized_dt = read_ascii(tiff, order, field_type, count, val_off);
                }
            }
            0x9011 => {
                if offset_original.is_none() {
                    offset_original = read_ascii(tiff, order, field_type, count, val_off);
                }
            }
            0x920a => {
                if out.focal_length_mm.is_none()
                    && let Some((num, den)) = read_rational(tiff, order, field_type, count, val_off, 0)
                    && den > 0
                {
                    let val = f64::from(num) / f64::from(den);
                    if val.is_finite() && val > 0.0 && val <= 10_000.0 {
                        out.focal_length_mm = Some(round_decimals(val, 1));
                    }
                }
            }
            0xa002 => {
                if let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off) {
                    exif_width = Some(v);
                }
            }
            0xa003 => {
                if let Some(v) = read_int_scalar(tiff, order, field_type, count, val_off) {
                    exif_height = Some(v);
                }
            }
            0xa434 if out.lens_model.is_none() => {
                out.lens_model = read_ascii(tiff, order, field_type, count, val_off);
            }
            _ => {}
        });
    }

    if out.taken_at.is_none() {
        let raw_dt = original_dt
            .as_deref()
            .or(digitized_dt.as_deref())
            .or(ifd0_datetime.as_deref());
        let raw_offset = if original_dt.is_some() {
            offset_original.as_deref()
        } else {
            None
        };
        if let Some(dt) = raw_dt {
            out.taken_at = parse_exif_datetime(dt, raw_offset);
        }
    }

    if out.width.is_none()
        && let Some(w) = exif_width.or(tiff_width)
    {
        set_dimension(&mut out.width, w);
    }
    if out.height.is_none()
        && let Some(h) = exif_height.or(tiff_height)
    {
        set_dimension(&mut out.height, h);
    }

    if let Some(off) = gps_ifd
        && off != exif_ifd.unwrap_or(0)
    {
        let mut lat_ref: Option<char> = None;
        let mut lat_dms: Option<f64> = None;
        let mut lon_ref: Option<char> = None;
        let mut lon_dms: Option<f64> = None;

        for_each_ifd_entry(tiff, order, off, |tag, field_type, count, val_off| match tag {
            0x0001 => {
                if let Some(s) = read_ascii(tiff, order, field_type, count, val_off) {
                    let ch = s.chars().next().map(|c| c.to_ascii_uppercase());
                    if matches!(ch, Some('N' | 'S')) {
                        lat_ref = ch;
                    }
                }
            }
            0x0002 => {
                lat_dms = read_gps_coord(tiff, order, field_type, count, val_off);
            }
            0x0003 => {
                if let Some(s) = read_ascii(tiff, order, field_type, count, val_off) {
                    let ch = s.chars().next().map(|c| c.to_ascii_uppercase());
                    if matches!(ch, Some('E' | 'W')) {
                        lon_ref = ch;
                    }
                }
            }
            0x0004 => {
                lon_dms = read_gps_coord(tiff, order, field_type, count, val_off);
            }
            _ => {}
        });

        if let (Some(r), Some(mut lat)) = (lat_ref, lat_dms) {
            if r == 'S' {
                lat = -lat;
            }
            if lat.is_finite() && (-90.0..=90.0).contains(&lat) {
                out.gps_latitude = Some(round_decimals(lat, 6));
            }
        }
        if let (Some(r), Some(mut lon)) = (lon_ref, lon_dms) {
            if r == 'W' {
                lon = -lon;
            }
            if lon.is_finite() && (-180.0..=180.0).contains(&lon) {
                out.gps_longitude = Some(round_decimals(lon, 6));
            }
        }
    }
}

fn for_each_ifd_entry(tiff: &[u8], order: ByteOrder, ifd_off: usize, mut f: impl FnMut(u16, u16, usize, usize)) {
    let Some(count_u16) = order.u16(tiff, ifd_off) else {
        return;
    };
    let count = usize::from(count_u16).min(MAX_IFD_ENTRIES);
    let Some(entries_start) = ifd_off.checked_add(2) else {
        return;
    };
    for i in 0..count {
        let Some(entry_off) = i.checked_mul(12).and_then(|o| entries_start.checked_add(o)) else {
            break;
        };
        let Some(entry_end) = entry_off.checked_add(12) else {
            break;
        };
        if entry_end > tiff.len() {
            break;
        }
        let Some(tag) = order.u16(tiff, entry_off) else {
            break;
        };
        let Some(field_type) = order.u16(tiff, entry_off + 2) else {
            break;
        };
        let Some(val_count_u32) = order.u32(tiff, entry_off + 4) else {
            break;
        };
        let Ok(val_count) = usize::try_from(val_count_u32) else {
            continue;
        };
        f(tag, field_type, val_count, entry_off + 8);
    }
}

fn value_offset(tiff: &[u8], order: ByteOrder, total_bytes: usize, inline_off: usize) -> Option<usize> {
    if total_bytes <= 4 {
        if inline_off.checked_add(total_bytes)? <= tiff.len() {
            Some(inline_off)
        } else {
            None
        }
    } else {
        let ptr = usize::try_from(order.u32(tiff, inline_off)?).ok()?;
        let end = ptr.checked_add(total_bytes)?;
        if end <= tiff.len() { Some(ptr) } else { None }
    }
}

fn read_u32_pointer(tiff: &[u8], order: ByteOrder, field_type: u16, count: usize, inline_off: usize) -> Option<usize> {
    if count != 1 || field_type != 4 {
        return None;
    }
    usize::try_from(order.u32(tiff, inline_off)?).ok()
}

fn read_int_scalar(tiff: &[u8], order: ByteOrder, field_type: u16, count: usize, inline_off: usize) -> Option<i32> {
    if count == 0 {
        return None;
    }
    match field_type {
        3 => Some(i32::from(order.u16(tiff, inline_off)?)),
        4 => i32::try_from(order.u32(tiff, inline_off)?).ok(),
        _ => None,
    }
}

fn read_ascii(tiff: &[u8], order: ByteOrder, field_type: u16, count: usize, inline_off: usize) -> Option<String> {
    if field_type != 2 || count == 0 || count > 4096 {
        return None;
    }
    let start = value_offset(tiff, order, count, inline_off)?;
    let end = start.checked_add(count)?;
    let raw = tiff.get(start..end)?;
    let nul_pos = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    let text = String::from_utf8_lossy(&raw[..nul_pos]);
    sanitize_text(&text)
}

fn read_rational(
    tiff: &[u8],
    order: ByteOrder,
    field_type: u16,
    count: usize,
    inline_off: usize,
    index: usize,
) -> Option<(u32, u32)> {
    if field_type != 5 || index >= count {
        return None;
    }
    let total = count.checked_mul(8)?;
    let base = value_offset(tiff, order, total, inline_off)?;
    let off = base.checked_add(index.checked_mul(8)?)?;
    let num = order.u32(tiff, off)?;
    let den = order.u32(tiff, off.checked_add(4)?)?;
    Some((num, den))
}

fn read_gps_coord(tiff: &[u8], order: ByteOrder, field_type: u16, count: usize, inline_off: usize) -> Option<f64> {
    if field_type != 5 || count < 3 {
        return None;
    }
    let (dn, dd) = read_rational(tiff, order, field_type, count, inline_off, 0)?;
    let (mn, md) = read_rational(tiff, order, field_type, count, inline_off, 1)?;
    let (sn, sd) = read_rational(tiff, order, field_type, count, inline_off, 2)?;
    if dd == 0 || md == 0 || sd == 0 {
        return None;
    }
    let deg = f64::from(dn) / f64::from(dd);
    let min = f64::from(mn) / f64::from(md);
    let sec = f64::from(sn) / f64::from(sd);
    let total = deg + (min / 60.0) + (sec / 3600.0);
    if total.is_finite() { Some(total) } else { None }
}

fn sanitize_text(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && *c != '\u{0}')
        .take(MAX_TEXT_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn format_exposure_time(num: u32, den: u32) -> Option<String> {
    if num == 0 || den == 0 {
        return None;
    }
    let seconds = f64::from(num) / f64::from(den);
    if !seconds.is_finite() || seconds <= 0.0 || seconds > 3600.0 {
        return None;
    }
    if seconds >= 1.0 {
        let rounded = round_decimals(seconds, 1);
        if (rounded - rounded.round()).abs() < 1e-9 {
            Some(format!("{}s", rounded.round() as i64))
        } else {
            Some(format!("{rounded:.1}s"))
        }
    } else {
        let inv = (f64::from(den) / f64::from(num)).round();
        if (1.0..=1_000_000.0).contains(&inv) {
            Some(format!("1/{}s", inv as u64))
        } else {
            Some(format!("{seconds:.3}s"))
        }
    }
}

fn parse_exif_datetime(raw: &str, offset: Option<&str>) -> Option<String> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b':' || b[7] != b':' || (b[10] != b' ' && b[10] != b'T') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    let minute: u32 = s.get(14..16)?.parse().ok()?;
    let second: u32 = s.get(17..19)?.parse().ok()?;

    if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let max_day = days_in_month(year, month);
    if day < 1 || day > max_day {
        return None;
    }
    let tz = normalize_offset(offset).unwrap_or_else(|| "Z".to_owned());
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{tz}"
    ))
}

fn normalize_offset(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s == "Z" || s == "z" {
        return Some("Z".to_owned());
    }
    let b = s.as_bytes();
    if b.len() != 6 || !matches!(b[0], b'+' | b'-') || b[3] != b':' {
        return None;
    }
    let hh: u32 = s.get(1..3)?.parse().ok()?;
    let mm: u32 = s.get(4..6)?.parse().ok()?;
    if hh > 14 || mm > 59 || (hh == 14 && mm > 0) {
        return None;
    }
    Some(s.to_owned())
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn set_dimension(target: &mut Option<i32>, value: i32) {
    if target.is_none() && (1..=MAX_DIMENSION).contains(&value) {
        *target = Some(value);
    }
}

fn round_decimals(value: f64, decimals: i32) -> f64 {
    let factor = 10_f64.powi(decimals);
    (value * factor).round() / factor
}

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(off..off.checked_add(2)?)?.try_into().ok()?))
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(off..off.checked_add(2)?)?.try_into().ok()?))
}

fn read_u24_le(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off.checked_add(3)?)?;
    Some(u32::from(s[0]) | (u32::from(s[1]) << 8) | (u32::from(s[2]) << 16))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(off..off.checked_add(4)?)?.try_into().ok()?))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(off..off.checked_add(4)?)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buf: &mut Vec<u8>, v: u16, le: bool) {
        if le {
            buf.extend_from_slice(&v.to_le_bytes());
        } else {
            buf.extend_from_slice(&v.to_be_bytes());
        }
    }

    fn put_u32(buf: &mut Vec<u8>, v: u32, le: bool) {
        if le {
            buf.extend_from_slice(&v.to_le_bytes());
        } else {
            buf.extend_from_slice(&v.to_be_bytes());
        }
    }

    fn build_tiff_exif(le: bool, datetime: &str, lat_deg: (u32, u32), lon_deg: (u32, u32)) -> Vec<u8> {
        let mut tiff = Vec::new();
        if le {
            tiff.extend_from_slice(b"II");
        } else {
            tiff.extend_from_slice(b"MM");
        }
        put_u16(&mut tiff, 42, le);
        put_u32(&mut tiff, 8, le);

        let make = b"Canon\0";
        let model = b"EOS R6\0";
        let lens = b"RF 24-70mm\0";
        let dt_bytes = format!("{datetime}\0").into_bytes();
        let off_bytes = b"+03:30\0";

        // IFD0: 5 entries (Make, Model, Orientation, ExifIFD, GPSIFD)
        let ifd0_count = 5_u16;
        let ifd0_size = 2 + usize::from(ifd0_count) * 12 + 4;
        let exif_ifd_off = 8 + ifd0_size;

        let exif_count = 7_u16;
        let exif_size = 2 + usize::from(exif_count) * 12 + 4;
        let gps_ifd_off = exif_ifd_off + exif_size;

        let gps_count = 4_u16;
        let gps_size = 2 + usize::from(gps_count) * 12 + 4;
        let data_off = gps_ifd_off + gps_size;

        let mut extra = Vec::new();
        let alloc = |extra: &mut Vec<u8>, bytes: &[u8]| -> u32 {
            let pos = (data_off + extra.len()) as u32;
            extra.extend_from_slice(bytes);
            pos
        };
        let make_off = alloc(&mut extra, make);
        let model_off = alloc(&mut extra, model);
        let lens_off = alloc(&mut extra, lens);
        let dt_off = alloc(&mut extra, &dt_bytes);
        let tz_off = alloc(&mut extra, off_bytes);
        let exp_off = alloc(&mut extra, &[]);
        put_u32(&mut extra, 1, le);
        put_u32(&mut extra, 250, le);
        let fn_off = (data_off + extra.len()) as u32;
        put_u32(&mut extra, 28, le);
        put_u32(&mut extra, 10, le);
        let fl_off = (data_off + extra.len()) as u32;
        put_u32(&mut extra, 50, le);
        put_u32(&mut extra, 1, le);
        let lat_off = (data_off + extra.len()) as u32;
        for (n, d) in [lat_deg, (41, 1), (20, 1)] {
            put_u32(&mut extra, n, le);
            put_u32(&mut extra, d, le);
        }
        let lon_off = (data_off + extra.len()) as u32;
        for (n, d) in [lon_deg, (23, 1), (20, 1)] {
            put_u32(&mut extra, n, le);
            put_u32(&mut extra, d, le);
        }

        // Write IFD0
        put_u16(&mut tiff, ifd0_count, le);
        let write_entry = |buf: &mut Vec<u8>, tag: u16, ty: u16, cnt: u32, val: &[u8]| {
            put_u16(buf, tag, le);
            put_u16(buf, ty, le);
            put_u32(buf, cnt, le);
            buf.extend_from_slice(val);
        };
        let u32_bytes = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let u16_bytes = |v: u16| {
            let mut b = [0u8; 4];
            if le {
                b[0..2].copy_from_slice(&v.to_le_bytes());
            } else {
                b[0..2].copy_from_slice(&v.to_be_bytes());
            }
            b
        };
        write_entry(&mut tiff, 0x010f, 2, make.len() as u32, &u32_bytes(make_off));
        write_entry(&mut tiff, 0x0110, 2, model.len() as u32, &u32_bytes(model_off));
        write_entry(&mut tiff, 0x0112, 3, 1, &u16_bytes(6));
        write_entry(&mut tiff, 0x8769, 4, 1, &u32_bytes(exif_ifd_off as u32));
        write_entry(&mut tiff, 0x8825, 4, 1, &u32_bytes(gps_ifd_off as u32));
        put_u32(&mut tiff, 0, le);

        // Write ExifIFD
        assert_eq!(tiff.len(), exif_ifd_off);
        put_u16(&mut tiff, exif_count, le);
        write_entry(&mut tiff, 0x829a, 5, 1, &u32_bytes(exp_off));
        write_entry(&mut tiff, 0x829d, 5, 1, &u32_bytes(fn_off));
        write_entry(&mut tiff, 0x8827, 3, 1, &u16_bytes(400));
        write_entry(&mut tiff, 0x9003, 2, dt_bytes.len() as u32, &u32_bytes(dt_off));
        write_entry(&mut tiff, 0x9011, 2, off_bytes.len() as u32, &u32_bytes(tz_off));
        write_entry(&mut tiff, 0x920a, 5, 1, &u32_bytes(fl_off));
        write_entry(&mut tiff, 0xa434, 2, lens.len() as u32, &u32_bytes(lens_off));
        put_u32(&mut tiff, 0, le);

        // Write GPS IFD
        assert_eq!(tiff.len(), gps_ifd_off);
        put_u16(&mut tiff, gps_count, le);
        write_entry(&mut tiff, 0x0001, 2, 2, b"N\0\0\0");
        write_entry(&mut tiff, 0x0002, 5, 3, &u32_bytes(lat_off));
        write_entry(&mut tiff, 0x0003, 2, 2, b"E\0\0\0");
        write_entry(&mut tiff, 0x0004, 5, 3, &u32_bytes(lon_off));
        put_u32(&mut tiff, 0, le);

        tiff.extend_from_slice(&extra);
        tiff
    }

    fn build_jpeg(tiff: &[u8], width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xff, 0xd8];
        // APP1 Exif
        out.extend_from_slice(&[0xff, 0xe1]);
        let app1_len = (2 + 6 + tiff.len()) as u16;
        out.extend_from_slice(&app1_len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(tiff);
        // SOF0
        out.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
        out.extend_from_slice(&height.to_be_bytes());
        out.extend_from_slice(&width.to_be_bytes());
        out.extend_from_slice(&[0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x00, 0x03, 0x11, 0x00]);
        out.extend_from_slice(&[0xff, 0xd9]);
        out
    }

    fn png_chunk(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut c = Vec::new();
        c.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        c.extend_from_slice(kind);
        c.extend_from_slice(payload);
        c.extend_from_slice(&[0, 0, 0, 0]);
        c
    }

    #[test]
    fn parses_le_jpeg_exif_gps_and_sof_dimensions() {
        let tiff = build_tiff_exif(true, "2026:05:14 10:20:30", (35, 1), (51, 1));
        let jpeg = build_jpeg(&tiff, 4000, 3000);
        let meta = extract_image_metadata(&jpeg, "image/jpeg");
        assert_eq!(meta.width, Some(4000));
        assert_eq!(meta.height, Some(3000));
        assert_eq!(meta.orientation, Some(6));
        assert_eq!(meta.camera_make.as_deref(), Some("Canon"));
        assert_eq!(meta.camera_model.as_deref(), Some("EOS R6"));
        assert_eq!(meta.lens_model.as_deref(), Some("RF 24-70mm"));
        assert_eq!(meta.iso, Some(400));
        assert_eq!(meta.f_number, Some(2.8));
        assert_eq!(meta.exposure_time.as_deref(), Some("1/250s"));
        assert_eq!(meta.focal_length_mm, Some(50.0));
        assert_eq!(meta.taken_at.as_deref(), Some("2026-05-14T10:20:30+03:30"));
        assert!((meta.gps_latitude.unwrap() - 35.688889).abs() < 0.0001);
        assert!((meta.gps_longitude.unwrap() - 51.388889).abs() < 0.0001);
    }

    #[test]
    fn parses_be_jpeg_exif() {
        let tiff = build_tiff_exif(false, "2024:02:29 23:59:59", (48, 1), (2, 1));
        let jpeg = build_jpeg(&tiff, 1920, 1080);
        let meta = extract_image_metadata(&jpeg, "image/jpeg");
        assert_eq!(meta.width, Some(1920));
        assert_eq!(meta.height, Some(1080));
        assert_eq!(meta.camera_make.as_deref(), Some("Canon"));
        assert_eq!(meta.taken_at.as_deref(), Some("2024-02-29T23:59:59+03:30"));
    }

    #[test]
    fn parses_png_ihdr_and_exif_chunk() {
        let tiff = build_tiff_exif(true, "2026:01:02 03:04:05", (35, 1), (51, 1));
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&800_u32.to_be_bytes());
        ihdr.extend_from_slice(&600_u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
        png.extend_from_slice(&png_chunk(b"eXIf", &tiff));
        png.extend_from_slice(&png_chunk(b"IEND", &[]));

        let meta = extract_image_metadata(&png, "image/png");
        assert_eq!(meta.width, Some(800));
        assert_eq!(meta.height, Some(600));
        assert_eq!(meta.camera_model.as_deref(), Some("EOS R6"));
        assert_eq!(meta.iso, Some(400));
    }

    #[test]
    fn parses_plain_png_without_inventing_exif() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&12_u32.to_be_bytes());
        ihdr.extend_from_slice(&34_u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
        png.extend_from_slice(&png_chunk(b"IEND", &[]));

        let meta = extract_image_metadata(&png, "image/png");
        assert_eq!(meta.width, Some(12));
        assert_eq!(meta.height, Some(34));
        assert!(meta.camera_make.is_none());
        assert!(meta.camera_model.is_none());
        assert!(meta.taken_at.is_none());
        assert!(meta.iso.is_none());
        assert!(meta.gps_latitude.is_none());
    }

    #[test]
    fn parses_webp_vp8x_and_exif() {
        let tiff = build_tiff_exif(true, "2025:11:12 08:00:00", (35, 1), (51, 1));
        let mut vp8x = [0u8; 10];
        let w_m1 = 1279_u32;
        let h_m1 = 719_u32;
        vp8x[4..7].copy_from_slice(&w_m1.to_le_bytes()[0..3]);
        vp8x[7..10].copy_from_slice(&h_m1.to_le_bytes()[0..3]);

        let mut body = b"WEBP".to_vec();
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&(vp8x.len() as u32).to_le_bytes());
        body.extend_from_slice(&vp8x);
        body.extend_from_slice(b"EXIF");
        body.extend_from_slice(&(tiff.len() as u32).to_le_bytes());
        body.extend_from_slice(&tiff);
        if tiff.len() & 1 == 1 {
            body.push(0);
        }

        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend_from_slice(&body);

        let meta = extract_image_metadata(&webp, "image/webp");
        assert_eq!(meta.width, Some(1280));
        assert_eq!(meta.height, Some(720));
        assert_eq!(meta.camera_make.as_deref(), Some("Canon"));
    }

    #[test]
    fn rejects_invalid_dates_gps_svg_and_malformed_inputs() {
        let tiff = build_tiff_exif(true, "2026:99:99 10:20:30", (195, 1), (250, 1));
        let jpeg = build_jpeg(&tiff, 640, 480);
        let meta = extract_image_metadata(&jpeg, "image/jpeg");
        assert_eq!(meta.width, Some(640));
        assert_eq!(meta.taken_at, None);
        assert_eq!(meta.gps_latitude, None);
        assert_eq!(meta.gps_longitude, None);

        assert!(extract_image_metadata(b"<svg></svg>", "image/svg+xml").is_empty());
        assert!(extract_image_metadata(&[], "image/jpeg").is_empty());
        assert!(extract_image_metadata(&[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff], "image/jpeg").is_empty());
        assert!(extract_image_metadata(b"II\x2a\x00\x08\x00\x00\x00\xff\xff", "image/tiff").is_empty());

        // Cyclic IFD pointer must terminate cleanly without panicking.
        let mut cyclic = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
        put_u16(&mut cyclic, 1, true);
        put_u16(&mut cyclic, 0x8769, true);
        put_u16(&mut cyclic, 4, true);
        put_u32(&mut cyclic, 1, true);
        put_u32(&mut cyclic, 8, true);
        put_u32(&mut cyclic, 0, true);
        assert!(extract_image_metadata(&cyclic, "image/tiff").is_empty());
    }
}
