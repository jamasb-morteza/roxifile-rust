use serde::{Deserialize, Serialize};

use crate::budget::MobilePlatform;
use crate::catalog::LocalItemKind;
use crate::error::{MobileCoreError, MobileResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareDeliveryPath {
    ChannelReference,
    DirectMeshP2p,
    CloudShareBridge,
    ConnectedWebSession,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareDeliveryContext {
    pub item_kind: LocalItemKind,
    pub size_bytes: u64,
    pub is_protected: bool,
    pub has_public_channel_locator: bool,
    pub has_local_cached_blob: bool,
    pub server_connected: bool,
    pub has_sharing_write_scope: bool,
    pub has_cloud_bridge_available: bool,
    pub has_web_session: bool,
    pub recipient_offline_24x7: bool,
    pub recipient_has_roxifile_app: bool,
    pub platform: MobilePlatform,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharePathOption {
    pub path: ShareDeliveryPath,
    pub available: bool,
    pub recommended: bool,
    pub server_bandwidth_tier: String,
    pub reason_code: String,
    pub requires_explicit_opt_in: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareDeliveryPlan {
    pub recommended: ShareDeliveryPath,
    pub options: Vec<SharePathOption>,
    pub e2ee_preserved: bool,
    pub honest_scope_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelReferenceTarget {
    pub peer: String,
    pub message_id: i64,
    pub title: Option<String>,
}

pub fn plan_four_path_share(ctx: &ShareDeliveryContext) -> ShareDeliveryPlan {
    let channel_available = ctx.has_public_channel_locator && !ctx.is_protected;
    let mesh_available = ctx.has_local_cached_blob && ctx.recipient_has_roxifile_app;
    let cloud_available = ctx.server_connected && ctx.has_sharing_write_scope && ctx.has_cloud_bridge_available;
    let web_available = ctx.server_connected && ctx.has_web_session;

    let recommended = if channel_available && !ctx.recipient_offline_24x7 {
        ShareDeliveryPath::ChannelReference
    } else if ctx.recipient_offline_24x7 && cloud_available {
        ShareDeliveryPath::CloudShareBridge
    } else if mesh_available {
        ShareDeliveryPath::DirectMeshP2p
    } else if web_available {
        ShareDeliveryPath::ConnectedWebSession
    } else {
        ShareDeliveryPath::DirectMeshP2p
    };

    let channel_reason = if ctx.is_protected {
        "protected_no_public_channel"
    } else if !ctx.has_public_channel_locator {
        "no_public_channel_locator"
    } else {
        "zero_server_bandwidth_channel_ref"
    };

    let mesh_reason = if !ctx.has_local_cached_blob {
        "no_local_cached_blob"
    } else if !ctx.recipient_has_roxifile_app {
        "recipient_app_required"
    } else {
        "direct_encrypted_lan_p2p"
    };

    let cloud_reason = if !ctx.server_connected {
        "server_not_connected"
    } else if !ctx.has_sharing_write_scope {
        "missing_sharing_write_scope"
    } else if !ctx.has_cloud_bridge_available {
        "cloud_bridge_unavailable"
    } else {
        "opt_in_ttl_cloud_share_bridge"
    };

    let web_reason = if !ctx.server_connected {
        "server_not_connected_separate_web_auth"
    } else if !ctx.has_web_session {
        "separate_web_session_required_no_auth_key_export"
    } else {
        "separate_web_session_active_no_auth_key_export"
    };

    let honest_scope_note = match ctx.platform {
        MobilePlatform::Android => {
            "Android Doze restricts idle background serving; keep sender awake for Direct LAN P2P or opt into Cloud Share Bridge for 24/7 links. Mobile RoxiFile Mobile auth_key is never exported to Web."
        }
        MobilePlatform::Ios => {
            "iOS permits LAN P2P only while the app is in the foreground (no 24/7 background Mesh daemon); opt into Cloud Share Bridge for always-on links. Mobile RoxiFile Mobile auth_key is never exported to Web."
        }
    }
    .to_owned();

    let options = vec![
        SharePathOption {
            path: ShareDeliveryPath::ChannelReference,
            available: channel_available,
            recommended: recommended == ShareDeliveryPath::ChannelReference,
            server_bandwidth_tier: "zero".to_owned(),
            reason_code: channel_reason.to_owned(),
            requires_explicit_opt_in: false,
        },
        SharePathOption {
            path: ShareDeliveryPath::DirectMeshP2p,
            available: mesh_available,
            recommended: recommended == ShareDeliveryPath::DirectMeshP2p,
            server_bandwidth_tier: "signaling_only".to_owned(),
            reason_code: mesh_reason.to_owned(),
            requires_explicit_opt_in: false,
        },
        SharePathOption {
            path: ShareDeliveryPath::CloudShareBridge,
            available: cloud_available,
            recommended: recommended == ShareDeliveryPath::CloudShareBridge,
            server_bandwidth_tier: "metered_ttl".to_owned(),
            reason_code: cloud_reason.to_owned(),
            requires_explicit_opt_in: true,
        },
        SharePathOption {
            path: ShareDeliveryPath::ConnectedWebSession,
            available: web_available,
            recommended: recommended == ShareDeliveryPath::ConnectedWebSession,
            server_bandwidth_tier: "standard_proxy".to_owned(),
            reason_code: web_reason.to_owned(),
            requires_explicit_opt_in: true,
        },
    ];

    ShareDeliveryPlan {
        recommended,
        options,
        e2ee_preserved: ctx.is_protected,
        honest_scope_note,
    }
}

fn validate_peer(raw: &str) -> MobileResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(MobileCoreError::InvalidInput(
            "channel peer must be 1..=64 bytes".to_owned(),
        ));
    }
    let valid = trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'@'));
    if !valid {
        return Err(MobileCoreError::InvalidInput(
            "channel peer contains unsupported characters".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            let hex = b"0123456789ABCDEF";
            out.push(hex[(byte >> 4) as usize] as char);
            out.push(hex[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

fn percent_decode(input: &str) -> MobileResult<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(MobileCoreError::InvalidInput(
                    "truncated percent-escape in channel URI".to_owned(),
                ));
            }
            let hi = (bytes[i + 1] as char)
                .to_digit(16)
                .ok_or_else(|| MobileCoreError::InvalidInput("invalid hex escape in channel URI".to_owned()))?;
            let lo = (bytes[i + 2] as char)
                .to_digit(16)
                .ok_or_else(|| MobileCoreError::InvalidInput("invalid hex escape in channel URI".to_owned()))?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| MobileCoreError::InvalidInput("channel URI title is not valid UTF-8".to_owned()))
}

pub fn build_channel_reference_uri(peer: &str, message_id: i64, title: Option<&str>) -> MobileResult<String> {
    let clean_peer = validate_peer(peer)?;
    if message_id <= 0 {
        return Err(MobileCoreError::InvalidInput(
            "channel message_id must be positive".to_owned(),
        ));
    }
    let mut uri = format!(
        "roxifile://channel?peer={}&msg={message_id}",
        percent_encode(&clean_peer)
    );
    if let Some(raw_title) = title {
        let trimmed = raw_title.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().count() > 200 || trimmed.chars().any(char::is_control) {
                return Err(MobileCoreError::InvalidInput(
                    "channel title must be <= 200 chars without control characters".to_owned(),
                ));
            }
            uri.push_str("&title=");
            uri.push_str(&percent_encode(trimmed));
        }
    }
    Ok(uri)
}

pub fn parse_channel_reference_uri(uri: &str) -> MobileResult<ChannelReferenceTarget> {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(MobileCoreError::InvalidInput("invalid channel URI".to_owned()));
    }
    let rest = trimmed
        .strip_prefix("roxifile://channel?")
        .ok_or_else(|| MobileCoreError::InvalidInput("channel URI must start with roxifile://channel?".to_owned()))?;
    if rest.contains('#') {
        return Err(MobileCoreError::InvalidInput(
            "channel URI must not contain a fragment".to_owned(),
        ));
    }

    let mut peer: Option<String> = None;
    let mut message_id: Option<i64> = None;
    let mut title: Option<String> = None;

    for pair in rest.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair
            .split_once('=')
            .ok_or_else(|| MobileCoreError::InvalidInput("malformed query parameter in channel URI".to_owned()))?;
        match k {
            "peer" => {
                let decoded = percent_decode(v)?;
                peer = Some(validate_peer(&decoded)?);
            }
            "msg" => {
                let id = v
                    .parse::<i64>()
                    .map_err(|_| MobileCoreError::InvalidInput("invalid channel message_id".to_owned()))?;
                if id <= 0 {
                    return Err(MobileCoreError::InvalidInput(
                        "channel message_id must be positive".to_owned(),
                    ));
                }
                message_id = Some(id);
            }
            "title" => {
                let decoded = percent_decode(v)?;
                let clean = decoded.trim();
                if !clean.is_empty() {
                    if clean.chars().count() > 200 || clean.chars().any(char::is_control) {
                        return Err(MobileCoreError::InvalidInput(
                            "channel title must be <= 200 chars without control characters".to_owned(),
                        ));
                    }
                    title = Some(clean.to_owned());
                }
            }
            _ => {}
        }
    }

    Ok(ChannelReferenceTarget {
        peer: peer.ok_or_else(|| MobileCoreError::InvalidInput("channel URI is missing peer".to_owned()))?,
        message_id: message_id.ok_or_else(|| MobileCoreError::InvalidInput("channel URI is missing msg".to_owned()))?,
        title,
    })
}
