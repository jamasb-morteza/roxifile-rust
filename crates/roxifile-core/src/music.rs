use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A common lookup key for local interests and public playlist labels.
/// Predictable labels can be guessed, so fingerprints still require consent.
pub fn taste_fingerprint(label: &str) -> String {
    let normalized = label.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let digest = Sha256::digest(format!("roxifile-taste-v1:{normalized}"));
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(hex, "{byte:02x}").expect("writing to a string");
    }
    hex
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrappedPeriodKind {
    Monthly,
    Yearly,
}

impl WrappedPeriodKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "monthly" | "month" => Some(Self::Monthly),
            "yearly" | "year" | "annual" => Some(Self::Yearly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedStatItem {
    pub label: String,
    pub sublabel: Option<String>,
    pub plays: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedCardData {
    pub period_kind: WrappedPeriodKind,
    pub period_label: String,
    pub total_plays: i64,
    pub total_listened_minutes: i64,
    pub unique_tracks: i64,
    pub completion_rate_pct: i64,
    pub peak_hour_utc: Option<u8>,
    pub top_artists: Vec<WrappedStatItem>,
    pub top_genres: Vec<WrappedStatItem>,
    pub top_tracks: Vec<WrappedStatItem>,
}

pub fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn truncate_chars(raw: &str, max: usize) -> String {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count <= max {
        trimmed.to_owned()
    } else {
        let mut s: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// Renders a deterministic, self-contained 1080x1350 SVG card with zero scripts or external URLs.
pub fn render_wrapped_card_svg(data: &WrappedCardData, locale: &str) -> String {
    use std::fmt::Write as _;

    let is_fa = locale.trim().to_ascii_lowercase().starts_with("fa");
    let dir = if is_fa { "rtl" } else { "ltr" };
    let heading = if is_fa {
        "مرور شنیداری RoxiFile"
    } else {
        "RoxiFile Listening Wrapped"
    };
    let plays_lbl = if is_fa { "پخش" } else { "PLAYS" };
    let mins_lbl = if is_fa { "دقیقه" } else { "MINUTES" };
    let tracks_lbl = if is_fa { "قطعه یکتا" } else { "UNIQUE TRACKS" };
    let rate_lbl = if is_fa { "نرخ تکمیل" } else { "COMPLETION" };
    let artists_lbl = if is_fa {
        "هنرمندان برتر"
    } else {
        "TOP ARTISTS"
    };
    let tracks_hdr = if is_fa { "قطعات برتر" } else { "TOP TRACKS" };
    let genres_lbl = if is_fa {
        "سبک‌های برتر"
    } else {
        "TOP GENRES"
    };
    let empty_lbl = if is_fa {
        "هنوز پخش غیرمحافظت‌شده‌ای در این بازه ثبت نشده است"
    } else {
        "No non-protected plays recorded in this period yet"
    };
    let footer_lbl = if is_fa {
        "محافظت‌شده‌ها (ROXIF001) کاملاً مستثنی شده‌اند · roxifile"
    } else {
        "ROXIF001 protected items excluded · RoxiFile BYOS Cloud"
    };
    let peak_line = match data.peak_hour_utc {
        Some(h) if is_fa => format!("ساعت اوج گوش‌دادن (UTC): {h:02}:00"),
        Some(h) => format!("Peak listening hour (UTC): {h:02}:00"),
        None if is_fa => "ساعت اوج: —".to_owned(),
        None => "Peak listening hour: —".to_owned(),
    };

    let period_esc = xml_escape(&truncate_chars(&data.period_label, 48));
    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="1350" viewBox="0 0 1080 1350" role="img" aria-label="{heading_esc}">
<defs>
  <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0%" stop-color="#0b1220"/>
    <stop offset="55%" stop-color="#111827"/>
    <stop offset="100%" stop-color="#064e3b"/>
  </linearGradient>
</defs>
<rect width="1080" height="1350" rx="48" fill="url(#bg)"/>
<rect x="44" y="44" width="992" height="1262" rx="36" fill="none" stroke="#10b981" stroke-opacity="0.28" stroke-width="2"/>
<g font-family="system-ui, -apple-system, 'Segoe UI', Tahoma, sans-serif" direction="{dir}">
  <text x="88" y="132" fill="#34d399" font-size="28" font-weight="700" letter-spacing="2">{heading_esc}</text>
  <text x="88" y="196" fill="#f8fafc" font-size="56" font-weight="800">{period_esc}</text>
  <text x="88" y="242" fill="#94a3b8" font-size="24">{peak_esc}</text>

  <rect x="88" y="290" width="440" height="148" rx="24" fill="#ffffff" fill-opacity="0.06"/>
  <text x="120" y="344" fill="#94a3b8" font-size="20" font-weight="600">{plays_lbl}</text>
  <text x="120" y="408" fill="#f8fafc" font-size="54" font-weight="800">{total_plays}</text>

  <rect x="552" y="290" width="440" height="148" rx="24" fill="#ffffff" fill-opacity="0.06"/>
  <text x="584" y="344" fill="#94a3b8" font-size="20" font-weight="600">{mins_lbl}</text>
  <text x="584" y="408" fill="#34d399" font-size="54" font-weight="800">{total_mins}</text>

  <rect x="88" y="462" width="440" height="148" rx="24" fill="#ffffff" fill-opacity="0.06"/>
  <text x="120" y="516" fill="#94a3b8" font-size="20" font-weight="600">{tracks_lbl}</text>
  <text x="120" y="580" fill="#f8fafc" font-size="54" font-weight="800">{unique_tracks}</text>

  <rect x="552" y="462" width="440" height="148" rx="24" fill="#ffffff" fill-opacity="0.06"/>
  <text x="584" y="516" fill="#94a3b8" font-size="20" font-weight="600">{rate_lbl}</text>
  <text x="584" y="580" fill="#f8fafc" font-size="54" font-weight="800">{rate_pct}%</text>
"##,
        heading_esc = xml_escape(heading),
        period_esc = period_esc,
        peak_esc = xml_escape(&peak_line),
        plays_lbl = xml_escape(plays_lbl),
        total_plays = data.total_plays.max(0),
        mins_lbl = xml_escape(mins_lbl),
        total_mins = data.total_listened_minutes.max(0),
        tracks_lbl = xml_escape(tracks_lbl),
        unique_tracks = data.unique_tracks.max(0),
        rate_lbl = xml_escape(rate_lbl),
        rate_pct = data.completion_rate_pct.clamp(0, 100),
    );

    let _ = writeln!(
        svg,
        r##"  <text x="88" y="676" fill="#34d399" font-size="22" font-weight="700" letter-spacing="1">{}</text>"##,
        xml_escape(artists_lbl)
    );
    if data.top_artists.is_empty() {
        let _ = writeln!(
            svg,
            r##"  <text x="88" y="728" fill="#cbd5e1" font-size="26">{}</text>"##,
            xml_escape(empty_lbl)
        );
    } else {
        for (idx, item) in data.top_artists.iter().take(5).enumerate() {
            let y = 724 + (idx as i64) * 52;
            let _ = write!(
                svg,
                r##"  <text x="88" y="{y}" fill="#f1f5f9" font-size="28" font-weight="600">{rank}. {lbl}</text>
  <text x="992" y="{y}" text-anchor="end" fill="#94a3b8" font-size="24">{plays}</text>
"##,
                rank = idx + 1,
                lbl = xml_escape(&truncate_chars(&item.label, 38)),
                plays = item.plays.max(0),
            );
        }
    }

    let _ = writeln!(
        svg,
        r##"  <text x="88" y="1014" fill="#34d399" font-size="22" font-weight="700" letter-spacing="1">{}</text>"##,
        xml_escape(tracks_hdr)
    );
    for (idx, item) in data.top_tracks.iter().take(4).enumerate() {
        let y = 1062 + (idx as i64) * 44;
        let combined = match item.sublabel.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sub) => format!("{} — {}", item.label, sub),
            None => item.label.clone(),
        };
        let _ = write!(
            svg,
            r##"  <text x="88" y="{y}" fill="#e2e8f0" font-size="24">{rank}. {lbl}</text>
  <text x="992" y="{y}" text-anchor="end" fill="#94a3b8" font-size="22">{plays}</text>
"##,
            rank = idx + 1,
            lbl = xml_escape(&truncate_chars(&combined, 46)),
            plays = item.plays.max(0),
        );
    }

    if !data.top_genres.is_empty() {
        let genres_joined = data
            .top_genres
            .iter()
            .take(4)
            .map(|g| truncate_chars(&g.label, 18))
            .collect::<Vec<_>>()
            .join(" · ");
        let _ = writeln!(
            svg,
            r##"  <text x="88" y="1248" fill="#a7f3d0" font-size="22">{lbl}: {vals}</text>"##,
            lbl = xml_escape(genres_lbl),
            vals = xml_escape(&genres_joined),
        );
    }

    let _ = write!(
        svg,
        r##"  <text x="88" y="1286" fill="#64748b" font-size="20">{}</text>
</g>
</svg>"##,
        xml_escape(footer_lbl)
    );
    svg
}

pub fn build_share_deep_link(token: &str) -> Option<String> {
    if token.len() < 16
        || token.len() > 256
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    Some(format!("roxifile://share?token={token}"))
}

pub fn build_playlist_deep_link(playlist_id: i64) -> Option<String> {
    if playlist_id <= 0 {
        return None;
    }
    Some(format!("roxifile://playlist?id={playlist_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_svg_escapes_xml_and_supports_en_fa() {
        let data = WrappedCardData {
            period_kind: WrappedPeriodKind::Yearly,
            period_label: "2026 <script>alert(1)</script>".to_owned(),
            total_plays: 42,
            total_listened_minutes: 135,
            unique_tracks: 19,
            completion_rate_pct: 88,
            peak_hour_utc: Some(21),
            top_artists: vec![WrappedStatItem {
                label: "A & B <Artist>".to_owned(),
                sublabel: None,
                plays: 12,
            }],
            top_genres: vec![WrappedStatItem {
                label: "Ambient & Jazz".to_owned(),
                sublabel: None,
                plays: 20,
            }],
            top_tracks: vec![WrappedStatItem {
                label: "Track \"1\"".to_owned(),
                sublabel: Some("A & B".to_owned()),
                plays: 9,
            }],
        };

        let en = render_wrapped_card_svg(&data, "en");
        assert!(en.starts_with("<svg"));
        assert!(!en.contains("<script>"));
        assert!(en.contains("&lt;script&gt;"));
        assert!(en.contains("A &amp; B &lt;Artist&gt;"));
        assert!(en.contains("Track &quot;1&quot;"));
        assert!(en.contains("ROXIF001 protected items excluded"));

        let fa = render_wrapped_card_svg(&data, "fa");
        assert!(fa.contains("direction=\"rtl\""));
        assert!(fa.contains("مرور شنیداری RoxiFile"));
    }

    #[test]
    fn plg_deep_links_validate_inputs_strictly() {
        assert_eq!(
            build_share_deep_link("abcDEF0123456789-_.").as_deref(),
            Some("roxifile://share?token=abcDEF0123456789-_.")
        );
        assert_eq!(build_share_deep_link("short"), None);
        assert_eq!(build_share_deep_link("abcDEF0123456789&evil=1"), None);
        assert_eq!(build_share_deep_link("abcDEF0123456789\n"), None);
        assert_eq!(
            build_playlist_deep_link(42).as_deref(),
            Some("roxifile://playlist?id=42")
        );
        assert_eq!(build_playlist_deep_link(0), None);
        assert_eq!(build_playlist_deep_link(-5), None);
    }
}
