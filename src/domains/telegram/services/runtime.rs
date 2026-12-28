//! Internal runtime. The session owner remains reserved until the sender pool is
//! proven stopped; dropping a runtime is not proof of shutdown.
use super::{
    discovery::{CreatedRemoteDestination, DiscoveryError, RefreshedDocumentRef, ScannedMessagesPage},
    proxy::ProxyRoute,
    registry::{self, ConnectionKind, SessionError, SessionState},
    session::PostgresSession,
};
use crate::domains::networking::services::{
    http_connect_bridge::HttpConnectBridge,
    tunnel_activity::{ActivitySender, TunnelActivity},
};
use crate::domains::telegram::dto::connections::PhoneLoginIntent;
use crate::domains::telegram::dto::{
    discovery::{DialogListPage, DiscoveredDialog, DiscoveredDocument, RawDiscoveredMessage, RawDocumentLocator},
    managed_inbox::{IncomingInboxMessage, UpdateCursor},
};
use grammers_client::{
    Client, InvocationError, SenderPool, SignInError,
    client::{LoginToken, PasswordToken},
    media::Media,
    peer::Peer,
    sender::{ConnectionParams, NoRetries},
    tl,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::task::JoinHandle;

const RPC_DEADLINE: Duration = Duration::from_secs(45);
const MAX_AUTH_ATTEMPTS: u8 = 5;
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ROUTE_RECONNECTS: u8 = 3;
const DIALOG_SCAN_BUDGET: Duration = Duration::from_secs(35);
const FOLDER_SCAN_RPC_LIMIT: i32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    CodeRequired,
    PasswordRequired,
    InvalidCode,
    InvalidPassword,
    Authorized(i64),
    NotAuthorized,
    SignUpRequired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QrLoginOutcome {
    Token { token: Vec<u8>, expires_at: i64 },
    PasswordRequired,
    Authorized(i64),
}

enum Challenge {
    Idle,
    Code(LoginToken),
    Password(PasswordToken),
    Verified(i64),
    Blocked,
}

pub struct Runtime {
    session: Arc<PostgresSession>,
    client: Client,
    runner: Option<JoinHandle<()>>,
    sender_joined: bool,
    cancel_connect: Arc<tokio::sync::Notify>,
    route_reconnects: u8,
    heartbeat: JoinHandle<()>,
    ownership_failed: Arc<AtomicBool>,
    evidence_unstored: AtomicBool,
    #[cfg(test)]
    pub(super) music_fixture: Option<(ScannedMessagesPage, Arc<tokio::sync::Notify>)>,
    challenge: Challenge,
    replacing_account: Option<i64>,
    attempts: u8,
    api_id: i32,
    http_bridge: Option<HttpConnectBridge>,
    activity: ActivitySender,
    proxied: bool,
    allow_direct: bool,
    secondary_dc_auth_times: tokio::sync::Mutex<std::collections::HashMap<i32, tokio::time::Instant>>,
}

async fn resolve_grammers_proxy(
    route: Option<ProxyRoute>,
    activity: &ActivitySender,
) -> laravel::Result<(Option<String>, Option<HttpConnectBridge>)> {
    let Some(route) = route else { return Ok((None, None)) };
    let bridge = HttpConnectBridge::start_observed(&route, activity.clone()).await?;
    Ok((Some(bridge.socks5_url()), Some(bridge)))
}

#[derive(Clone, Debug)]
pub(crate) struct UpdateDifferenceBatch {
    pub cursor: UpdateCursor,
    pub has_more: bool,
    pub too_long: bool,
    pub pairing_proofs: Vec<(i64, String)>,
    pub channel_proof_candidates: Vec<(i64, String)>,
    pub group_proof_candidates: Vec<(i64, i64, String)>,
    pub inbox_messages: Vec<IncomingInboxMessage>,
}

struct ExtractedUpdates {
    pairing_proofs: Vec<(i64, String)>,
    channel_proof_candidates: Vec<(i64, String)>,
    group_proof_candidates: Vec<(i64, i64, String)>,
    inbox_messages: Vec<IncomingInboxMessage>,
}

fn extract_updates_batch(
    self_account_id: i64,
    messages: &[tl::enums::Message],
    users: &[tl::enums::User],
) -> ExtractedUpdates {
    let mut user_flags = std::collections::HashMap::<i64, (bool, bool)>::new();
    for user in users {
        if let tl::enums::User::User(u) = user {
            user_flags.insert(u.id, (u.is_self, u.bot));
        }
    }

    let mut pairing_proofs = Vec::new();
    let mut channel_proof_candidates = Vec::new();
    let mut group_proof_candidates = Vec::new();
    let mut inbox_messages = Vec::new();

    for raw in messages {
        let tl::enums::Message::Message(msg) = raw else {
            continue;
        };
        if msg.id <= 0 {
            continue;
        }
        let sender_user_id = match &msg.from_id {
            Some(tl::enums::Peer::User(u)) => Some(u.user_id),
            None => match &msg.peer_id {
                tl::enums::Peer::User(u) if !msg.out => Some(u.user_id),
                _ => None,
            },
            _ => None,
        };
        let (sender_is_self, sender_is_bot) = sender_user_id
            .and_then(|uid| user_flags.get(&uid).copied())
            .unwrap_or((sender_user_id == Some(self_account_id), false));
        let has_media = msg.media.is_some();
        let is_original = !msg.out
            && msg.fwd_from.is_none()
            && msg.edit_date.is_none()
            && msg.via_bot_id.is_none()
            && !sender_is_self;

        if !has_media && is_original {
            let text = msg.message.trim();
            match &msg.peer_id {
                tl::enums::Peer::User(peer)
                    if peer.user_id > 0
                        && peer.user_id != self_account_id
                        && !sender_is_bot
                        && !user_flags.get(&peer.user_id).is_some_and(|(_, bot)| *bot)
                        && sender_user_id == Some(peer.user_id)
                        && text.len() == 32
                        && text.bytes().all(|b| b.is_ascii_hexdigit()) =>
                {
                    pairing_proofs.push((peer.user_id, text.to_owned()));
                }
                tl::enums::Peer::Channel(ch) if ch.channel_id > 0 => {
                    if let Some(bot_chat_id) = ch
                        .channel_id
                        .checked_add(1_000_000_000_000)
                        .and_then(i64::checked_neg)
                        .filter(|id| *id <= -1_000_000_000_001)
                    {
                        if let Some(hex) = text.strip_prefix("ROXI-CH-").or_else(|| text.strip_prefix("roxi-ch-"))
                            && hex.len() == 32
                            && hex.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            channel_proof_candidates.push((bot_chat_id, text.to_owned()));
                        } else if let Some(hex) = text
                            .strip_prefix("ROXI-GRP-")
                            .or_else(|| text.strip_prefix("roxi-grp-"))
                            && hex.len() == 32
                            && hex.bytes().all(|b| b.is_ascii_hexdigit())
                            && let Some(tl::enums::Peer::User(u)) = &msg.from_id
                            && u.user_id > 0
                            && u.user_id != self_account_id
                            && !sender_is_bot
                            && !user_flags.get(&u.user_id).is_some_and(|(_, bot)| *bot)
                        {
                            group_proof_candidates.push((bot_chat_id, u.user_id, text.to_owned()));
                        }
                    }
                }
                _ => {}
            }
        }

        let (peer_kind, peer_id) = match &msg.peer_id {
            tl::enums::Peer::User(u) if u.user_id > 0 && u.user_id != self_account_id => ("direct_user", u.user_id),
            tl::enums::Peer::Channel(ch) if ch.channel_id > 0 => {
                let Some(bot_chat_id) = ch
                    .channel_id
                    .checked_add(1_000_000_000_000)
                    .and_then(i64::checked_neg)
                    .filter(|id| *id <= -1_000_000_000_001)
                else {
                    continue;
                };
                ("channel", bot_chat_id)
            }
            _ => continue,
        };

        let Some(tl::enums::MessageMedia::Document(media)) = &msg.media else {
            continue;
        };
        let Some(tl::enums::Document::Document(doc)) = &media.document else {
            continue;
        };
        if doc.id <= 0 || doc.size <= 0 {
            continue;
        }
        let mut filename = format!("telegram-{}.bin", doc.id);
        let mut media_kind = "document";
        let mut audio_title: Option<String> = None;
        let mut audio_artist: Option<String> = None;
        let mut audio_duration_seconds: i32 = 0;
        for attr in &doc.attributes {
            match attr {
                tl::enums::DocumentAttribute::Filename(f) if !f.file_name.trim().is_empty() => {
                    filename = f.file_name.clone();
                }
                tl::enums::DocumentAttribute::Audio(audio) => {
                    media_kind = "audio";
                    audio_title = audio
                        .title
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    audio_artist = audio
                        .performer
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    audio_duration_seconds = audio.duration.max(0);
                }
                tl::enums::DocumentAttribute::Video(_) if media_kind != "audio" => media_kind = "video",
                _ => {}
            }
        }
        let mime_type = if doc.mime_type.trim().is_empty() {
            "application/octet-stream".to_owned()
        } else {
            doc.mime_type.clone()
        };
        if media_kind == "document" {
            let lower_mime = mime_type.to_ascii_lowercase();
            if lower_mime.starts_with("audio/") {
                media_kind = "audio";
            } else if lower_mime.starts_with("video/") {
                media_kind = "video";
            } else if lower_mime.starts_with("image/") && lower_mime != "image/svg+xml" {
                media_kind = "photo";
            }
        }
        inbox_messages.push(IncomingInboxMessage {
            peer_kind: peer_kind.to_owned(),
            peer_id,
            message_id: msg.id,
            document_id: Some(doc.id),
            dc_id: doc.dc_id,
            filename,
            mime_type,
            size_bytes: doc.size,
            media_kind: media_kind.to_owned(),
            caption: msg.message.clone(),
            message_date_unix: Some(i64::from(msg.date)),
            outgoing: msg.out,
            sender_is_bot,
            audio_title,
            audio_artist,
            audio_duration_seconds,
        });
    }

    ExtractedUpdates {
        pairing_proofs,
        channel_proof_candidates,
        group_proof_candidates,
        inbox_messages,
    }
}

impl Runtime {
    pub(crate) async fn fetch_update_state(&self) -> laravel::Result<UpdateCursor> {
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let state =
            match tokio::time::timeout(RPC_DEADLINE, self.client.invoke(&tl::functions::updates::GetState {})).await {
                Ok(Ok(tl::enums::updates::State::State(state))) => state,
                Ok(Err(error)) => return Err(self.restore_failure(error).await),
                Err(_) => return Err(SessionError::Unavailable.into()),
            };
        Ok(UpdateCursor {
            pts: state.pts.max(0),
            qts: state.qts.max(0),
            date: state.date.max(0),
            seq: state.seq.max(0),
            resync_required: false,
        })
    }

    pub(crate) async fn fetch_update_difference(&self, cursor: UpdateCursor) -> laravel::Result<UpdateDifferenceBatch> {
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let self_account_id = match self.challenge {
            Challenge::Verified(account) => account,
            _ => return Err(SessionError::Identity.into()),
        };
        let req = tl::functions::updates::GetDifference {
            pts: cursor.pts.max(0),
            pts_limit: None,
            pts_total_limit: Some(100),
            date: cursor.date.max(0),
            qts: cursor.qts.max(0),
            qts_limit: None,
        };
        let diff = match tokio::time::timeout(RPC_DEADLINE, self.client.invoke(&req)).await {
            Ok(Ok(diff)) => diff,
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        match diff {
            tl::enums::updates::Difference::Empty(empty) => Ok(UpdateDifferenceBatch {
                cursor: UpdateCursor {
                    pts: cursor.pts.max(0),
                    qts: cursor.qts.max(0),
                    date: empty.date.max(cursor.date).max(0),
                    seq: empty.seq.max(0),
                    resync_required: false,
                },
                has_more: false,
                too_long: false,
                pairing_proofs: Vec::new(),
                channel_proof_candidates: Vec::new(),
                group_proof_candidates: Vec::new(),
                inbox_messages: Vec::new(),
            }),
            tl::enums::updates::Difference::Difference(d) => {
                let tl::enums::updates::State::State(next_state) = d.state;
                let mut all_messages = d.new_messages;
                for upd in d.other_updates {
                    match upd {
                        tl::enums::Update::NewMessage(m) => all_messages.push(m.message),
                        tl::enums::Update::NewChannelMessage(m) => all_messages.push(m.message),
                        _ => {}
                    }
                }
                let extracted = extract_updates_batch(self_account_id, &all_messages, &d.users);
                Ok(UpdateDifferenceBatch {
                    cursor: UpdateCursor {
                        pts: next_state.pts.max(0),
                        qts: next_state.qts.max(0),
                        date: next_state.date.max(0),
                        seq: next_state.seq.max(0),
                        resync_required: false,
                    },
                    has_more: false,
                    too_long: false,
                    pairing_proofs: extracted.pairing_proofs,
                    channel_proof_candidates: extracted.channel_proof_candidates,
                    group_proof_candidates: extracted.group_proof_candidates,
                    inbox_messages: extracted.inbox_messages,
                })
            }
            tl::enums::updates::Difference::Slice(s) => {
                let tl::enums::updates::State::State(next_state) = s.intermediate_state;
                let mut all_messages = s.new_messages;
                for upd in s.other_updates {
                    match upd {
                        tl::enums::Update::NewMessage(m) => all_messages.push(m.message),
                        tl::enums::Update::NewChannelMessage(m) => all_messages.push(m.message),
                        _ => {}
                    }
                }
                let extracted = extract_updates_batch(self_account_id, &all_messages, &s.users);
                Ok(UpdateDifferenceBatch {
                    cursor: UpdateCursor {
                        pts: next_state.pts.max(0),
                        qts: next_state.qts.max(0),
                        date: next_state.date.max(0),
                        seq: next_state.seq.max(0),
                        resync_required: false,
                    },
                    has_more: true,
                    too_long: false,
                    pairing_proofs: extracted.pairing_proofs,
                    channel_proof_candidates: extracted.channel_proof_candidates,
                    group_proof_candidates: extracted.group_proof_candidates,
                    inbox_messages: extracted.inbox_messages,
                })
            }
            tl::enums::updates::Difference::TooLong(t) => Ok(UpdateDifferenceBatch {
                cursor: UpdateCursor {
                    pts: t.pts.max(0),
                    qts: cursor.qts.max(0),
                    date: cursor.date.max(0),
                    seq: cursor.seq.max(0),
                    resync_required: true,
                },
                has_more: false,
                too_long: true,
                pairing_proofs: Vec::new(),
                channel_proof_candidates: Vec::new(),
                group_proof_candidates: Vec::new(),
                inbox_messages: Vec::new(),
            }),
        }
    }

    pub(crate) async fn scan_channel_inbox_messages(
        &self,
        channel_chat_id: i64,
        after_message_id: i32,
    ) -> laravel::Result<Vec<IncomingInboxMessage>> {
        use super::provider::UploadDestination;
        use super::publication::telegram::normalize_bot_api_chat_id;

        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let self_account_id = match self.challenge {
            Challenge::Verified(account) => account,
            _ => return Err(SessionError::Identity.into()),
        };
        let dc_id = self.forwarding_dc()?;
        let (true, bare_id) = normalize_bot_api_chat_id(UploadDestination::Channel(channel_chat_id))? else {
            return Ok(Vec::new());
        };
        let Ok(access_hash) = self.resolve_channel_access_hash(channel_chat_id, bare_id, dc_id).await else {
            return Ok(Vec::new());
        };
        let req = tl::functions::messages::GetHistory {
            peer: tl::types::InputPeerChannel {
                channel_id: bare_id,
                access_hash,
            }
            .into(),
            offset_id: 0,
            offset_date: 0,
            add_offset: 0,
            limit: 50,
            max_id: 0,
            min_id: after_message_id.max(0),
            hash: 0,
        };
        let history = match tokio::time::timeout(RPC_DEADLINE, self.client.invoke_in_dc(dc_id, &req)).await {
            Ok(Ok(res)) => res,
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        let (messages, users) = match history {
            tl::enums::messages::Messages::Messages(m) => (m.messages, m.users),
            tl::enums::messages::Messages::Slice(m) => (m.messages, m.users),
            tl::enums::messages::Messages::ChannelMessages(m) => (m.messages, m.users),
            tl::enums::messages::Messages::NotModified(_) => return Ok(Vec::new()),
        };
        Ok(extract_updates_batch(self_account_id, &messages, &users).inbox_messages)
    }

    pub(crate) async fn matches_service_username(&self, expected: &str) -> laravel::Result<bool> {
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let me = match self.client.get_me().await {
            Ok(user) => user,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        Ok(!me.is_bot() && !expected.is_empty() && me.username().is_some_and(|u| u.eq_ignore_ascii_case(expected)))
    }

    pub(crate) async fn recent_pairing_proofs(&self) -> laravel::Result<Vec<(i64, String)>> {
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let mut dialogs = self.client.iter_dialogs();
        let mut proofs = Vec::new();
        for _ in 0..100 {
            let dialog = match dialogs.next().await {
                Ok(Some(dialog)) => dialog,
                Ok(None) => break,
                Err(error) => return Err(self.restore_failure(error).await),
            };
            let (Peer::User(user), Some(msg)) = (dialog.peer, dialog.last_message) else {
                continue;
            };
            if user.is_self()
                || user.is_bot()
                || msg.outgoing()
                || msg.forward_header().is_some()
                || msg.edit_date().is_some()
                || msg.via_bot_id().is_some()
                || msg.media().is_some()
                || msg.peer_id() != user.id()
                || msg.sender_id() != Some(user.id())
            {
                continue;
            }
            let text = msg.text().trim();
            if text.len() == 32
                && text.bytes().all(|b| b.is_ascii_hexdigit())
                && let Some(peer) = user.id().bare_id()
            {
                proofs.push((peer, text.to_owned()));
            }
        }
        Ok(proofs)
    }

    pub(crate) async fn verify_managed_channel_rights(
        &self,
        channel_chat_id: i64,
        beneficiary_peer_id: i64,
    ) -> laravel::Result<Result<String, &'static str>> {
        use super::provider::UploadDestination;
        use super::publication::telegram::{check_managed_channel_rights, normalize_bot_api_chat_id};
        use grammers_client::InvocationError;

        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let dc_id = self.forwarding_dc()?;
        let (true, bare_id) = normalize_bot_api_chat_id(UploadDestination::Channel(channel_chat_id))? else {
            return Ok(Err("channel_inaccessible"));
        };
        let Ok(access_hash) = self.resolve_channel_access_hash(channel_chat_id, bare_id, dc_id).await else {
            return Ok(Err("channel_inaccessible"));
        };
        let Ok(beneficiary_access_hash) = self.resolve_user_access_hash(beneficiary_peer_id).await else {
            return Ok(Err("owner_not_creator"));
        };
        let res = match tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                dc_id,
                &tl::functions::channels::GetChannels {
                    id: vec![
                        tl::types::InputChannel {
                            channel_id: bare_id,
                            access_hash,
                        }
                        .into(),
                    ],
                },
            ),
        )
        .await
        {
            Ok(Ok(res)) => res,
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        let chats = match res {
            tl::enums::messages::Chats::Chats(v) => v.chats,
            tl::enums::messages::Chats::Slice(v) => v.chats,
        };
        let [tl::enums::Chat::Channel(ch)] = chats.as_slice() else {
            return Ok(Err("channel_inaccessible"));
        };
        if ch.id != bare_id {
            return Ok(Err("channel_inaccessible"));
        }
        let participant = match tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                dc_id,
                &tl::functions::channels::GetParticipant {
                    channel: tl::types::InputChannel {
                        channel_id: bare_id,
                        access_hash,
                    }
                    .into(),
                    participant: tl::types::InputPeerUser {
                        user_id: beneficiary_peer_id,
                        access_hash: beneficiary_access_hash,
                    }
                    .into(),
                },
            ),
        )
        .await
        {
            Ok(Ok(tl::enums::channels::ChannelParticipant::Participant(p))) => Some(p.participant),
            Ok(Err(InvocationError::Rpc(rpc)))
                if matches!(
                    rpc.name.as_str(),
                    "USER_NOT_PARTICIPANT" | "CHAT_ADMIN_REQUIRED" | "CHANNEL_PRIVATE" | "CHANNEL_INVALID"
                ) =>
            {
                None
            }
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        Ok(check_managed_channel_rights(ch, participant.as_ref(), beneficiary_peer_id).map(|()| ch.title.clone()))
    }

    pub(crate) async fn recent_channel_proofs(
        &self,
        pending_peers: &[i64],
    ) -> laravel::Result<Vec<(i64, String, i64, String)>> {
        if pending_peers.is_empty() {
            return Ok(Vec::new());
        }
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let mut dialogs = self.client.iter_dialogs();
        let mut candidates = Vec::new();
        for _ in 0..100 {
            let dialog = match dialogs.next().await {
                Ok(Some(dialog)) => dialog,
                Ok(None) => break,
                Err(error) => return Err(self.restore_failure(error).await),
            };
            let (Peer::Channel(channel), Some(msg)) = (dialog.peer, dialog.last_message) else {
                continue;
            };
            if msg.outgoing()
                || msg.forward_header().is_some()
                || msg.edit_date().is_some()
                || msg.via_bot_id().is_some()
                || msg.media().is_some()
                || msg.peer_id() != channel.id()
            {
                continue;
            }
            let text = msg.text().trim();
            let Some(hex) = text.strip_prefix("ROXI-CH-").or_else(|| text.strip_prefix("roxi-ch-")) else {
                continue;
            };
            if hex.len() == 32
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
                && let Some(bot_chat_id) = channel.id().bot_api_dialog_id()
                && bot_chat_id <= -1_000_000_000_001
            {
                candidates.push((bot_chat_id, text.to_owned()));
            }
        }
        let mut proofs = Vec::new();
        for (channel_chat_id, code) in candidates {
            for &peer_id in pending_peers {
                self.check_shared_ownership().await?;
                if let Ok(title) = self.verify_managed_channel_rights(channel_chat_id, peer_id).await? {
                    proofs.push((channel_chat_id, title, peer_id, code));
                    break;
                }
            }
        }
        Ok(proofs)
    }

    pub(crate) async fn verify_managed_group_rights(
        &self,
        group_chat_id: i64,
        beneficiary_peer_id: i64,
    ) -> laravel::Result<Result<String, &'static str>> {
        use super::provider::UploadDestination;
        use super::publication::telegram::{check_managed_group_rights, normalize_bot_api_chat_id};
        use grammers_client::InvocationError;

        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let dc_id = self.forwarding_dc()?;
        let (true, bare_id) = normalize_bot_api_chat_id(UploadDestination::Group(group_chat_id))? else {
            return Ok(Err("group_inaccessible"));
        };
        let Ok(access_hash) = self.resolve_channel_access_hash(group_chat_id, bare_id, dc_id).await else {
            return Ok(Err("group_inaccessible"));
        };
        let Ok(beneficiary_access_hash) = self.resolve_user_access_hash(beneficiary_peer_id).await else {
            return Ok(Err("owner_not_creator"));
        };
        let res = match tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                dc_id,
                &tl::functions::channels::GetChannels {
                    id: vec![
                        tl::types::InputChannel {
                            channel_id: bare_id,
                            access_hash,
                        }
                        .into(),
                    ],
                },
            ),
        )
        .await
        {
            Ok(Ok(res)) => res,
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        let chats = match res {
            tl::enums::messages::Chats::Chats(v) => v.chats,
            tl::enums::messages::Chats::Slice(v) => v.chats,
        };
        let [tl::enums::Chat::Channel(ch)] = chats.as_slice() else {
            return Ok(Err("group_inaccessible"));
        };
        if ch.id != bare_id {
            return Ok(Err("group_inaccessible"));
        }
        let participant = match tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                dc_id,
                &tl::functions::channels::GetParticipant {
                    channel: tl::types::InputChannel {
                        channel_id: bare_id,
                        access_hash,
                    }
                    .into(),
                    participant: tl::types::InputPeerUser {
                        user_id: beneficiary_peer_id,
                        access_hash: beneficiary_access_hash,
                    }
                    .into(),
                },
            ),
        )
        .await
        {
            Ok(Ok(tl::enums::channels::ChannelParticipant::Participant(p))) => Some(p.participant),
            Ok(Err(InvocationError::Rpc(rpc)))
                if matches!(
                    rpc.name.as_str(),
                    "USER_NOT_PARTICIPANT" | "CHAT_ADMIN_REQUIRED" | "CHANNEL_PRIVATE" | "CHANNEL_INVALID"
                ) =>
            {
                None
            }
            Ok(Err(error)) => return Err(self.restore_failure(error).await),
            Err(_) => return Err(SessionError::Unavailable.into()),
        };
        Ok(check_managed_group_rights(ch, participant.as_ref(), beneficiary_peer_id).map(|()| ch.title.clone()))
    }

    pub(crate) async fn recent_group_proofs(
        &self,
        pending_peers: &[i64],
    ) -> laravel::Result<Vec<(i64, String, i64, String)>> {
        use grammers_session::types::PeerKind;

        if pending_peers.is_empty() {
            return Ok(Vec::new());
        }
        self.check_shared_ownership().await?;
        self.check_flood().await?;
        let mut dialogs = self.client.iter_dialogs();
        let mut candidates = Vec::new();
        for _ in 0..100 {
            let dialog = match dialogs.next().await {
                Ok(Some(dialog)) => dialog,
                Ok(None) => break,
                Err(error) => return Err(self.restore_failure(error).await),
            };
            let (Peer::Channel(channel), Some(msg)) = (dialog.peer, dialog.last_message) else {
                continue;
            };
            if msg.outgoing()
                || msg.forward_header().is_some()
                || msg.edit_date().is_some()
                || msg.via_bot_id().is_some()
                || msg.media().is_some()
                || msg.peer_id() != channel.id()
            {
                continue;
            }
            let Some(sender_id) = msg.sender_id() else {
                continue;
            };
            if sender_id.kind() != PeerKind::User {
                continue;
            }
            let Some(sender_user_id) = sender_id.bare_id().filter(|id| *id > 0 && pending_peers.contains(id)) else {
                continue;
            };
            let text = msg.text().trim();
            let Some(hex) = text
                .strip_prefix("ROXI-GRP-")
                .or_else(|| text.strip_prefix("roxi-grp-"))
            else {
                continue;
            };
            if hex.len() == 32
                && hex.bytes().all(|b| b.is_ascii_hexdigit())
                && let Some(bot_chat_id) = channel.id().bot_api_dialog_id()
                && bot_chat_id <= -1_000_000_000_001
            {
                candidates.push((bot_chat_id, sender_user_id, text.to_owned()));
            }
        }
        let mut proofs = Vec::new();
        for (group_chat_id, peer_id, code) in candidates {
            self.check_shared_ownership().await?;
            if let Ok(title) = self.verify_managed_group_rights(group_chat_id, peer_id).await? {
                proofs.push((group_chat_id, title, peer_id, code));
            }
        }
        Ok(proofs)
    }

    /// Start from a dedicated command/job, outside an enclosing DB transaction.
    /// No default direct connection: the caller must select a trusted route.
    pub async fn start(
        user_id: i64,
        id: i64,
        api_id: i32,
        proxy_url: Option<String>,
        allow_direct: bool,
    ) -> laravel::Result<Self> {
        let route = proxy_url.as_deref().map(ProxyRoute::parse).transpose()?;
        Self::start_with_route(user_id, id, api_id, route, allow_direct).await
    }

    pub(crate) async fn start_with_route(
        user_id: i64,
        id: i64,
        api_id: i32,
        route: Option<ProxyRoute>,
        allow_direct: bool,
    ) -> laravel::Result<Self> {
        Self::start_inner(user_id, id, api_id, route, allow_direct, false).await
    }

    pub(in crate::domains::telegram) async fn start_for_browser_auth(
        user_id: i64,
        id: i64,
        api_id: i32,
        parsed_route: Option<ProxyRoute>,
        allow_direct: bool,
    ) -> laravel::Result<Self> {
        Self::start_inner(user_id, id, api_id, parsed_route, allow_direct, true).await
    }

    pub(in crate::domains::telegram) fn has_persisted_checkpoint(&self) -> bool {
        self.session.has_checkpoint()
    }

    async fn start_inner(
        user_id: i64,
        id: i64,
        api_id: i32,
        parsed_route: Option<ProxyRoute>,
        allow_direct: bool,
        allow_request_context: bool,
    ) -> laravel::Result<Self> {
        if api_id <= 0 || (!allow_direct && parsed_route.is_none()) {
            return Err(SessionError::Unavailable.into());
        }
        let context = laravel::context::Context::current().ok_or(SessionError::Unavailable)?;
        if !allow_request_context && context.is_request() {
            return Err(SessionError::Unavailable.into());
        }
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = Arc::new(PostgresSession::open_guarded(user_id, id, &spool).await?);
        let proxied = parsed_route.is_some();
        let (activity, routes) = TunnelActivity::channel(!proxied);
        let (grammers_proxy_url, http_bridge) = match resolve_grammers_proxy(parsed_route, &activity).await {
            Ok(resolved) => resolved,
            Err(error) => {
                let _ = registry::release(session.lease()).await;
                return Err(error);
            }
        };
        let (client, runner, cancel_connect) = Self::sender(&session, api_id, grammers_proxy_url);
        let ownership_failed = Arc::new(AtomicBool::new(false));
        let heartbeat = Self::spawn_heartbeat(session.clone(), ownership_failed.clone(), HEARTBEAT_INTERVAL, routes);
        Ok(Self {
            session,
            client,
            runner: Some(runner),
            cancel_connect,
            sender_joined: false,
            route_reconnects: 0,
            heartbeat,
            ownership_failed,
            evidence_unstored: AtomicBool::new(false),
            #[cfg(test)]
            music_fixture: None,
            challenge: Challenge::Idle,
            replacing_account: None,
            attempts: 0,
            api_id,
            http_bridge,
            activity,
            proxied,
            allow_direct,
            secondary_dc_auth_times: tokio::sync::Mutex::new(std::collections::HashMap::new()),
        })
    }

    fn spawn_heartbeat(
        session: Arc<PostgresSession>,
        failed: Arc<AtomicBool>,
        interval: Duration,
        mut routes: tokio::sync::watch::Receiver<TunnelActivity>,
    ) -> JoinHandle<()> {
        laravel::task::spawn(async move {
            // Coalesce bursts of DC opens/closes without blocking the transport.
            // Acquisition already published an idle route. Direct mode has no bridge event.
            if routes.borrow().snapshot().0 == "direct" {
                routes.mark_changed();
            }
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(interval) => {},
                    changed = routes.changed() => {
                        if changed.is_err() { break; }
                        tokio::time::sleep(Duration::from_millis(100).min(interval)).await;
                    }
                }
                let (mode, ids) = routes.borrow_and_update().snapshot();
                if !matches!(
                    tokio::time::timeout(
                        HEARTBEAT_TIMEOUT,
                        registry::heartbeat_with_routes(session.lease(), Some(mode), &ids)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    failed.store(true, Ordering::Release);
                    tracing::warn!(
                        session_id = session.lease().id(),
                        "Telegram ownership heartbeat failed; new work fenced"
                    );
                    break;
                }
            }
        })
    }

    /// Check persisted ownership at every logical RPC boundary, not per byte.
    /// Once uncertain, this runtime cannot resume even if the DB recovers.
    pub async fn check_ownership(&mut self) -> laravel::Result<()> {
        let result = self.check_shared_ownership().await;
        if result.is_err() {
            self.challenge = Challenge::Blocked;
        }
        result
    }

    #[cfg(test)]
    pub(super) fn set_verified_fixture(&mut self, account: i64) {
        assert_eq!(self.session.lease().account_id(), Some(account));
        self.challenge = Challenge::Verified(account);
    }

    pub(crate) fn verified_account(&self) -> Option<i64> {
        match self.challenge {
            Challenge::Verified(id)
                if !self.ownership_failed.load(Ordering::Acquire)
                    && !self.heartbeat.is_finished()
                    && self.runner.as_ref().is_some_and(|task| !task.is_finished()) =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    pub(crate) async fn check_shared_ownership(&self) -> laravel::Result<()> {
        // Read revocation, lease ownership and DC restrictions in one PostgreSQL snapshot.
        let persisted = tokio::time::timeout(HEARTBEAT_TIMEOUT, registry::check_current(self.session.lease())).await;
        match persisted {
            Ok(Err(error)) if error.downcast_ref::<super::rpc::InvalidSession>().is_some() => {
                self.ownership_failed.store(true, Ordering::Release);
                Err(error)
            }
            Ok(Ok(redirect))
                if !self.ownership_failed.load(Ordering::Acquire)
                    && !self.heartbeat.is_finished()
                    && self.runner.as_ref().is_some_and(|runner| !runner.is_finished()) =>
            {
                match redirect {
                    Some(migration) => Err(migration.into()),
                    None => Ok(()),
                }
            }
            _ => {
                self.ownership_failed.store(true, Ordering::Release);
                self.client.disconnect();
                Err(SessionError::Unavailable.into())
            }
        }
    }

    pub(crate) fn connection_params(proxy_url: Option<String>) -> ConnectionParams {
        ConnectionParams {
            device_model: super::privacy::TELEGRAM_CLIENT_DEVICE_MODEL.to_owned(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            proxy_url,
            retry_policy: Box::new(NoRetries),
            ..Default::default()
        }
    }

    fn sender(
        session: &Arc<PostgresSession>,
        api_id: i32,
        proxy_url: Option<String>,
    ) -> (Client, JoinHandle<()>, Arc<tokio::sync::Notify>) {
        let pool = SenderPool::with_configuration(session.clone(), api_id, Self::connection_params(proxy_url));
        let client = Client::new(pool.handle);
        let cancel_connect = Arc::new(tokio::sync::Notify::new());
        let cancelled = cancel_connect.clone();
        let session = session.clone();
        let runner = laravel::task::spawn(async move {
            let mut run = std::pin::pin!(pool.runner.run());
            tokio::select! {
                _ = &mut run => {}
                _ = cancelled.notified() => {
                    // Grammers 0.12 awaits the initial handshake inline and cannot read Quit.
                    // It calls set_dc_option before spawning any sender. Once that starts,
                    // keep polling this same future to finish writes and join all senders.
                    if session.dc_write_started() {
                        run.await;
                    }
                }
            }
        });
        // This runtime is for RPCs; update consumption is not enabled yet.
        drop(pool.updates);
        (client, runner, cancel_connect)
    }

    fn checked_result<T>(&self, result: laravel::Result<T>) -> laravel::Result<T> {
        if let Err(error) = &result {
            if error.downcast_ref::<super::rpc::ProviderEvidenceUnstored>().is_some() {
                self.evidence_unstored.store(true, Ordering::Release);
                self.ownership_failed.store(true, Ordering::Release);
            } else if crate::domains::transfers::durable::database_failure(error) {
                self.ownership_failed.store(true, Ordering::Release);
            }
        }
        result
    }

    fn unstored_provider_evidence(&self) -> laravel::Error {
        self.evidence_unstored.store(true, Ordering::Release);
        self.ownership_failed.store(true, Ordering::Release);
        super::rpc::ProviderEvidenceUnstored.into()
    }

    async fn restore_failure(&self, error: grammers_client::InvocationError) -> laravel::Error {
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && let Some(migration) = super::rpc::dc_migration(rpc)
        {
            if let Err(_error) =
                super::rpc::record_dc_migration(self.session.lease().user_id(), self.session.lease().id(), migration)
                    .await
            {
                return self.unstored_provider_evidence();
            }
            return migration.into();
        }
        if let grammers_client::InvocationError::Session(inner) = &error
            && let Some(migration) = inner.downcast_ref::<super::registry::SessionError>()
            && matches!(migration, super::registry::SessionError::DcMigration)
        {
            return match super::rpc::ensure_dc_route(self.session.lease().user_id(), self.session.lease().id()).await {
                Err(error) => error,
                Ok(()) => super::rpc::DcMigrationRequired { target: None }.into(),
            };
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && super::rpc::is_invalid_session(rpc)
        {
            if let Err(_error) =
                super::rpc::record_invalid_session(self.session.lease().user_id(), self.session.lease().id()).await
            {
                return self.unstored_provider_evidence();
            }
            return super::rpc::InvalidSession.into();
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && let Some(seconds) = super::rpc::flood_seconds(rpc)
        {
            if let Err(_error) =
                super::flood::record(self.session.lease().user_id(), self.session.lease().id(), seconds).await
            {
                return self.unstored_provider_evidence();
            }
            return super::publication::RemoteReadError::RateLimited(seconds).into();
        }
        if let grammers_client::InvocationError::Rpc(rpc) = &error
            && super::rpc::is_authentication(rpc)
        {
            if self.session.lease().account_id().is_some()
                && let Err(_error) =
                    super::rpc::record_authentication(self.session.lease().user_id(), self.session.lease().id()).await
            {
                return self.unstored_provider_evidence();
            }
            return super::rpc::AuthenticationRequired.into();
        }
        self.restore_error(error).into()
    }
    async fn check_flood(&self) -> laravel::Result<()> {
        super::flood::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await
    }

    fn restore_error(&self, error: grammers_client::InvocationError) -> SessionError {
        if self.proxied && super::proxy::before_dispatch(&error) {
            SessionError::ProxyBeforeDispatch
        } else {
            SessionError::Remote
        }
    }

    /// Check the real authorized identity before exposing an account as usable.
    pub async fn restore(&mut self) -> laravel::Result<AuthOutcome> {
        self.restore_expected(None, false, RPC_DEADLINE).await
    }

    /// Only an explicit personal sign-in may resume a redirect left by an older build.
    pub(crate) async fn prepare_pending_login(&self) -> laravel::Result<()> {
        use grammers_client::session::Session;
        let lease = self.session.lease();
        if lease.kind() != ConnectionKind::Personal
            || lease.state() != SessionState::Pending
            || lease.account_id().is_none()
            || !self.has_persisted_checkpoint()
            || !matches!(self.challenge, Challenge::Idle)
        {
            return Ok(());
        }
        if let Err(error) = self.check_shared_ownership().await {
            let Some(target) = error
                .downcast_ref::<super::rpc::DcMigrationRequired>()
                .and_then(|redirect| redirect.target)
                .filter(|dc| (1..=5).contains(dc))
            else {
                return Err(error);
            };
            if target == self.session.home_dc_id()? {
                return Err(error);
            }
            self.check_flood().await?;
            super::rpc::ensure_authenticated(lease.user_id(), lease.id()).await?;
            self.session.resume_login_dc(target).await?;
        }
        Ok(())
    }

    pub(crate) async fn restore_interactive(&mut self) -> laravel::Result<AuthOutcome> {
        self.prepare_pending_login().await?;
        self.restore_expected(None, true, RPC_DEADLINE).await
    }

    pub(super) async fn restore_shared(&mut self, deadline: Duration) -> laravel::Result<AuthOutcome> {
        self.restore_expected(None, false, deadline).await
    }

    pub(super) fn failed_to_open_tunnel(&self) -> bool {
        self.http_bridge
            .as_ref()
            .is_some_and(HttpConnectBridge::attempted_without_tunnel)
    }

    async fn restore_expected(
        &mut self,
        expected: Option<(i64, i32)>,
        interactive: bool,
        deadline: Duration,
    ) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        self.check_flood().await?;
        super::rpc::ensure_dc_route(self.session.lease().user_id(), self.session.lease().id()).await?;
        if !interactive {
            super::rpc::ensure_authenticated(self.session.lease().user_id(), self.session.lease().id()).await?;
        }
        if !matches!(self.challenge, Challenge::Idle) {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        // Grammers is_authorized() collapses all 401 responses to false.
        // Preserve the typed reply on registered authorized accounts, while allowing
        // pending (including reconnected) connections to enter interactive login.
        if self.session.lease().state() == SessionState::Authorized && self.session.lease().account_id().is_some() {
            if let Err(error) = tokio::time::timeout(
                deadline,
                self.client
                    .invoke(&grammers_client::tl::functions::updates::GetState {}),
            )
            .await
            .map_err(|_| SessionError::Remote)?
            {
                return Err(self.restore_failure(error).await);
            }
        } else {
            let authorized = match tokio::time::timeout(deadline, self.client.is_authorized())
                .await
                .map_err(|_| SessionError::Remote)?
            {
                Ok(value) => value,
                Err(error) => return Err(self.restore_failure(error).await),
            };
            if !authorized {
                self.challenge = Challenge::Idle;
                return Ok(AuthOutcome::NotAuthorized);
            }
        }
        self.finish(expected, deadline).await
    }

    pub async fn request_code(&mut self, phone: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
        self.request_code_for(phone, api_hash, PhoneLoginIntent::SignIn).await
    }

    pub(super) async fn request_code_for(
        &mut self,
        phone: &str,
        api_hash: &str,
        intent: PhoneLoginIntent,
    ) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if self.session.lease().kind() != ConnectionKind::Personal
            || self.session.lease().state() != SessionState::Pending
            || !matches!(self.challenge, Challenge::Idle)
            || !valid_phone(phone)
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        if let PhoneLoginIntent::ChangeAccount(previous) = intent {
            self.begin_account_change(previous).await?;
        }
        let lease = self.session.lease();
        crate::domains::telegram::actions::account_login::check_phone(lease.user_id(), lease.id(), phone, intent)
            .await?;
        self.check_flood().await?;
        self.challenge = Challenge::Blocked;
        let authorized = match tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        if authorized {
            return Err(SessionError::Identity.into());
        }
        self.check_ownership().await?;
        let token = match tokio::time::timeout(RPC_DEADLINE, self.client.request_login_code(phone, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        self.challenge = Challenge::Code(token);
        Ok(AuthOutcome::CodeRequired)
    }

    pub async fn submit_code(&mut self, code: &str) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if code.is_empty()
            || code.len() > 12
            || !code.bytes().all(|b| b.is_ascii_digit())
            || self.attempts >= MAX_AUTH_ATTEMPTS
        {
            return Err(SessionError::Unavailable.into());
        }
        let Challenge::Code(token) = std::mem::replace(&mut self.challenge, Challenge::Blocked) else {
            return Err(SessionError::Unavailable.into());
        };
        self.attempts += 1;
        match tokio::time::timeout(RPC_DEADLINE, self.client.sign_in(&token, code))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(_) => self.finish(None, RPC_DEADLINE).await,
            Err(SignInError::PasswordRequired(token)) => {
                self.challenge = Challenge::Password(token);
                self.attempts = 0;
                Ok(AuthOutcome::PasswordRequired)
            }
            Err(SignInError::InvalidCode) => {
                self.challenge = Challenge::Code(token);
                Ok(AuthOutcome::InvalidCode)
            }
            Err(SignInError::SignUpRequired) => Ok(AuthOutcome::SignUpRequired),
            Err(SignInError::Other(error)) => Err(self.restore_failure(error).await),
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    pub async fn submit_password(&mut self, password: &[u8]) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if password.is_empty() || password.len() > 1024 || self.attempts >= MAX_AUTH_ATTEMPTS {
            return Err(SessionError::Unavailable.into());
        }
        let Challenge::Password(token) = std::mem::replace(&mut self.challenge, Challenge::Blocked) else {
            return Err(SessionError::Unavailable.into());
        };
        self.attempts += 1;
        match tokio::time::timeout(RPC_DEADLINE, self.client.check_password(token, password))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(_) => self.finish(None, RPC_DEADLINE).await,
            Err(SignInError::InvalidPassword(token)) => {
                self.challenge = Challenge::Password(token);
                Ok(AuthOutcome::InvalidPassword)
            }
            Err(SignInError::Other(error)) => Err(self.restore_failure(error).await),
            Err(_) => Err(SessionError::Remote.into()),
        }
    }

    async fn prepare_qr_password(&mut self) -> laravel::Result<QrLoginOutcome> {
        let password_raw = match tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke(&tl::functions::account::GetPassword {}),
        )
        .await
        .map_err(|_| SessionError::Remote)?
        {
            Ok(tl::enums::account::Password::Password(pw)) => pw,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        self.challenge = Challenge::Password(PasswordToken::new(password_raw));
        self.attempts = 0;
        Ok(QrLoginOutcome::PasswordRequired)
    }

    async fn finalize_qr_success(&mut self) -> laravel::Result<QrLoginOutcome> {
        match self.finish(None, RPC_DEADLINE).await? {
            AuthOutcome::Authorized(account) => Ok(QrLoginOutcome::Authorized(account)),
            _ => Err(SessionError::Identity.into()),
        }
    }

    pub(super) async fn begin_account_change(&mut self, previous: i64) -> laravel::Result<()> {
        let lease = self.session.lease();
        if self.has_persisted_checkpoint()
            || lease.state() != SessionState::Pending
            || lease.account_id() != Some(previous)
            || !matches!(self.challenge, Challenge::Idle)
        {
            return Err(SessionError::Identity.into());
        }
        crate::domains::telegram::actions::account_login::require_replaceable(lease.user_id(), lease.id(), previous)
            .await?;
        self.replacing_account = Some(previous);
        Ok(())
    }

    pub async fn export_qr_login(&mut self, api_hash: &str) -> laravel::Result<QrLoginOutcome> {
        self.check_ownership().await?;
        if (!self.proxied && !self.allow_direct)
            || self.session.lease().kind() != ConnectionKind::Personal
            || self.session.lease().state() != SessionState::Pending
            || !matches!(self.challenge, Challenge::Idle)
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        self.check_flood().await?;

        let req = tl::functions::auth::ExportLoginToken {
            api_id: self.api_id,
            api_hash: api_hash.to_owned(),
            except_ids: self.replacing_account.into_iter().collect(),
        };
        let token_res = match tokio::time::timeout(RPC_DEADLINE, self.client.invoke(&req))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(InvocationError::Rpc(rpc)) if rpc.name == "SESSION_PASSWORD_NEEDED" => {
                return self.prepare_qr_password().await;
            }
            Err(error) => return Err(self.restore_failure(error).await),
        };

        match token_res {
            tl::enums::auth::LoginToken::Token(tl::types::auth::LoginToken { expires, token }) => {
                Ok(QrLoginOutcome::Token {
                    token,
                    expires_at: i64::from(expires),
                })
            }
            tl::enums::auth::LoginToken::Success(_) => self.finalize_qr_success().await,
            tl::enums::auth::LoginToken::MigrateTo(tl::types::auth::LoginTokenMigrateTo { dc_id, token }) => {
                if !is_valid_media_dc(dc_id) {
                    return Err(SessionError::Remote.into());
                }
                // get_me and the optional password step must use the DC that accepts the QR token.
                grammers_client::session::Session::set_home_dc_id(self.session.as_ref(), dc_id).await?;
                let imported = match tokio::time::timeout(
                    RPC_DEADLINE,
                    self.client
                        .invoke_in_dc(dc_id, &tl::functions::auth::ImportLoginToken { token }),
                )
                .await
                .map_err(|_| SessionError::Remote)?
                {
                    Ok(value) => value,
                    Err(InvocationError::Rpc(rpc)) if rpc.name == "SESSION_PASSWORD_NEEDED" => {
                        return self.prepare_qr_password().await;
                    }
                    Err(error) => return Err(self.restore_failure(error).await),
                };
                match imported {
                    tl::enums::auth::LoginToken::Success(_) => self.finalize_qr_success().await,
                    tl::enums::auth::LoginToken::Token(t) => Ok(QrLoginOutcome::Token {
                        token: t.token,
                        expires_at: i64::from(t.expires),
                    }),
                    tl::enums::auth::LoginToken::MigrateTo(_) => Err(SessionError::Remote.into()),
                }
            }
        }
    }

    pub async fn sign_in_bot(&mut self, token: &str, api_hash: &str) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        if self.session.lease().kind() != ConnectionKind::Bot
            || self.session.lease().state() != SessionState::Pending
            || !matches!(self.challenge, Challenge::Idle)
            || token.is_empty()
            || token.len() > 512
            || !valid_hash(api_hash)
        {
            return Err(SessionError::Unavailable.into());
        }
        self.challenge = Challenge::Blocked;
        let authorized = match tokio::time::timeout(RPC_DEADLINE, self.client.is_authorized())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        if authorized {
            return Err(SessionError::Identity.into());
        }
        self.check_ownership().await?;
        if let Err(error) = tokio::time::timeout(RPC_DEADLINE, self.client.bot_sign_in(token, api_hash))
            .await
            .map_err(|_| SessionError::Remote)?
        {
            return Err(self.restore_failure(error).await);
        }
        self.finish(None, RPC_DEADLINE).await
    }

    async fn finish(&mut self, expected: Option<(i64, i32)>, deadline: Duration) -> laravel::Result<AuthOutcome> {
        self.check_ownership().await?;
        self.challenge = Challenge::Blocked;
        self.check_flood().await?;
        let user = match tokio::time::timeout(deadline, self.client.get_me())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            Ok(value) => value,
            Err(error) => return Err(self.restore_failure(error).await),
        };
        let account = user.id().bare_id().ok_or(SessionError::Identity)?;
        let home_dc = grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        let full_name = user.full_name();
        let profile = registry::VerifiedAccountProfile {
            display_name: Some(full_name.as_str()),
            username: user.username(),
            phone: user.phone(),
        };
        self.finish_identity(expected, account, user.is_bot(), home_dc, profile)
            .await
    }

    async fn finish_identity(
        &mut self,
        expected: Option<(i64, i32)>,
        account: i64,
        is_bot: bool,
        home_dc: i32,
        profile: registry::VerifiedAccountProfile<'_>,
    ) -> laravel::Result<AuthOutcome> {
        self.challenge = Challenge::Blocked;
        if let Some(identity) = expected {
            if identity != (account, home_dc) {
                return Err(SessionError::Identity.into());
            }
            self.check_ownership().await?;
            super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
            registry::confirm_reconnect_with_profile(self.session.lease(), account, is_bot, home_dc, profile).await?;
        } else {
            registry::authorize_verified_with_profile(
                self.session.lease(),
                account,
                is_bot,
                home_dc,
                profile,
                self.replacing_account,
            )
            .await?;
        }
        self.challenge = Challenge::Verified(account);
        Ok(AuthOutcome::Authorized(account))
    }

    pub fn forwarding_dc(&self) -> laravel::Result<i32> {
        if !matches!(self.challenge, Challenge::Verified(_)) {
            return Err(SessionError::Identity.into());
        }
        Ok(grammers_client::session::Session::home_dc_id(self.session.as_ref())?)
    }

    async fn resolve_user_access_hash(&self, user_id: i64) -> laravel::Result<i64> {
        self.resolve_recipient_access_hash(user_id, false).await
    }

    async fn resolve_recipient_access_hash(&self, user_id: i64, expect_bot: bool) -> laravel::Result<i64> {
        use super::provider::ProviderError;
        use grammers_session::types::{PeerId, PeerInfo};

        if user_id <= 0 {
            return Err(ProviderError::ScopeMismatch.into());
        }
        let peer_id = PeerId::user_unchecked(user_id);
        if let Some(PeerInfo::User {
            id,
            auth: Some(auth),
            bot,
            is_self,
        }) = grammers_client::session::Session::peer(self.session.as_ref(), peer_id)
            .await
            .map_err(|_| ProviderError::Unavailable)?
        {
            if id != user_id || bot != Some(expect_bot) || is_self != Some(false) {
                return Err(ProviderError::ScopeMismatch.into());
            }
            return Ok(auth.hash());
        }
        let mut dialogs = self.client.iter_dialogs();
        let mut scanned = 0usize;
        while scanned < 200 {
            let next_dialog = tokio::time::timeout(RPC_DEADLINE, dialogs.next())
                .await
                .map_err(|_| ProviderError::Unavailable)?
                .map_err(|_| ProviderError::Unavailable)?;
            let Some(dialog) = next_dialog else {
                break;
            };
            scanned += 1;
            if let Peer::User(u) = dialog.peer()
                && u.id().bare_id() == Some(user_id)
            {
                if u.is_bot() != expect_bot || u.is_self() {
                    return Err(ProviderError::ScopeMismatch.into());
                }
                if let Some(peer_ref) = u.to_ref().await.map_err(|_| ProviderError::Unavailable)? {
                    return Ok(peer_ref.auth.hash());
                }
            }
        }
        Err(ProviderError::Unavailable.into())
    }

    async fn resolve_channel_access_hash(&self, chat_id: i64, bare_id: i64, dc_id: i32) -> laravel::Result<i64> {
        use super::provider::ProviderError;
        use grammers_session::types::{PeerId, PeerInfo, PeerKind};

        let peer_id = PeerId::channel_unchecked(bare_id);
        if let Some(PeerInfo::Channel {
            id, auth: Some(auth), ..
        }) = grammers_client::session::Session::peer(self.session.as_ref(), peer_id)
            .await
            .map_err(|_| ProviderError::Unavailable)?
            && id == bare_id
        {
            return Ok(auth.hash());
        }
        let mut dialogs = self.client.iter_dialogs();
        let mut scanned = 0usize;
        while scanned < 500 {
            let next_dialog = tokio::time::timeout(RPC_DEADLINE, dialogs.next())
                .await
                .map_err(|_| ProviderError::Unavailable)?
                .map_err(|_| ProviderError::Unavailable)?;
            let Some(dialog) = next_dialog else {
                break;
            };
            scanned += 1;
            let peer = dialog.peer();
            let id_matches = peer.id().bot_api_dialog_id() == Some(chat_id) || peer.id().bare_id() == Some(bare_id);
            if id_matches
                && let Some(peer_ref) = peer.to_ref().await.map_err(|_| ProviderError::Unavailable)?
                && peer_ref.id.kind() == PeerKind::Channel
            {
                return Ok(peer_ref.auth.hash());
            }
        }
        if let Ok(chats) = tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                dc_id,
                &tl::functions::channels::GetChannels {
                    id: vec![
                        tl::types::InputChannel {
                            channel_id: bare_id,
                            access_hash: 0,
                        }
                        .into(),
                    ],
                },
            ),
        )
        .await
        .map_err(|_| ProviderError::Unavailable)?
        {
            let items = match chats {
                tl::enums::messages::Chats::Chats(v) => v.chats,
                tl::enums::messages::Chats::Slice(v) => v.chats,
            };
            if let [tl::enums::Chat::Channel(ch)] = items.as_slice()
                && ch.id == bare_id
                && !ch.left
                && !ch.restricted
                && let Some(access_hash) = ch.access_hash
            {
                return Ok(access_hash);
            }
        }
        Err(ProviderError::Unavailable.into())
    }

    async fn resolve_managed_channel_guard(
        &self,
        binding: super::provider::UploadBinding,
    ) -> laravel::Result<Option<super::publication::telegram::ManagedChannelGuard>> {
        use super::provider::{ProviderError, UploadDestination};
        let Some(target) = crate::domains::telegram::actions::managed_uploads::channel_verification_target(
            binding.user_id,
            binding.transfer,
        )
        .await?
        else {
            return Ok(None);
        };
        let expected_dest = if target.is_group {
            UploadDestination::Group(target.destination_chat_id)
        } else {
            UploadDestination::Channel(target.destination_chat_id)
        };
        if target.service_session_id != binding.session_id || binding.destination != expected_dest {
            return Err(ProviderError::ScopeMismatch.into());
        }
        let beneficiary_access_hash = self.resolve_user_access_hash(target.beneficiary_peer_id).await?;
        Ok(Some(super::publication::telegram::ManagedChannelGuard {
            drive_id: target.drive_id,
            service_session_id: target.service_session_id,
            beneficiary_user_id: target.beneficiary_peer_id,
            beneficiary_access_hash,
            is_group: target.is_group,
        }))
    }

    async fn resolve_publication_target(
        &self,
        binding: super::provider::UploadBinding,
    ) -> laravel::Result<(
        bool,
        super::publication::telegram::TargetPeer,
        Option<super::publication::telegram::ManagedChannelGuard>,
    )> {
        use super::provider::{ProviderError, UploadDestination};
        use super::publication::telegram::{TargetPeer, normalize_bot_api_chat_id};
        use grammers_session::types::{PeerId, PeerInfo, PeerKind};

        let is_bot = self.session.lease().kind() == ConnectionKind::Bot;
        let managed_channel = self.resolve_managed_channel_guard(binding).await?;
        let chat_id = match binding.destination {
            UploadDestination::SavedMessages => {
                if is_bot {
                    return Err(SessionError::Identity.into());
                }
                return Ok((false, TargetPeer::SavedMessages, None));
            }
            UploadDestination::DirectUser(user_id)
            | UploadDestination::PrivateChat(user_id)
            | UploadDestination::BotChat(user_id) => {
                if is_bot || user_id == binding.account_id {
                    return Err(ProviderError::ScopeMismatch.into());
                }
                let access_hash = self
                    .resolve_recipient_access_hash(
                        user_id,
                        matches!(binding.destination, UploadDestination::BotChat(_)),
                    )
                    .await?;
                return Ok((false, TargetPeer::DirectUser { user_id, access_hash }, None));
            }
            UploadDestination::Channel(id) | UploadDestination::Group(id) => id,
        };

        let (is_channel_prefix, bare_id) = normalize_bot_api_chat_id(binding.destination)?;
        let peer_id = if is_channel_prefix {
            PeerId::channel_unchecked(bare_id)
        } else {
            PeerId::chat_unchecked(bare_id)
        };

        if let Some(info) = grammers_client::session::Session::peer(self.session.as_ref(), peer_id)
            .await
            .map_err(|_| ProviderError::Unavailable)?
        {
            match info {
                PeerInfo::Channel {
                    id, auth: Some(auth), ..
                } if is_channel_prefix && id == bare_id => {
                    return Ok((
                        is_bot,
                        TargetPeer::Channel {
                            channel_id: id,
                            access_hash: auth.hash(),
                        },
                        managed_channel,
                    ));
                }
                PeerInfo::Chat { id } if !is_channel_prefix && id == bare_id => {
                    return Ok((is_bot, TargetPeer::BasicGroup { chat_id: id }, None));
                }
                _ => {}
            }
        }

        if !is_bot {
            let mut dialogs = self.client.iter_dialogs();
            let mut scanned = 0usize;
            while scanned < 500 {
                let next_dialog = tokio::time::timeout(RPC_DEADLINE, dialogs.next())
                    .await
                    .map_err(|_| ProviderError::Unavailable)?
                    .map_err(|_| ProviderError::Unavailable)?;
                let Some(dialog) = next_dialog else {
                    break;
                };
                scanned += 1;
                let peer = dialog.peer();
                let id_matches = peer.id().bot_api_dialog_id() == Some(chat_id) || peer.id().bare_id() == Some(bare_id);
                if id_matches && let Some(peer_ref) = peer.to_ref().await.map_err(|_| ProviderError::Unavailable)? {
                    match peer_ref.id.kind() {
                        PeerKind::Channel if is_channel_prefix => {
                            let channel_id = peer_ref.id.bare_id().ok_or(ProviderError::Unavailable)?;
                            return Ok((
                                is_bot,
                                TargetPeer::Channel {
                                    channel_id,
                                    access_hash: peer_ref.auth.hash(),
                                },
                                managed_channel,
                            ));
                        }
                        PeerKind::Chat if !is_channel_prefix => {
                            let cid = peer_ref.id.bare_id().ok_or(ProviderError::Unavailable)?;
                            return Ok((is_bot, TargetPeer::BasicGroup { chat_id: cid }, None));
                        }
                        _ => {}
                    }
                }
            }
        }

        if is_channel_prefix {
            if let Ok(chats) = tokio::time::timeout(
                RPC_DEADLINE,
                self.client.invoke_in_dc(
                    binding.dc_id,
                    &tl::functions::channels::GetChannels {
                        id: vec![
                            tl::types::InputChannel {
                                channel_id: bare_id,
                                access_hash: 0,
                            }
                            .into(),
                        ],
                    },
                ),
            )
            .await
            .map_err(|_| ProviderError::Unavailable)?
            {
                let items = match chats {
                    tl::enums::messages::Chats::Chats(v) => v.chats,
                    tl::enums::messages::Chats::Slice(v) => v.chats,
                };
                if let [tl::enums::Chat::Channel(ch)] = items.as_slice()
                    && ch.id == bare_id
                    && !ch.left
                    && !ch.restricted
                    && let Some(access_hash) = ch.access_hash
                {
                    return Ok((
                        is_bot,
                        TargetPeer::Channel {
                            channel_id: ch.id,
                            access_hash,
                        },
                        managed_channel,
                    ));
                }
            }
            Err(ProviderError::Unavailable.into())
        } else {
            Ok((is_bot, TargetPeer::BasicGroup { chat_id: bare_id }, None))
        }
    }

    /// Borrow the verified runtime so no transport can outlive sender ownership.
    pub async fn forward(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: std::num::NonZeroU32,
    ) -> laravel::Result<crate::domains::transfers::durable::pipeline::TickReport> {
        self.forward_with_decision(
            spool,
            binding,
            crate::domains::transfers::durable::pipeline::monitoring::Decision::fixed(width),
        )
        .await
    }

    pub async fn forward_with_decision(
        &self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        decision: crate::domains::transfers::durable::pipeline::monitoring::Decision,
    ) -> laravel::Result<crate::domains::transfers::durable::pipeline::TickReport> {
        self.check_shared_ownership().await?;
        use crate::domains::transfers::durable::pipeline::{self, telegram::TelegramParts};
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let transport = TelegramParts::from_verified(&self.client, &self.ownership_failed, binding, self.proxied);
        let result = pipeline::tick_with_decision(
            spool,
            &transport,
            binding.user_id,
            binding.transfer,
            "telegram-session-worker",
            decision,
        )
        .await;
        self.checked_result(result)
    }

    pub async fn publish(
        &self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
    ) -> laravel::Result<super::publication::MessageLocator> {
        self.check_shared_ownership().await?;
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = super::publication::publish_and_verify(spool, &transport, binding).await;
        self.checked_result(result)
    }

    pub async fn verify_publication(
        &mut self,
        binding: super::provider::UploadBinding,
        message_id: i32,
    ) -> laravel::Result<super::publication::MessageLocator> {
        self.check_ownership().await?;
        if !matches!(self.challenge, Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = super::publication::verify_existing(&transport, binding, message_id).await;
        self.checked_result(result)
    }

    pub async fn audit_storage(
        &mut self,
        binding: super::provider::UploadBinding,
        full: bool,
    ) -> laravel::Result<super::remote_audit::Outcome> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = super::remote_audit::audit(&transport, binding, full).await;
        self.checked_result(result)
    }

    pub async fn recover_missing_source(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        kind: crate::domains::transfers::durable::spool::RecoveryTarget,
        corrupt: bool,
    ) -> laravel::Result<()> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = if corrupt {
            spool.recover_corrupted_source(&transport, binding, kind).await
        } else {
            spool.recover_missing_source(&transport, binding, kind).await
        };
        self.checked_result(result)
    }

    pub async fn settle_deletion(
        &mut self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        mode: super::deletion::Mode,
    ) -> laravel::Result<()> {
        self.check_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = super::deletion::settle(spool, &transport, binding, mode).await;
        self.checked_result(result)
    }

    pub async fn download_cache(
        &self,
        spool: &crate::domains::transfers::durable::spool::Spool,
        binding: super::provider::UploadBinding,
        width: u32,
    ) -> laravel::Result<crate::domains::transfers::durable::spool::CacheTick> {
        self.check_shared_ownership().await?;
        if !matches!(self.challenge,Challenge::Verified(account) if account==binding.account_id)
            || self.session.lease().id() != binding.session_id
            || self.forwarding_dc()? != binding.dc_id
        {
            return Err(SessionError::Identity.into());
        }
        super::provider::ensure_runtime_binding(binding, self.session.lease().user_id()).await?;
        let (is_bot, target, managed_channel) = self.resolve_publication_target(binding).await?;
        let transport = super::publication::telegram::TelegramPublication::new(
            &self.client,
            &self.ownership_failed,
            binding,
            is_bot,
            target,
        )
        .with_managed_channel(managed_channel);
        let result = spool.fill_cache_parallel(&transport, binding, width).await;
        self.checked_result(result)
    }

    /// Only call between settled dispatches. Never release the session
    /// fence or create the replacement until the old sender has joined.
    pub async fn reconnect_proxy(&mut self, route: ProxyRoute) -> laravel::Result<()> {
        self.check_ownership().await?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        let Challenge::Verified(account) = self.challenge else {
            return Err(SessionError::Identity.into());
        };
        let dc = self.forwarding_dc()?;
        if self.route_reconnects >= MAX_ROUTE_RECONNECTS {
            self.challenge = Challenge::Blocked;
            return Err(SessionError::ReconnectBudget.into());
        }
        self.route_reconnects += 1;
        self.challenge = Challenge::Blocked;
        self.stop().await?;
        self.replace_joined_sender(route, account, dc).await
    }

    pub async fn send_direct_message(
        &self,
        username: Option<&str>,
        telegram_user_id: Option<i64>,
        text: &str,
    ) -> laravel::Result<()> {
        self.check_shared_ownership().await?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        let Challenge::Verified(_) = self.challenge else {
            return Err(SessionError::Identity.into());
        };
        let mut peer_ref = None;
        if let Some(handle) = username
            .map(|u| u.trim().trim_start_matches('@'))
            .filter(|u| !u.is_empty())
            && let Some(peer) = tokio::time::timeout(RPC_DEADLINE, self.client.resolve_username(handle))
                .await
                .map_err(|_| SessionError::Remote)?
                .map_err(|_| SessionError::Remote)?
            && let Some(resolved) = peer.to_ref().await.map_err(|_| SessionError::Remote)?
        {
            peer_ref = Some(resolved);
        }
        if peer_ref.is_none()
            && let Some(uid) = telegram_user_id.filter(|id| *id > 0)
        {
            let target_id = grammers_session::types::PeerId::user_unchecked(uid);
            let mut dialogs = self.client.iter_dialogs();
            let mut scanned = 0usize;
            while scanned < 200 {
                let next_dialog = tokio::time::timeout(RPC_DEADLINE, dialogs.next())
                    .await
                    .map_err(|_| SessionError::Remote)?
                    .map_err(|_| SessionError::Remote)?;
                let Some(dialog) = next_dialog else {
                    break;
                };
                scanned += 1;
                if dialog.peer().id() == target_id
                    && let Some(resolved) = dialog.peer().to_ref().await.map_err(|_| SessionError::Remote)?
                {
                    peer_ref = Some(resolved);
                    break;
                }
            }
        }
        let target = peer_ref.ok_or(SessionError::Remote)?;
        self.check_shared_ownership().await?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        match tokio::time::timeout(RPC_DEADLINE, self.client.send_message(target, text)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => {
                let reason = self.restore_failure(error).await;
                if matches!(
                    reason.downcast_ref::<super::publication::RemoteReadError>(),
                    Some(super::publication::RemoteReadError::RateLimited(_))
                ) {
                    return Err(laravel::abort(429));
                }
                Err(laravel::abort(504))
            }
            Err(_) => Err(laravel::abort(504)),
        }
    }

    async fn replace_joined_sender(&mut self, route: ProxyRoute, account: i64, dc: i32) -> laravel::Result<()> {
        // The join may have taken time. Revalidate the exact lease, its
        // persisted restrictions and the committed session before spawning.
        if !self.sender_joined
            || self.runner.is_some()
            || self.ownership_failed.load(Ordering::Acquire)
            || self.heartbeat.is_finished()
            || !matches!(
                tokio::time::timeout(HEARTBEAT_TIMEOUT, registry::check_current(self.session.lease())).await,
                Ok(Ok(_))
            )
        {
            self.ownership_failed.store(true, Ordering::Release);
            return Err(SessionError::Unavailable.into());
        }
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await?;
        if grammers_client::session::Session::home_dc_id(self.session.as_ref())? != dc {
            return Err(SessionError::Identity.into());
        }
        let (grammers_proxy_url, http_bridge) = resolve_grammers_proxy(Some(route), &self.activity).await?;
        let (client, runner, cancel_connect) = Self::sender(&self.session, self.api_id, grammers_proxy_url);
        self.http_bridge = http_bridge;
        self.client = client;
        self.runner = Some(runner);
        self.cancel_connect = cancel_connect;
        self.sender_joined = false;
        self.proxied = true;
        self.challenge = Challenge::Idle;
        if self.restore_expected(Some((account, dc)), false, RPC_DEADLINE).await? != AuthOutcome::Authorized(account) {
            self.challenge = Challenge::Blocked;
            return Err(SessionError::Identity.into());
        }
        Ok(())
    }

    async fn stop(&mut self) -> laravel::Result<()> {
        self.stop_with_deadline(RPC_DEADLINE).await
    }

    async fn stop_with_deadline(&mut self, deadline: Duration) -> laravel::Result<()> {
        self.challenge = Challenge::Blocked;
        self.client.disconnect();
        if self.sender_joined {
            return Ok(());
        }
        // Timeout must not detach the task or manufacture join proof.
        let runner = self.runner.as_mut().ok_or(SessionError::Shutdown)?;
        match tokio::time::timeout(deadline, runner).await {
            Ok(Ok(())) => {
                self.runner.take();
                self.sender_joined = true;
                Ok(())
            }
            Ok(Err(_)) => {
                self.runner.take();
                self.ownership_failed.store(true, Ordering::Release);
                Err(SessionError::Shutdown.into())
            }
            Err(_) => {
                self.ownership_failed.store(true, Ordering::Release);
                Err(SessionError::Shutdown.into())
            }
        }
    }

    pub(super) async fn shutdown_shared(self) -> laravel::Result<()> {
        self.cancel_connect.notify_one();
        self.shutdown().await
    }

    pub async fn shutdown(mut self) -> laravel::Result<()> {
        let stop_result = self.stop().await;
        self.heartbeat.abort();
        let _ = (&mut self.heartbeat).await;
        stop_result?;
        if self.evidence_unstored.load(Ordering::Acquire) {
            // Do not let a fresh automatic runtime forget an unrecorded
            // FloodWait, revocation, authentication block, or DC redirect.
            return Err(super::rpc::ProviderEvidenceUnstored.into());
        }
        if !registry::info(self.session.lease().user_id(), self.session.lease().id())
            .await?
            .invalid_session
        {
            grammers_client::session::Session::home_dc_id(self.session.as_ref())?;
        }
        registry::release(self.session.lease()).await
    }

    pub(in crate::domains::telegram) async fn shutdown_browser_auth(mut self) -> laravel::Result<()> {
        if self.session.lease().state() == SessionState::Pending && !self.has_persisted_checkpoint() {
            self.challenge = Challenge::Blocked;
            self.client.disconnect();
            if let Some(mut runner) = self.runner.take() {
                if tokio::time::timeout(Duration::from_secs(3), &mut runner).await.is_err() {
                    runner.abort();
                    let _ = runner.await;
                }
                self.sender_joined = true;
            }
            self.heartbeat.abort();
            let _ = (&mut self.heartbeat).await;
            return registry::release(self.session.lease()).await;
        }
        self.shutdown().await
    }

    /// Discard a pending login checkpoint belonging to a rejected Telegram
    /// account (`SessionError::Identity` or `SessionError::AccountAlreadyLinked`).
    /// Best-effort signs out the unwanted MTProto auth key, stops the runner so
    /// no late checkpoint write can race, clears `encrypted_snapshot` on the
    /// pending row (preserving `telegram_account_id`), and releases the lease.
    pub(in crate::domains::telegram) async fn discard_rejected_pending_auth(mut self) -> laravel::Result<()> {
        if self.session.lease().state() != SessionState::Pending {
            return self.shutdown().await;
        }
        self.challenge = Challenge::Blocked;
        let _ = tokio::time::timeout(Duration::from_secs(3), self.client.sign_out()).await;
        self.cancel_connect.notify_one();
        self.client.disconnect();
        if let Some(mut runner) = self.runner.take() {
            if tokio::time::timeout(Duration::from_secs(3), &mut runner).await.is_err() {
                runner.abort();
                let _ = runner.await;
            }
            self.sender_joined = true;
        }
        self.heartbeat.abort();
        let _ = (&mut self.heartbeat).await;
        let clear_res = registry::clear_pending_snapshot(self.session.lease()).await;
        let release_res = registry::release(self.session.lease()).await;
        clear_res.and(release_res)
    }

    /// Only call in response to an explicit authorized logout request.
    pub async fn logout(mut self) -> laravel::Result<()> {
        self.check_ownership().await?;
        if let Err(error) = super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id()).await {
            self.shutdown().await?;
            return Err(error);
        }
        if !matches!(self.challenge, Challenge::Verified(_)) {
            return Err(SessionError::Identity.into());
        }
        if let Err(error) = tokio::time::timeout(RPC_DEADLINE, self.client.sign_out())
            .await
            .map_err(|_| SessionError::Remote)?
        {
            let error = self.restore_failure(error).await;
            self.shutdown().await?;
            return Err(error);
        }
        self.stop().await?;
        self.heartbeat.abort();
        let _ = (&mut self.heartbeat).await;
        registry::invalidate(self.session.lease()).await
    }

    pub async fn list_dialogs(
        &self,
        limit: usize,
        offset: usize,
        kind_filter: Option<&str>,
        query: Option<&str>,
        exact: bool,
    ) -> Result<DialogListPage, DiscoveryError> {
        self.ensure_verified_for_discovery().await?;
        let self_account_id = match self.challenge {
            Challenge::Verified(account) => account,
            _ => return Err(DiscoveryError::Unauthorized),
        };
        let normalized_limit = limit.clamp(1, 200);
        let filter = kind_filter.map(str::trim).filter(|v| !v.is_empty());
        let search = query.map(str::trim).filter(|v| !v.is_empty());
        if exact {
            let mut data = Vec::new();
            if let Some(handle) = search.and_then(extract_lookup_username)
                && let Some((dialog, _)) = self.resolve_username_tl(&handle, self_account_id).await?
                && filter.is_none_or(|target| target == dialog.peer_kind)
            {
                data.push(dialog);
            }
            return Ok(DialogListPage {
                total: data.len(),
                data: data.into_iter().skip(offset).collect(),
                offset,
                limit: normalized_limit,
                has_more: false,
            });
        }
        let needles_owned = search.map(|raw| {
            let lower = raw.to_lowercase();
            let stripped = strip_handle_prefixes(&lower).to_string();
            (lower, stripped)
        });
        let needles = needles_owned
            .as_ref()
            .map(|(lower, stripped)| (lower.as_str(), stripped.as_str()));

        let scan_limit = if search.is_some() { 2_500usize } else { 5_000usize };
        let target_matches = offset
            .saturating_add(normalized_limit)
            .saturating_add(1)
            .min(scan_limit);

        let mut matched: Vec<DiscoveredDialog> = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_peers = std::collections::HashSet::new();

        if let Some(raw_q) = search {
            if let Some(handle) = extract_lookup_username(raw_q)
                && let Ok(Some((dialog, _peer_ref))) = self.resolve_username_tl(&handle, self_account_id).await
                && filter.is_none_or(|target| target == dialog.peer_kind)
                && seen_ids.insert(dialog.external_chat_id.clone())
            {
                matched.push(dialog);
            }

            self.append_admined_public_channels(self_account_id, filter, needles, &mut seen_ids, &mut matched)
                .await;
        }

        let scan_query = DialogScanQuery {
            self_account_id,
            kind_filter: filter,
            needles,
            target_matches,
            scan_limit,
            deadline: tokio::time::Instant::now() + DIALOG_SCAN_BUDGET,
        };
        let mut scanned_total = 0usize;
        let mut hit_cap = false;
        for folder_id in [0i32, 1i32] {
            if matched.len() >= target_matches
                || scanned_total >= scan_limit
                || tokio::time::Instant::now() >= scan_query.deadline
            {
                hit_cap = true;
                break;
            }
            let outcome = self
                .scan_dialog_folder(
                    folder_id,
                    &scan_query,
                    &mut scanned_total,
                    &mut seen_peers,
                    &mut seen_ids,
                    &mut matched,
                )
                .await?;
            if outcome == FolderScanOutcome::ReachedCap {
                hit_cap = true;
                break;
            }
        }

        if search.is_none() && matched.len() < target_matches {
            self.append_admined_public_channels(self_account_id, filter, None, &mut seen_ids, &mut matched)
                .await;
        }

        if let Some(raw_q) = search
            && !hit_cap
        {
            self.append_contacts_search_matches(raw_q, self_account_id, filter, &mut seen_ids, &mut matched)
                .await;
            if filter.is_none() || filter == Some("channel") {
                self.append_contacts_search_matches_with_flags(
                    raw_q,
                    self_account_id,
                    filter,
                    true,
                    &mut seen_ids,
                    &mut matched,
                )
                .await;
            }
        }

        let total = matched.len();
        let has_more = hit_cap || total > offset.saturating_add(normalized_limit);
        let slice = matched.into_iter().skip(offset).take(normalized_limit).collect();

        Ok(DialogListPage {
            data: slice,
            total,
            offset,
            limit: normalized_limit,
            has_more,
        })
    }

    async fn scan_dialog_folder(
        &self,
        folder_id: i32,
        query: &DialogScanQuery<'_>,
        scanned_total: &mut usize,
        seen_peers: &mut std::collections::HashSet<(u8, i64)>,
        seen_ids: &mut std::collections::HashSet<String>,
        matched: &mut Vec<DiscoveredDialog>,
    ) -> Result<FolderScanOutcome, DiscoveryError> {
        let mut req = tl::functions::messages::GetDialogs {
            exclude_pinned: false,
            folder_id: Some(folder_id),
            offset_date: 0,
            offset_id: 0,
            offset_peer: tl::enums::InputPeer::Empty,
            limit: FOLDER_SCAN_RPC_LIMIT,
            hash: 0,
        };
        let mut prev_cursor: Option<(i32, i32, (u8, i64))> = None;

        loop {
            if *scanned_total >= query.scan_limit || tokio::time::Instant::now() >= query.deadline {
                return Ok(FolderScanOutcome::ReachedCap);
            }
            let remaining = query.deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Ok(FolderScanOutcome::ReachedCap);
            }
            let rpc_wait = RPC_DEADLINE.min(remaining);
            let response = match tokio::time::timeout(rpc_wait, self.client.invoke(&req)).await {
                Ok(res) => self.discovery_result(res).await?,
                Err(_) => {
                    if *scanned_total > 0 || !matched.is_empty() {
                        return Ok(FolderScanOutcome::ReachedCap);
                    }
                    return Err(DiscoveryError::Unavailable("Telegram dialog scan timed out.".into()));
                }
            };

            let (dialogs, messages, chats, users, is_final) = match response {
                tl::enums::messages::Dialogs::Dialogs(d) => (d.dialogs, d.messages, d.chats, d.users, true),
                tl::enums::messages::Dialogs::Slice(d) => {
                    let empty = d.dialogs.is_empty();
                    (d.dialogs, d.messages, d.chats, d.users, empty)
                }
                tl::enums::messages::Dialogs::NotModified(_) => return Ok(FolderScanOutcome::Completed),
            };

            self.cache_tl_peers(&users, &chats, query.self_account_id).await;

            let users_by_id: std::collections::HashMap<i64, &tl::enums::User> =
                users.iter().map(|u| (tl_user_raw_id(u), u)).collect();
            let chats_by_id: std::collections::HashMap<i64, &tl::enums::Chat> =
                chats.iter().map(|c| (c.id(), c)).collect();
            let mut hit_target_mid_chunk = false;

            for entry in &dialogs {
                let tl::enums::Dialog::Dialog(raw) = entry else {
                    continue;
                };
                if !seen_peers.insert(tl_peer_key(&raw.peer)) {
                    continue;
                }
                *scanned_total += 1;

                if let Some((dialog, usernames)) =
                    dialog_from_raw_tl(raw, &users_by_id, &chats_by_id, query.self_account_id)
                    && query.kind_filter.is_none_or(|target| target == dialog.peer_kind)
                    && query.needles.is_none_or(|(needle, needle_no_at)| {
                        dialog_matches_query(
                            &dialog.title,
                            &usernames,
                            &dialog.external_chat_id,
                            needle,
                            needle_no_at,
                        )
                    })
                    && seen_ids.insert(dialog.external_chat_id.clone())
                {
                    matched.push(dialog);
                    if matched.len() >= query.target_matches {
                        hit_target_mid_chunk = true;
                        break;
                    }
                }
                if *scanned_total >= query.scan_limit {
                    return Ok(FolderScanOutcome::ReachedCap);
                }
            }

            if hit_target_mid_chunk {
                return Ok(FolderScanOutcome::ReachedCap);
            }
            if is_final {
                return Ok(FolderScanOutcome::Completed);
            }
            let Some((next_date, next_id, next_pkey, next_peer)) =
                advance_get_dialogs_cursor(&dialogs, &messages, &users_by_id, &chats_by_id, req.exclude_pinned)
            else {
                return Ok(FolderScanOutcome::Completed);
            };
            let cursor_key = (next_date, next_id, next_pkey);
            if Some(cursor_key) == prev_cursor {
                return Ok(FolderScanOutcome::Completed);
            }
            prev_cursor = Some(cursor_key);
            req.exclude_pinned = true;
            req.offset_date = next_date;
            req.offset_id = next_id;
            req.offset_peer = next_peer;
        }
    }

    async fn resolve_username_tl(
        &self,
        handle: &str,
        self_account_id: i64,
    ) -> Result<
        Option<(
            DiscoveredDialog,
            Option<(grammers_session::types::PeerRef, String, String)>,
        )>,
        DiscoveryError,
    > {
        let req = tl::functions::contacts::ResolveUsername {
            username: handle.to_string(),
            referer: None,
        };
        let resolved = match tokio::time::timeout(RPC_DEADLINE, self.client.invoke(&req)).await {
            Ok(Ok(tl::enums::contacts::ResolvedPeer::Peer(peer))) => peer,
            Ok(Err(InvocationError::Rpc(rpc)))
                if matches!(rpc.name.as_str(), "USERNAME_NOT_OCCUPIED" | "USERNAME_INVALID") =>
            {
                return Ok(None);
            }
            Ok(Err(error)) => return self.discovery_result(Err(error)).await,
            Err(_) => {
                return Err(DiscoveryError::Unavailable(
                    "Telegram username lookup timed out.".into(),
                ));
            }
        };
        self.cache_tl_peers(&resolved.users, &resolved.chats, self_account_id)
            .await;

        let target_key = tl_peer_key(&resolved.peer);
        Ok(match target_key.0 {
            2 => resolved.chats.iter().find_map(|chat| match chat {
                tl::enums::Chat::Channel(ch) if ch.id == target_key.1 => {
                    let (dialog, _usernames) = discovered_from_tl_channel(ch, 0);
                    let peer_ref = peer_ref_from_tl_channel(ch)
                        .map(|r| (r, ch.title.clone(), tl_channel_kind_name(ch).to_string()));
                    Some((dialog, peer_ref))
                }
                _ => None,
            }),
            1 => resolved.chats.iter().find_map(|chat| match chat {
                tl::enums::Chat::Chat(c) if c.id == target_key.1 && !c.deactivated => {
                    let (dialog, _usernames) = discovered_from_tl_basic_chat(c, 0);
                    let peer_ref = peer_ref_from_tl_basic_chat(c).map(|r| (r, c.title.clone(), "chat".to_string()));
                    Some((dialog, peer_ref))
                }
                _ => None,
            }),
            0 => resolved.users.iter().find_map(|user| match user {
                tl::enums::User::User(u) if u.id == target_key.1 => {
                    let (dialog, _usernames) = discovered_from_tl_user(u, self_account_id, 0);
                    let peer_ref =
                        peer_ref_from_tl_user(u).map(|r| (r, dialog.title.clone(), dialog.peer_kind.clone()));
                    Some((dialog, peer_ref))
                }
                _ => None,
            }),
            _ => None,
        })
    }

    async fn append_admined_public_channels(
        &self,
        self_account_id: i64,
        kind_filter: Option<&str>,
        needles: Option<(&str, &str)>,
        seen_ids: &mut std::collections::HashSet<String>,
        matched: &mut Vec<DiscoveredDialog>,
    ) {
        if kind_filter.is_some_and(|k| k != "channel" && k != "chat") {
            return;
        }
        let req = tl::functions::channels::GetAdminedPublicChannels {
            by_location: false,
            check_limit: false,
            for_personal: false,
            for_community_peer: false,
        };
        let Ok(res) = self
            .discovery_rpc(self.client.invoke(&req), "Telegram channel search timed out.")
            .await
        else {
            return;
        };
        let chats = res.chats();
        self.cache_tl_peers(&[], &chats, self_account_id).await;
        for chat in &chats {
            let Some((dialog, usernames)) = discovered_from_tl_chat(chat, 0) else {
                continue;
            };
            if kind_filter.is_some_and(|target| target != dialog.peer_kind) {
                continue;
            }
            if needles.is_some_and(|(needle, needle_no_at)| {
                !dialog_matches_query(
                    &dialog.title,
                    &usernames,
                    &dialog.external_chat_id,
                    needle,
                    needle_no_at,
                )
            }) {
                continue;
            }
            if seen_ids.insert(dialog.external_chat_id.clone()) {
                matched.push(dialog);
            }
        }
    }

    async fn append_contacts_search_matches(
        &self,
        raw_q: &str,
        self_account_id: i64,
        kind_filter: Option<&str>,
        seen_ids: &mut std::collections::HashSet<String>,
        matched: &mut Vec<DiscoveredDialog>,
    ) {
        self.append_contacts_search_matches_with_flags(raw_q, self_account_id, kind_filter, false, seen_ids, matched)
            .await;
    }

    async fn append_contacts_search_matches_with_flags(
        &self,
        raw_q: &str,
        self_account_id: i64,
        kind_filter: Option<&str>,
        broadcasts: bool,
        seen_ids: &mut std::collections::HashSet<String>,
        matched: &mut Vec<DiscoveredDialog>,
    ) {
        let rpc_q = strip_handle_prefixes(raw_q.trim());
        let req = tl::functions::contacts::Search {
            broadcasts,
            bots: false,
            q: if rpc_q.is_empty() { raw_q.trim() } else { rpc_q }.to_string(),
            limit: 50,
        };
        let Ok(tl::enums::contacts::Found::Found(found)) = self
            .discovery_rpc(self.client.invoke(&req), "Telegram contact search timed out.")
            .await
        else {
            return;
        };
        self.cache_tl_peers(&found.users, &found.chats, self_account_id).await;

        for chat in &found.chats {
            let Some((dialog, _usernames)) = discovered_from_tl_chat(chat, 0) else {
                continue;
            };
            if kind_filter.is_some_and(|target| target != dialog.peer_kind) {
                continue;
            }
            if seen_ids.insert(dialog.external_chat_id.clone()) {
                matched.push(dialog);
            }
        }

        for user in &found.users {
            let tl::enums::User::User(u) = user else {
                continue;
            };
            let (dialog, _usernames) = discovered_from_tl_user(u, self_account_id, 0);
            if kind_filter.is_some_and(|target| target != dialog.peer_kind) {
                continue;
            }
            if seen_ids.insert(dialog.external_chat_id.clone()) {
                matched.push(dialog);
            }
        }
    }

    async fn cache_tl_peers(&self, users: &[tl::enums::User], chats: &[tl::enums::Chat], self_account_id: i64) {
        let mut infos = Vec::with_capacity(users.len() + chats.len());
        for user in users {
            if let Some(info) = peer_info_from_tl_user(user, self_account_id) {
                infos.push(info);
            }
        }
        for chat in chats {
            if let Some(info) = peer_info_from_tl_chat(chat) {
                infos.push(info);
            }
        }
        if !infos.is_empty()
            && let Err(err) = grammers_client::session::Session::cache_peers(self.session.as_ref(), infos).await
        {
            tracing::debug!(
                detail = %super::privacy::redact_log_text(&err.to_string()),
                "Failed to cache discovered Telegram peers"
            );
        }
    }

    pub async fn list_messages(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        limit: usize,
        offset_id: Option<i32>,
        media_filter: Option<&str>,
    ) -> Result<ScannedMessagesPage, DiscoveryError> {
        self.ensure_verified_for_discovery().await?;
        #[cfg(test)]
        if let Some((page, _)) = &self.music_fixture {
            assert_eq!(media_filter, Some("audio"));
            return Ok(page.clone());
        }
        let (peer_ref, chat_title, canonical_peer_kind) =
            self.resolve_discovery_peer(peer_kind, external_chat_id).await?;
        let normalized_limit = limit.clamp(1, 100);
        let filter = match media_filter.map(str::trim).filter(|v| !v.is_empty()) {
            Some("audio") => Some(tl::enums::MessagesFilter::InputMessagesFilterMusic),
            Some("document") => Some(tl::enums::MessagesFilter::InputMessagesFilterDocument),
            Some("video") => Some(tl::enums::MessagesFilter::InputMessagesFilterVideo),
            Some("photo") => Some(tl::enums::MessagesFilter::InputMessagesFilterPhotos),
            _ => None,
        };

        let mut messages = Vec::new();
        let fetch_target = normalized_limit.saturating_add(1);

        if let Some(msg_filter) = filter {
            let mut iter = self
                .client
                .search_messages(peer_ref)
                .filter(msg_filter)
                .limit(fetch_target);
            if let Some(oid) = offset_id.filter(|v| *v > 0) {
                iter = iter.offset_id(oid);
            }
            while messages.len() < fetch_target {
                let next_msg = self
                    .discovery_rpc(iter.next(), "Telegram message search timed out.")
                    .await?;
                let Some(msg) = next_msg else {
                    break;
                };
                messages.push(extract_raw_message(
                    &msg,
                    &canonical_peer_kind,
                    external_chat_id,
                    &chat_title,
                ));
            }
        } else {
            let mut iter = self.client.iter_messages(peer_ref);
            if let Some(oid) = offset_id.filter(|v| *v > 0) {
                iter = iter.offset_id(oid);
            }
            while messages.len() < fetch_target {
                let next_msg = self
                    .discovery_rpc(iter.next(), "Telegram history read timed out.")
                    .await?;
                let Some(msg) = next_msg else {
                    break;
                };
                messages.push(extract_raw_message(
                    &msg,
                    &canonical_peer_kind,
                    external_chat_id,
                    &chat_title,
                ));
            }
        }

        let has_more = messages.len() > normalized_limit;
        let next_offset_id = if has_more {
            messages.truncate(normalized_limit);
            messages.last().map(|m| m.message_id)
        } else {
            None
        };

        Ok(ScannedMessagesPage {
            chat_title,
            messages,
            next_offset_id,
            has_more,
        })
    }

    pub async fn refresh_document_reference(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
        message_id: i32,
        expected_document_id: i64,
    ) -> Result<RefreshedDocumentRef, DiscoveryError> {
        self.ensure_verified_for_discovery().await?;
        if message_id <= 0 || expected_document_id <= 0 {
            return Err(DiscoveryError::InvalidFileReference);
        }
        let (peer_ref, _, _) = self.resolve_discovery_peer(peer_kind, external_chat_id).await?;
        let fetched = self
            .discovery_rpc(
                self.client.get_messages_by_id(peer_ref, &[message_id]),
                "Telegram message refresh timed out.",
            )
            .await?;

        let Some(Some(msg)) = fetched.into_iter().next() else {
            return Err(DiscoveryError::NotFound);
        };
        let Some(Media::Document(doc)) = msg.media() else {
            return Err(DiscoveryError::InvalidFileReference);
        };
        let Some(tl::enums::Document::Document(raw_doc)) = doc.raw.document.as_ref() else {
            return Err(DiscoveryError::InvalidFileReference);
        };
        if raw_doc.id != expected_document_id || raw_doc.file_reference.is_empty() {
            return Err(DiscoveryError::InvalidFileReference);
        }
        Ok(RefreshedDocumentRef {
            document_id: raw_doc.id,
            access_hash: raw_doc.access_hash,
            dc_id: raw_doc.dc_id,
            file_reference: raw_doc.file_reference.clone(),
        })
    }

    pub async fn read_document_chunk(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
    ) -> Result<Vec<u8>, DiscoveryError> {
        self.read_document_chunk_until(locator, offset, limit, std::future::pending())
            .await
    }

    pub(super) async fn read_document_chunk_until(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
        disconnected: impl std::future::Future<Output = ()>,
    ) -> Result<Vec<u8>, DiscoveryError> {
        // Drain the DB admission checks even when a range is cancelled mid-query.
        self.ensure_verified_for_discovery().await?;
        tokio::select! {
            biased;
            _ = disconnected => Err(DiscoveryError::Unavailable("Playback stopped.".into())),
            data = self.read_verified_document_chunk(locator, offset, limit) => data,
        }
    }

    async fn read_verified_document_chunk(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
    ) -> Result<Vec<u8>, DiscoveryError> {
        if !self.proxied && !self.allow_direct {
            return Err(DiscoveryError::Unauthorized);
        }
        #[cfg(test)]
        if let Some((_, refill)) = &self.music_fixture {
            if offset > 0 {
                refill.notified().await;
            }
            return Ok(vec![if offset == 0 { 1 } else { 2 }; limit as usize]);
        }
        let home_dc = self.forwarding_dc().map_err(|_| DiscoveryError::Unauthorized)?;
        let mut current_dc = if is_valid_media_dc(locator.dc_id) {
            locator.dc_id
        } else {
            home_dc
        };
        if !is_valid_media_dc(current_dc) {
            return Err(DiscoveryError::Unavailable(
                "Invalid secondary media DC identifier.".into(),
            ));
        }
        let location = tl::enums::InputFileLocation::InputDocumentFileLocation(tl::types::InputDocumentFileLocation {
            id: locator.document_id,
            access_hash: locator.access_hash,
            file_reference: locator.file_reference.clone(),
            thumb_size: String::new(),
        });
        let request = tl::functions::upload::GetFile {
            precise: true,
            cdn_supported: false,
            location,
            offset,
            limit,
        };
        let mut migrated = false;
        let mut exported_dc: Option<i32> = None;
        let result = loop {
            let attempt = tokio::time::timeout(RPC_DEADLINE, self.client.invoke_in_dc(current_dc, &request))
                .await
                .map_err(|_| DiscoveryError::Unavailable("Telegram file read timed out.".into()))?;
            match attempt {
                Ok(file) => break file,
                Err(err) => {
                    if let Some(target_dc) = parse_file_migrate_dc(&err).filter(|&target| target != current_dc)
                        && !migrated
                    {
                        // Fail closed before retrying against a migrated secondary media DC:
                        // keep using the same proxied SenderPool (or explicit direct route).
                        if !self.proxied && !self.allow_direct {
                            return Err(DiscoveryError::Unauthorized);
                        }
                        current_dc = target_dc;
                        migrated = true;
                        continue;
                    }
                    if is_auth_key_unregistered(&err) && current_dc != home_dc && exported_dc != Some(current_dc) {
                        self.authorize_secondary_media_dc(home_dc, current_dc).await?;
                        exported_dc = Some(current_dc);
                        continue;
                    }
                    if current_dc != home_dc {
                        return self.secondary_dc_discovery_result(Err(err)).await;
                    }
                    return self.discovery_result(Err(err)).await;
                }
            }
        };

        match result {
            tl::enums::upload::File::File(file) => Ok(file.bytes),
            tl::enums::upload::File::CdnRedirect(_) => Err(DiscoveryError::Unavailable(
                "Telegram CDN redirect is not enabled for streaming.".into(),
            )),
        }
    }

    pub async fn create_storage_destination(
        &self,
        destination_kind: &str,
        title: &str,
        about: &str,
    ) -> Result<CreatedRemoteDestination, DiscoveryError> {
        use grammers_session::types::{ChannelKind, PeerAuth, PeerInfo};

        self.ensure_verified_for_discovery().await?;
        if self.session.lease().kind() != ConnectionKind::Personal {
            return Err(DiscoveryError::Unauthorized);
        }
        let (broadcast, megagroup) = match destination_kind {
            "channel" => (true, false),
            "group" => (false, true),
            _ => return Err(DiscoveryError::Unavailable("Invalid destination kind.".into())),
        };
        let request = tl::functions::channels::CreateChannel {
            broadcast,
            megagroup,
            for_import: false,
            forum: false,
            title: title.to_owned(),
            about: about.to_owned(),
            geo_point: None,
            address: None,
            ttl_period: None,
        };
        let updates = self
            .discovery_rpc(self.client.invoke(&request), "Telegram channel creation timed out.")
            .await?;

        let (chat_id, bare_id, access_hash, created_title) = extract_created_channel(updates, broadcast)?;
        let peer_info = PeerInfo::Channel {
            id: bare_id,
            auth: access_hash.map(PeerAuth::from_hash),
            kind: Some(if broadcast {
                ChannelKind::Broadcast
            } else {
                ChannelKind::Megagroup
            }),
        };
        if let Err(err) = grammers_client::session::Session::cache_peer(self.session.as_ref(), peer_info).await {
            tracing::warn!(
                bare_id,
                detail = %super::privacy::redact_log_text(&err.to_string()),
                "Failed to cache newly created Telegram destination peer"
            );
        }

        Ok(CreatedRemoteDestination {
            destination_kind: destination_kind.to_owned(),
            chat_id,
            bare_id,
            title: created_title,
        })
    }

    async fn discovery_rpc<T>(
        &self,
        call: impl std::future::Future<Output = Result<T, InvocationError>>,
        timeout_message: &'static str,
    ) -> Result<T, DiscoveryError> {
        let result = tokio::time::timeout(RPC_DEADLINE, call)
            .await
            .map_err(|_| DiscoveryError::Unavailable(timeout_message.into()))?;
        self.discovery_result(result).await
    }

    async fn discovery_result<T>(&self, result: Result<T, InvocationError>) -> Result<T, DiscoveryError> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                if self.proxied && super::proxy::before_dispatch(&error) {
                    return Err(DiscoveryError::ProxyUnavailable);
                }
                let mapped = map_invocation_error(&error);
                // A provider block observed by any reader also applies to uploads
                // and other readers of this sender. Keep file redirects local.
                if matches!(mapped, DiscoveryError::FloodWait(_) | DiscoveryError::Unauthorized) {
                    let _ = self.restore_failure(error).await;
                }
                Err(mapped)
            }
        }
    }

    async fn secondary_dc_discovery_result<T>(&self, result: Result<T, InvocationError>) -> Result<T, DiscoveryError> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                if self.proxied && super::proxy::before_dispatch(&error) {
                    return Err(DiscoveryError::ProxyUnavailable);
                }
                let mapped = map_secondary_dc_invocation_error(&error);
                // Only FloodWait from a secondary media DC applies to the home-DC session;
                // never let secondary DC auth/invalid-session errors wipe the primary key.
                if matches!(mapped, DiscoveryError::FloodWait(_)) {
                    let _ = self.restore_failure(error).await;
                }
                Err(mapped)
            }
        }
    }

    async fn authorize_secondary_media_dc(&self, home_dc: i32, target_dc: i32) -> Result<(), DiscoveryError> {
        if target_dc == home_dc || !is_valid_media_dc(target_dc) {
            return Ok(());
        }
        if !self.proxied && !self.allow_direct {
            return Err(DiscoveryError::Unauthorized);
        }
        let mut times = self.secondary_dc_auth_times.lock().await;
        if times
            .get(&target_dc)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return Ok(());
        }
        let tl::enums::auth::ExportedAuthorization::Authorization(exported) = self
            .discovery_rpc(
                self.client
                    .invoke_in_dc(home_dc, &tl::functions::auth::ExportAuthorization { dc_id: target_dc }),
                "Telegram secondary media DC authorization export timed out.",
            )
            .await?;
        let imported = tokio::time::timeout(
            RPC_DEADLINE,
            self.client.invoke_in_dc(
                target_dc,
                &tl::functions::auth::ImportAuthorization {
                    id: exported.id,
                    bytes: exported.bytes,
                },
            ),
        )
        .await
        .map_err(|_| {
            DiscoveryError::Unavailable("Telegram secondary media DC authorization import timed out.".into())
        })?;
        self.secondary_dc_discovery_result(imported).await?;
        times.insert(target_dc, tokio::time::Instant::now());
        Ok(())
    }

    async fn ensure_verified_for_discovery(&self) -> Result<(), DiscoveryError> {
        self.check_shared_ownership()
            .await
            .map_err(|_| DiscoveryError::Unauthorized)?;
        super::rpc::ensure_ready(self.session.lease().user_id(), self.session.lease().id())
            .await
            .map_err(|err| match err.downcast_ref::<super::publication::RemoteReadError>() {
                Some(super::publication::RemoteReadError::RateLimited(seconds)) => DiscoveryError::FloodWait(*seconds),
                _ => DiscoveryError::Unauthorized,
            })?;
        if !matches!(self.challenge, Challenge::Verified(_)) {
            return Err(DiscoveryError::Unauthorized);
        }
        Ok(())
    }

    async fn resolve_discovery_peer(
        &self,
        peer_kind: &str,
        external_chat_id: &str,
    ) -> Result<(grammers_session::types::PeerRef, String, String), DiscoveryError> {
        use grammers_session::types::{ChannelKind, PeerAuth, PeerInfo, PeerRef};

        if peer_kind == "saved_messages" || external_chat_id.eq_ignore_ascii_case("self") {
            let me = self
                .discovery_rpc(self.client.get_me(), "Telegram get_me timed out.")
                .await?;
            let peer = Peer::User(me);
            let peer_ref = peer
                .to_ref()
                .await
                .map_err(|_| DiscoveryError::Unauthorized)?
                .ok_or(DiscoveryError::Unauthorized)?;
            return Ok((peer_ref, "Saved Messages".to_string(), "saved_messages".to_string()));
        }

        let trimmed = external_chat_id.trim();
        let self_account_id = match self.challenge {
            Challenge::Verified(id) => id,
            _ => 0,
        };
        if let Some(handle) = extract_lookup_username(trimmed) {
            if let Some((_, Some(resolved))) = self.resolve_username_tl(&handle, self_account_id).await? {
                return Ok(resolved);
            }
            return Err(DiscoveryError::NotFound);
        }

        if let Some(peer_id) = parse_bot_api_peer_id(trimmed, peer_kind)
            && let Ok(Some(info)) = grammers_client::session::Session::peer(self.session.as_ref(), peer_id).await
        {
            match info {
                PeerInfo::Channel {
                    auth: Some(auth), kind, ..
                } => {
                    let canonical = match kind {
                        Some(ChannelKind::Broadcast | ChannelKind::Community) => "channel",
                        Some(ChannelKind::Megagroup | ChannelKind::Gigagroup) => "chat",
                        None => {
                            if peer_kind == "chat" {
                                "chat"
                            } else {
                                "channel"
                            }
                        }
                    };
                    return Ok((
                        PeerRef { id: peer_id, auth },
                        trimmed.to_string(),
                        canonical.to_string(),
                    ));
                }
                PeerInfo::Chat { .. } => {
                    return Ok((
                        PeerRef {
                            id: peer_id,
                            auth: PeerAuth::default(),
                        },
                        trimmed.to_string(),
                        "chat".to_string(),
                    ));
                }
                PeerInfo::User {
                    id,
                    auth: Some(auth),
                    is_self,
                    ..
                } => {
                    let canonical = if is_self == Some(true) || id == self_account_id {
                        "saved_messages"
                    } else {
                        "user"
                    };
                    return Ok((
                        PeerRef { id: peer_id, auth },
                        trimmed.to_string(),
                        canonical.to_string(),
                    ));
                }
                _ => {}
            }
        }

        let numeric = trimmed.parse::<i64>().ok();
        let target_bare = numeric.map(bare_id_from_bot_api);

        let admined_req = tl::functions::channels::GetAdminedPublicChannels {
            by_location: false,
            check_limit: false,
            for_personal: false,
            for_community_peer: false,
        };
        if let Ok(Ok(res)) = tokio::time::timeout(RPC_DEADLINE, self.client.invoke(&admined_req)).await {
            let chats = res.chats();
            self.cache_tl_peers(&[], &chats, self_account_id).await;
            for chat in &chats {
                if let Some(found) = match_tl_chat_for_peer_ref(chat, numeric, target_bare, trimmed) {
                    return Ok(found);
                }
            }
        }

        let deadline = tokio::time::Instant::now() + DIALOG_SCAN_BUDGET;
        let mut seen_peers = std::collections::HashSet::new();
        let mut scanned_total = 0usize;
        for folder_id in [0i32, 1i32] {
            let mut req = tl::functions::messages::GetDialogs {
                exclude_pinned: false,
                folder_id: Some(folder_id),
                offset_date: 0,
                offset_id: 0,
                offset_peer: tl::enums::InputPeer::Empty,
                limit: FOLDER_SCAN_RPC_LIMIT,
                hash: 0,
            };
            let mut prev_cursor: Option<(i32, i32, (u8, i64))> = None;
            loop {
                if scanned_total >= 3_000 || tokio::time::Instant::now() >= deadline {
                    break;
                }
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                let response = match tokio::time::timeout(RPC_DEADLINE.min(remaining), self.client.invoke(&req)).await {
                    Ok(res) => self.discovery_result(res).await?,
                    Err(_) => break,
                };
                let (dialogs, messages, chats, users, is_final) = match response {
                    tl::enums::messages::Dialogs::Dialogs(d) => (d.dialogs, d.messages, d.chats, d.users, true),
                    tl::enums::messages::Dialogs::Slice(d) => {
                        let empty = d.dialogs.is_empty();
                        (d.dialogs, d.messages, d.chats, d.users, empty)
                    }
                    tl::enums::messages::Dialogs::NotModified(_) => break,
                };
                self.cache_tl_peers(&users, &chats, self_account_id).await;

                for chat in &chats {
                    if let Some(found) = match_tl_chat_for_peer_ref(chat, numeric, target_bare, trimmed) {
                        return Ok(found);
                    }
                }
                for user in &users {
                    if let Some(found) =
                        match_tl_user_for_peer_ref(user, self_account_id, numeric, target_bare, trimmed)
                    {
                        return Ok(found);
                    }
                }

                let users_by_id: std::collections::HashMap<i64, &tl::enums::User> =
                    users.iter().map(|u| (tl_user_raw_id(u), u)).collect();
                let chats_by_id: std::collections::HashMap<i64, &tl::enums::Chat> =
                    chats.iter().map(|c| (c.id(), c)).collect();
                for entry in &dialogs {
                    if let tl::enums::Dialog::Dialog(raw) = entry
                        && seen_peers.insert(tl_peer_key(&raw.peer))
                    {
                        scanned_total += 1;
                    }
                }
                if is_final {
                    break;
                }
                let Some((next_date, next_id, next_pkey, next_peer)) =
                    advance_get_dialogs_cursor(&dialogs, &messages, &users_by_id, &chats_by_id, req.exclude_pinned)
                else {
                    break;
                };
                let cursor_key = (next_date, next_id, next_pkey);
                if Some(cursor_key) == prev_cursor {
                    break;
                }
                prev_cursor = Some(cursor_key);
                req.exclude_pinned = true;
                req.offset_date = next_date;
                req.offset_id = next_id;
                req.offset_peer = next_peer;
            }
        }

        Err(DiscoveryError::NotFound)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FolderScanOutcome {
    Completed,
    ReachedCap,
}

struct DialogScanQuery<'a> {
    self_account_id: i64,
    kind_filter: Option<&'a str>,
    needles: Option<(&'a str, &'a str)>,
    target_matches: usize,
    scan_limit: usize,
    deadline: tokio::time::Instant,
}

fn strip_handle_prefixes(raw: &str) -> &str {
    let trimmed = raw.trim().trim_end_matches('/');
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let without_domain = without_scheme
        .strip_prefix("t.me/")
        .or_else(|| without_scheme.strip_prefix("telegram.me/"))
        .unwrap_or(without_scheme);
    without_domain.trim_start_matches('@')
}

fn extract_lookup_username(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_explicit_prefix = trimmed.starts_with('@')
        || lower.starts_with("https://t.me/")
        || lower.starts_with("http://t.me/")
        || lower.starts_with("t.me/")
        || lower.starts_with("telegram.me/")
        || lower.starts_with("https://telegram.me/")
        || lower.starts_with("http://telegram.me/");
    let candidate = strip_handle_prefixes(trimmed);
    if candidate.len() < 3 || candidate.len() > 32 {
        return None;
    }
    if candidate.starts_with('_') || candidate.ends_with('_') {
        return None;
    }
    if !candidate.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    if !candidate.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if !has_explicit_prefix && trimmed.contains(' ') {
        return None;
    }
    Some(candidate.to_string())
}

fn collect_tl_usernames(primary: Option<&str>, extra: Option<&[tl::enums::Username]>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |raw: &str| {
        let trimmed = raw.trim().trim_start_matches('@');
        if !trimmed.is_empty()
            && !out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            out.push(trimmed.to_string());
        }
    };
    if let Some(p) = primary {
        push_unique(p);
    }
    if let Some(items) = extra {
        for item in items {
            if let tl::enums::Username::Username(u) = item
                && !u.expired
            {
                push_unique(&u.username);
            }
        }
    }
    out
}

fn dialog_matches_query(
    title: &str,
    usernames: &[String],
    external_chat_id: &str,
    needle: &str,
    needle_no_at: &str,
) -> bool {
    let normalized_handle = strip_handle_prefixes(needle_no_at);
    let title_lower = title.to_lowercase();
    if title_lower.contains(needle) || (!normalized_handle.is_empty() && title_lower.contains(normalized_handle)) {
        return true;
    }
    if !normalized_handle.is_empty()
        && usernames
            .iter()
            .any(|handle| handle.to_lowercase().contains(normalized_handle))
    {
        return true;
    }
    external_chat_id.contains(needle)
}

fn bare_id_from_bot_api(target: i64) -> i64 {
    grammers_session::types::PeerId::from_bot_api_dialog_id(target)
        .and_then(|pid| pid.bare_id())
        .unwrap_or_else(|| target.abs())
}

fn parse_bot_api_peer_id(external_chat_id: &str, peer_kind: &str) -> Option<grammers_session::types::PeerId> {
    use grammers_session::types::PeerId;
    let id = external_chat_id.trim().parse::<i64>().ok()?;
    if id > 0 {
        match peer_kind {
            "channel" => return PeerId::channel(id),
            "chat" => return PeerId::chat(id),
            _ => {}
        }
    }
    PeerId::from_bot_api_dialog_id(id)
}

fn tl_peer_key(peer: &tl::enums::Peer) -> (u8, i64) {
    match peer {
        tl::enums::Peer::User(u) => (0, u.user_id),
        tl::enums::Peer::Chat(c) => (1, c.chat_id),
        tl::enums::Peer::Channel(c) => (2, c.channel_id),
    }
}

fn tl_user_raw_id(user: &tl::enums::User) -> i64 {
    match user {
        tl::enums::User::Empty(u) => u.id,
        tl::enums::User::User(u) => u.id,
    }
}

fn build_input_peer(
    peer: &tl::enums::Peer,
    users_by_id: &std::collections::HashMap<i64, &tl::enums::User>,
    chats_by_id: &std::collections::HashMap<i64, &tl::enums::Chat>,
) -> Option<tl::enums::InputPeer> {
    match peer {
        tl::enums::Peer::User(u) => {
            if let Some(tl::enums::User::User(raw_u)) = users_by_id.get(&u.user_id)
                && let Some(hash) = raw_u.access_hash
            {
                return Some(tl::enums::InputPeer::User(tl::types::InputPeerUser {
                    user_id: u.user_id,
                    access_hash: hash,
                }));
            }
            None
        }
        tl::enums::Peer::Chat(c) => Some(tl::enums::InputPeer::Chat(tl::types::InputPeerChat {
            chat_id: c.chat_id,
        })),
        tl::enums::Peer::Channel(ch) => {
            if let Some(tl::enums::Chat::Channel(raw_ch)) = chats_by_id.get(&ch.channel_id)
                && let Some(hash) = raw_ch.access_hash
            {
                return Some(tl::enums::InputPeer::Channel(tl::types::InputPeerChannel {
                    channel_id: ch.channel_id,
                    access_hash: hash,
                }));
            }
            None
        }
    }
}

fn tl_channel_kind_name(ch: &tl::types::Channel) -> &'static str {
    if ch.megagroup || ch.gigagroup {
        "chat"
    } else {
        "channel"
    }
}

fn peer_info_from_tl_chat(chat: &tl::enums::Chat) -> Option<grammers_session::types::PeerInfo> {
    use grammers_session::types::{ChannelKind, PeerAuth, PeerInfo};
    match chat {
        tl::enums::Chat::Channel(ch) => Some(PeerInfo::Channel {
            id: ch.id,
            auth: (!ch.min).then_some(ch.access_hash).flatten().map(PeerAuth::from_hash),
            kind: Some(if ch.gigagroup {
                ChannelKind::Gigagroup
            } else if ch.broadcast {
                ChannelKind::Broadcast
            } else {
                ChannelKind::Megagroup
            }),
        }),
        tl::enums::Chat::Chat(c) if !c.deactivated => Some(PeerInfo::Chat { id: c.id }),
        _ => None,
    }
}

fn peer_info_from_tl_user(user: &tl::enums::User, self_account_id: i64) -> Option<grammers_session::types::PeerInfo> {
    use grammers_session::types::{PeerAuth, PeerInfo};
    match user {
        tl::enums::User::User(u) => Some(PeerInfo::User {
            id: u.id,
            auth: (!u.min).then_some(u.access_hash).flatten().map(PeerAuth::from_hash),
            bot: Some(u.bot),
            is_self: Some(u.is_self || u.id == self_account_id),
        }),
        tl::enums::User::Empty(_) => None,
    }
}

fn discovered_from_tl_channel(ch: &tl::types::Channel, unread_count: i32) -> (DiscoveredDialog, Vec<String>) {
    let usernames = collect_tl_usernames(ch.username.as_deref(), ch.usernames.as_deref());
    let primary_username = usernames.first().cloned();
    let dialog = DiscoveredDialog {
        is_bot: None,
        peer_kind: tl_channel_kind_name(ch).to_string(),
        external_chat_id: format!("-100{}", ch.id),
        title: if ch.title.trim().is_empty() {
            format!("-100{}", ch.id)
        } else {
            ch.title.clone()
        },
        username: primary_username,
        unread_count,
    };
    (dialog, usernames)
}

fn discovered_from_tl_basic_chat(c: &tl::types::Chat, unread_count: i32) -> (DiscoveredDialog, Vec<String>) {
    let dialog = DiscoveredDialog {
        is_bot: None,
        peer_kind: "chat".to_string(),
        external_chat_id: format!("-{}", c.id),
        title: if c.title.trim().is_empty() {
            format!("-{}", c.id)
        } else {
            c.title.clone()
        },
        username: None,
        unread_count,
    };
    (dialog, Vec::new())
}

fn discovered_from_tl_chat(chat: &tl::enums::Chat, unread_count: i32) -> Option<(DiscoveredDialog, Vec<String>)> {
    match chat {
        tl::enums::Chat::Channel(ch) => Some(discovered_from_tl_channel(ch, unread_count)),
        tl::enums::Chat::Chat(c) if !c.deactivated => Some(discovered_from_tl_basic_chat(c, unread_count)),
        _ => None,
    }
}

fn discovered_from_tl_user(
    u: &tl::types::User,
    self_account_id: i64,
    unread_count: i32,
) -> (DiscoveredDialog, Vec<String>) {
    let peer_kind = if u.is_self || u.id == self_account_id {
        "saved_messages"
    } else {
        "user"
    };
    let external_chat_id = u.id.to_string();
    let usernames = collect_tl_usernames(u.username.as_deref(), u.usernames.as_deref());
    let primary_username = usernames.first().cloned();
    let title = if peer_kind == "saved_messages" {
        "Saved Messages".to_string()
    } else {
        let full_name = [u.first_name.as_deref(), u.last_name.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !full_name.is_empty() {
            full_name
        } else if let Some(handle) = primary_username.as_deref() {
            handle.to_string()
        } else {
            external_chat_id.clone()
        }
    };
    let dialog = DiscoveredDialog {
        is_bot: (peer_kind == "user" && !u.deleted && !u.min && u.access_hash.is_some()).then_some(u.bot),
        peer_kind: peer_kind.to_string(),
        external_chat_id,
        title,
        username: primary_username,
        unread_count,
    };
    (dialog, usernames)
}

fn dialog_from_raw_tl(
    raw: &tl::types::Dialog,
    users_by_id: &std::collections::HashMap<i64, &tl::enums::User>,
    chats_by_id: &std::collections::HashMap<i64, &tl::enums::Chat>,
    self_account_id: i64,
) -> Option<(DiscoveredDialog, Vec<String>)> {
    match &raw.peer {
        tl::enums::Peer::User(u) => match users_by_id.get(&u.user_id) {
            Some(tl::enums::User::User(raw_u)) => {
                Some(discovered_from_tl_user(raw_u, self_account_id, raw.unread_count))
            }
            _ => None,
        },
        tl::enums::Peer::Chat(c) => match chats_by_id.get(&c.chat_id) {
            Some(chat) => discovered_from_tl_chat(chat, raw.unread_count),
            None => None,
        },
        tl::enums::Peer::Channel(ch) => match chats_by_id.get(&ch.channel_id) {
            Some(chat) => discovered_from_tl_chat(chat, raw.unread_count),
            None => None,
        },
    }
}

fn peer_ref_from_tl_channel(ch: &tl::types::Channel) -> Option<grammers_session::types::PeerRef> {
    use grammers_session::types::{PeerAuth, PeerId, PeerRef};
    let id = PeerId::channel(ch.id)?;
    let auth = PeerAuth::from_hash(ch.access_hash?);
    Some(PeerRef { id, auth })
}

fn peer_ref_from_tl_basic_chat(c: &tl::types::Chat) -> Option<grammers_session::types::PeerRef> {
    use grammers_session::types::{PeerAuth, PeerId, PeerRef};
    let id = PeerId::chat(c.id)?;
    Some(PeerRef {
        id,
        auth: PeerAuth::default(),
    })
}

fn peer_ref_from_tl_user(u: &tl::types::User) -> Option<grammers_session::types::PeerRef> {
    use grammers_session::types::{PeerAuth, PeerId, PeerRef};
    let id = PeerId::user(u.id)?;
    let auth = PeerAuth::from_hash(u.access_hash?);
    Some(PeerRef { id, auth })
}

fn match_tl_chat_for_peer_ref(
    chat: &tl::enums::Chat,
    numeric: Option<i64>,
    target_bare: Option<i64>,
    trimmed: &str,
) -> Option<(grammers_session::types::PeerRef, String, String)> {
    match chat {
        tl::enums::Chat::Channel(ch) => {
            let bot_id = -1_000_000_000_000i64.saturating_sub(ch.id);
            let usernames = collect_tl_usernames(ch.username.as_deref(), ch.usernames.as_deref());
            let matches = numeric.is_some_and(|t| t == bot_id || target_bare == Some(ch.id) || t == ch.id)
                || usernames.iter().any(|u| u.eq_ignore_ascii_case(trimmed));
            if matches {
                let peer_ref = peer_ref_from_tl_channel(ch)?;
                return Some((peer_ref, ch.title.clone(), tl_channel_kind_name(ch).to_string()));
            }
            None
        }
        tl::enums::Chat::Chat(c) if !c.deactivated => {
            let bot_id = -c.id;
            let matches = numeric.is_some_and(|t| t == bot_id || target_bare == Some(c.id) || t == c.id);
            if matches {
                let peer_ref = peer_ref_from_tl_basic_chat(c)?;
                return Some((peer_ref, c.title.clone(), "chat".to_string()));
            }
            None
        }
        _ => None,
    }
}

fn match_tl_user_for_peer_ref(
    user: &tl::enums::User,
    self_account_id: i64,
    numeric: Option<i64>,
    target_bare: Option<i64>,
    trimmed: &str,
) -> Option<(grammers_session::types::PeerRef, String, String)> {
    let tl::enums::User::User(u) = user else {
        return None;
    };
    let usernames = collect_tl_usernames(u.username.as_deref(), u.usernames.as_deref());
    let matches = numeric.is_some_and(|t| t == u.id || target_bare == Some(u.id))
        || usernames.iter().any(|handle| handle.eq_ignore_ascii_case(trimmed));
    if !matches {
        return None;
    }
    let peer_ref = peer_ref_from_tl_user(u)?;
    let (dialog, _) = discovered_from_tl_user(u, self_account_id, 0);
    Some((peer_ref, dialog.title, dialog.peer_kind))
}

fn advance_get_dialogs_cursor(
    dialogs: &[tl::enums::Dialog],
    messages: &[tl::enums::Message],
    users_by_id: &std::collections::HashMap<i64, &tl::enums::User>,
    chats_by_id: &std::collections::HashMap<i64, &tl::enums::Chat>,
    exclude_pinned: bool,
) -> Option<(i32, i32, (u8, i64), tl::enums::InputPeer)> {
    let mut msg_dates: std::collections::HashMap<(u8, i64, i32), i32> = std::collections::HashMap::new();
    let mut last_msg_date_for_peer: std::collections::HashMap<(u8, i64), i32> = std::collections::HashMap::new();
    for message in messages {
        match message {
            tl::enums::Message::Message(m) => {
                let pkey = tl_peer_key(&m.peer_id);
                msg_dates.insert((pkey.0, pkey.1, m.id), m.date);
                last_msg_date_for_peer.entry(pkey).or_insert(m.date);
            }
            tl::enums::Message::Service(m) => {
                let pkey = tl_peer_key(&m.peer_id);
                msg_dates.insert((pkey.0, pkey.1, m.id), m.date);
                last_msg_date_for_peer.entry(pkey).or_insert(m.date);
            }
            tl::enums::Message::Empty(_) => {}
        }
    }

    let last = dialogs.iter().rev().find_map(|entry| {
        let tl::enums::Dialog::Dialog(raw) = entry else {
            return None;
        };
        let pkey = tl_peer_key(&raw.peer);
        let input_peer = build_input_peer(&raw.peer, users_by_id, chats_by_id)?;
        let date = msg_dates
            .get(&(pkey.0, pkey.1, raw.top_message))
            .or_else(|| last_msg_date_for_peer.get(&pkey))
            .copied()
            .unwrap_or(0);
        Some((raw.pinned, raw.top_message, date, pkey, input_peer))
    })?;

    // On chunk 0, Telegram lists pinned dialogs first regardless of message date.
    // If the chunk ended while still on a pinned dialog, re-query once with `exclude_pinned = true` from offset 0 so newer unpinned chats are not skipped.
    if !exclude_pinned && last.0 {
        return Some((0, 0, (0, 0), tl::enums::InputPeer::Empty));
    }
    Some((last.2, last.1, last.3, last.4))
}

fn extract_raw_message(
    msg: &grammers_client::message::Message,
    peer_kind: &str,
    external_chat_id: &str,
    chat_title: &str,
) -> RawDiscoveredMessage {
    let message_date_unix = match &msg.raw {
        tl::enums::Message::Message(raw) => Some(i64::from(raw.date)),
        tl::enums::Message::Service(raw) => Some(i64::from(raw.date)),
        tl::enums::Message::Empty(_) => None,
    };

    let (document, raw_locator) = match msg.media() {
        Some(Media::Document(doc)) => match doc.raw.document.as_ref() {
            Some(tl::enums::Document::Document(raw_doc)) if raw_doc.id > 0 => {
                let mime_type = doc.mime_type().unwrap_or("application/octet-stream").to_string();
                let filename = doc
                    .name()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("telegram-{}.bin", raw_doc.id));
                let audio_title = doc.audio_title().unwrap_or("").trim().to_string();
                let artist = doc.performer().unwrap_or("").trim().to_string();
                let duration_seconds = doc.duration().map(|d| d.max(0.0).round() as i32).unwrap_or(0);
                let (width, height) = match doc.resolution() {
                    Some((w, h)) => (Some(w), Some(h)),
                    None => (None, None),
                };
                let is_audio = mime_type.starts_with("audio/")
                    || raw_doc
                        .attributes
                        .iter()
                        .any(|attr| matches!(attr, tl::enums::DocumentAttribute::Audio(_)));
                let is_video = mime_type.starts_with("video/")
                    || raw_doc
                        .attributes
                        .iter()
                        .any(|attr| matches!(attr, tl::enums::DocumentAttribute::Video(_)));
                let is_photo = mime_type.starts_with("image/");
                let media_kind = if is_audio {
                    "audio"
                } else if is_video {
                    "video"
                } else if is_photo {
                    "photo"
                } else {
                    "document"
                }
                .to_string();
                let title = if !audio_title.is_empty() {
                    audio_title
                } else {
                    filename
                        .rsplit_once('.')
                        .map(|(stem, _)| stem.to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| filename.clone())
                };
                let summary = DiscoveredDocument {
                    message_id: msg.id(),
                    document_id: raw_doc.id.to_string(),
                    dc_id: raw_doc.dc_id,
                    filename,
                    mime_type,
                    size_bytes: raw_doc.size.max(0),
                    media_kind,
                    title,
                    artist,
                    album: String::new(),
                    duration_seconds,
                    width,
                    height,
                    has_file_reference: !raw_doc.file_reference.is_empty(),
                };
                let locator = RawDocumentLocator {
                    peer_kind: peer_kind.to_string(),
                    external_chat_id: external_chat_id.to_string(),
                    message_id: msg.id(),
                    document_id: raw_doc.id,
                    access_hash: raw_doc.access_hash,
                    dc_id: raw_doc.dc_id,
                    file_reference: raw_doc.file_reference.clone(),
                };
                (Some(summary), Some(locator))
            }
            _ => (None, None),
        },
        _ => (None, None),
    };

    RawDiscoveredMessage {
        message_id: msg.id(),
        chat_title: chat_title.to_string(),
        message_date_unix,
        caption: msg.text().to_string(),
        document,
        raw_locator,
    }
}

pub(crate) fn extract_created_channel(
    updates: tl::enums::Updates,
    is_channel: bool,
) -> Result<(i64, i64, Option<i64>, String), DiscoveryError> {
    let chats = match updates {
        tl::enums::Updates::Updates(u) => u.chats,
        tl::enums::Updates::Combined(u) => u.chats,
        _ => Vec::new(),
    };
    let mut fallback = None;
    for chat in chats {
        if let tl::enums::Chat::Channel(ch) = chat
            && ch.id > 0
        {
            if ch.broadcast == is_channel {
                let bot_api_id = 1_000_000_000_000i64
                    .checked_add(ch.id)
                    .and_then(i64::checked_neg)
                    .ok_or_else(|| DiscoveryError::Unavailable("Telegram channel identifier overflowed.".into()))?;
                return Ok((bot_api_id, ch.id, ch.access_hash, ch.title));
            }
            if fallback.is_none() {
                fallback = Some(ch);
            }
        }
    }
    if let Some(ch) = fallback {
        let bot_api_id = 1_000_000_000_000i64
            .checked_add(ch.id)
            .and_then(i64::checked_neg)
            .ok_or_else(|| DiscoveryError::Unavailable("Telegram channel identifier overflowed.".into()))?;
        return Ok((bot_api_id, ch.id, ch.access_hash, ch.title));
    }
    Err(DiscoveryError::Unavailable(
        "Telegram did not return the created channel or group.".into(),
    ))
}

fn is_valid_media_dc(dc_id: i32) -> bool {
    (1..=5).contains(&dc_id)
}

fn parse_file_migrate_dc(error: &InvocationError) -> Option<i32> {
    match error {
        InvocationError::Rpc(rpc) if rpc.name == "FILE_MIGRATE" => {
            rpc.value.map(|v| v as i32).filter(|&dc| is_valid_media_dc(dc))
        }
        InvocationError::Rpc(rpc) => rpc
            .name
            .strip_prefix("FILE_MIGRATE_")
            .and_then(|rest| rest.parse::<i32>().ok())
            .filter(|&dc| is_valid_media_dc(dc)),
        _ => None,
    }
}

fn is_auth_key_unregistered(error: &InvocationError) -> bool {
    matches!(error, InvocationError::Rpc(rpc) if rpc.name == "AUTH_KEY_UNREGISTERED")
}

fn map_secondary_dc_invocation_error(error: &InvocationError) -> DiscoveryError {
    match error {
        InvocationError::Rpc(rpc) if rpc.name == "FILE_REFERENCE_EXPIRED" => DiscoveryError::FileReferenceExpired,
        InvocationError::Rpc(rpc)
            if matches!(
                rpc.name.as_str(),
                "FILE_REFERENCE_INVALID" | "FILE_REFERENCE_EMPTY" | "FILE_ID_INVALID"
            ) =>
        {
            DiscoveryError::InvalidFileReference
        }
        InvocationError::Rpc(rpc) if super::rpc::flood_seconds(rpc).is_some() => {
            DiscoveryError::FloodWait(super::rpc::flood_seconds(rpc).unwrap_or(30))
        }
        InvocationError::Rpc(rpc) if super::rpc::is_invalid_session(rpc) || super::rpc::is_authentication(rpc) => {
            DiscoveryError::Unavailable("Telegram secondary media DC authorization failed.".into())
        }
        _ => map_invocation_error(error),
    }
}

fn map_invocation_error(error: &InvocationError) -> DiscoveryError {
    match error {
        InvocationError::Rpc(rpc) if rpc.name == "FILE_REFERENCE_EXPIRED" => DiscoveryError::FileReferenceExpired,
        InvocationError::Rpc(rpc)
            if matches!(
                rpc.name.as_str(),
                "FILE_REFERENCE_INVALID" | "FILE_REFERENCE_EMPTY" | "FILE_ID_INVALID"
            ) =>
        {
            DiscoveryError::InvalidFileReference
        }
        InvocationError::Rpc(rpc) if super::rpc::flood_seconds(rpc).is_some() => {
            DiscoveryError::FloodWait(super::rpc::flood_seconds(rpc).unwrap_or(30))
        }
        InvocationError::Rpc(rpc) if super::rpc::is_invalid_session(rpc) || super::rpc::is_authentication(rpc) => {
            DiscoveryError::Unauthorized
        }
        InvocationError::Rpc(rpc) => DiscoveryError::Unavailable(format!("Telegram RPC error: {}", rpc.name)),
        InvocationError::Io(_) => DiscoveryError::Unavailable("Telegram network connection was interrupted.".into()),
        _ => DiscoveryError::Unavailable("Telegram client unavailable.".into()),
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.heartbeat.abort();
        // Best effort only. Ownership is deliberately retained on abandoned runtimes.
        self.client.disconnect();
    }
}

fn valid_phone(value: &str) -> bool {
    value
        .strip_prefix('+')
        .is_some_and(|digits| (7..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_params_sets_recognizable_device_model_and_preserves_proxy() {
        let direct = Runtime::connection_params(None);
        assert_eq!(direct.device_model, "RoxiFile Web");
        assert_eq!(direct.app_version, env!("CARGO_PKG_VERSION"));
        assert!(direct.proxy_url.is_none());

        let proxied = Runtime::connection_params(Some("socks5://127.0.0.1:1080".to_owned()));
        assert_eq!(proxied.device_model, "RoxiFile Web");
        assert_eq!(proxied.proxy_url.as_deref(), Some("socks5://127.0.0.1:1080"));
    }

    fn runtime_test_app() -> laravel::Application {
        crate::testing::configure()
            .with_config(|config, _| {
                let root = tempfile::tempdir().expect("private session lock root");
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
                config.set(crate::config::SpoolStorage {
                    path: root.path().to_str().unwrap().into(),
                    global_limit_bytes: 64 * 1024 * 1024,
                    user_limit_bytes: 64 * 1024 * 1024,
                    min_free_bytes: 0,
                });
                config.set(root);
            })
            .create()
    }

    #[laravel::test(app = runtime_test_app)]
    async fn database_failure_unrecorded_provider_restriction_retains_session_after_join() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let fault = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let guard = fault.clone();
        db::default_connection()?.before_executing(move |q| {
            if guard.load(Ordering::Acquire) && q.sql.contains("SET flood_until=GREATEST") {
                return Err(db::DatabaseError::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)).into());
            }
            Ok(())
        });
        let error = runtime
            .restore_failure(InvocationError::Rpc(RpcError {
                code: 420,
                name: "FLOOD_WAIT".into(),
                value: Some(180),
                caused_by: None,
            }))
            .await;
        assert!(
            error
                .downcast_ref::<super::super::rpc::ProviderEvidenceUnstored>()
                .is_some()
        );
        fault.store(false, Ordering::Release);
        assert!(runtime.check_ownership().await.is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert!(
            runtime
                .shutdown()
                .await
                .unwrap_err()
                .downcast_ref::<super::super::rpc::ProviderEvidenceUnstored>()
                .is_some()
        );
        let info = registry::info(owner, id).await?;
        assert!(info.owned);
        assert_eq!(info.fence, fence);
        assert!(Runtime::start(owner, id, 1, Some(route), false).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn dc_migration_blocks_restore_and_keeps_registered_home_dc_and_owner() -> laravel::Result<()> {
        use super::super::{
            flood,
            rpc::{self, DcMigrationRequired},
        };
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let snapshot = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        let err = runtime
            .restore_failure(InvocationError::Rpc(RpcError {
                code: 303,
                name: "NETWORK_MIGRATE".into(),
                value: Some(4),
                caused_by: None,
            }))
            .await;
        assert_eq!(
            err.downcast_ref::<DcMigrationRequired>(),
            Some(&DcMigrationRequired { target: Some(4) })
        );
        assert!(
            rpc::record_dc_migration(other, id, DcMigrationRequired { target: Some(3) })
                .await
                .is_err()
        );
        rpc::record_dc_migration(owner, id, DcMigrationRequired { target: Some(3) }).await?;
        flood::record(owner, id, 120).await?;
        assert!(runtime.session.set_home_dc_id(4).await.is_err());
        assert_eq!(runtime.session.home_dc_id()?, 2);
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 4)
                .await
                .is_err()
        );
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        let info = registry::info(owner, id).await?;
        assert!(info.dc_migration_required && info.owned && !info.invalid_session && !info.authentication_required);
        assert_eq!(info.migration_target_dc, Some(4));
        assert_eq!(info.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        assert!(
            runtime
                .restore_interactive()
                .await
                .unwrap_err()
                .downcast_ref::<DcMigrationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(
            db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            snapshot
        );
        runtime.shutdown().await?;
        let mut next = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(
            next.restore()
                .await
                .unwrap_err()
                .downcast_ref::<DcMigrationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(next.session.home_dc_id()?, 2);
        next.shutdown().await?;
        assert_eq!(
            db::query!(
                "SELECT verified_home_dc=2 AND flood_until>clock_timestamp() FROM telegram_sessions WHERE id={id}"
            )
            .scalar::<bool>()
            .await?,
            Some(true)
        );
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn dc_migration_pending_personal_login_recovers_only_the_recorded_route() -> laravel::Result<()> {
        use super::super::rpc::{self, DcMigrationRequired};
        use crate::models::User;
        use grammers_client::session::Session;

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        laravel::db::query!(
            "UPDATE telegram_sessions SET state='pending', verified_home_dc=NULL, encrypted_snapshot=NULL
             WHERE user_id={owner} AND id={id}"
        )
        .update()
        .await?;

        // A new phone challenge may redirect before the original identity is proven again.
        let login = PostgresSession::open(owner, id).await?;
        login.set_home_dc_id(2).await?;
        login.set_home_dc_id(4).await?;
        assert_eq!(login.home_dc_id()?, 4);
        rpc::ensure_dc_route(owner, id).await?;
        login.set_home_dc_id(2).await?;
        login.close().await?;

        // Older builds persisted this redirect as a block. Only interactive login resumes it.
        rpc::record_dc_migration(owner, id, DcMigrationRequired { target: Some(4) }).await?;
        let blocked = PostgresSession::open(owner, id).await?;
        assert!(blocked.resume_login_dc(3).await.is_err());
        assert!(blocked.set_home_dc_id(4).await.is_err());
        assert_eq!(blocked.home_dc_id()?, 2);
        assert_eq!(registry::info(owner, id).await?.migration_target_dc, Some(4));
        blocked.close().await?;
        let route = "socks5://127.0.0.1:1".to_owned();
        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        let err = runtime.restore().await.unwrap_err();
        assert!(err.downcast_ref::<DcMigrationRequired>().is_some());
        assert_eq!(runtime.session.home_dc_id()?, 2);
        runtime.shutdown().await?;
        let login = Runtime::start(owner, id, 1, Some("socks5://127.0.0.1:1".into()), false).await?;
        super::super::flood::record(owner, id, 60).await?;
        assert!(login.prepare_pending_login().await.is_err());
        assert_eq!(registry::info(owner, id).await?.migration_target_dc, Some(4));
        laravel::db::query!("UPDATE telegram_sessions SET flood_until=NULL WHERE id={id} AND user_id={owner}")
            .update()
            .await?;
        login.prepare_pending_login().await?;
        assert_eq!(login.session.home_dc_id()?, 4);
        rpc::ensure_dc_route(owner, id).await?;
        assert!(
            registry::authorize(login.session.lease(), 987654321, false, 4)
                .await
                .is_err()
        );
        registry::authorize(login.session.lease(), 123456789, false, 4).await?;
        // The lease was acquired while pending. A later write must still respect authorization.
        assert!(login.session.set_home_dc_id(3).await.is_err());
        login.shutdown().await?;
        let reopened = PostgresSession::open(owner, id).await?;
        assert_eq!(reopened.home_dc_id()?, 4);
        assert_eq!(reopened.lease().account_id(), Some(123456789));
        reopened.close().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn dc_migration_registered_checkpoint_cannot_follow_login_helper() -> laravel::Result<()> {
        use super::super::rpc::DcMigrationRequired;
        use crate::models::User;
        use grammers_client::session::Session;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        // Pending login is not bound to a verified account/DC yet.
        initial.set_home_dc_id(3).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let session = PostgresSession::open(owner, id).await?;
        assert!(session.set_home_dc_id(4).await.is_err());
        assert_eq!(session.home_dc_id()?, 2);
        let marker = super::super::rpc::ensure_dc_route(owner, id).await.unwrap_err();
        assert_eq!(
            marker.downcast_ref::<DcMigrationRequired>(),
            Some(&DcMigrationRequired { target: Some(4) })
        );
        session.close().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn invalid_session_quarantines_owner_until_join_and_never_reuses_checkpoint() -> laravel::Result<()> {
        use super::super::{
            flood,
            rpc::{self, InvalidSession},
        };
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let mut runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        flood::record(owner, id, 180).await?;
        assert!(rpc::record_invalid_session(other, id).await.is_err());
        let reply = InvocationError::Rpc(RpcError {
            code: 406,
            name: "AUTH_KEY_DUPLICATED".into(),
            value: None,
            caused_by: None,
        });
        let error = runtime.restore_failure(reply).await;
        assert!(error.downcast_ref::<InvalidSession>().is_some());
        assert!(!error.to_string().contains("AUTH_KEY_DUPLICATED"));
        let info = registry::info(owner, id).await?;
        assert!(info.invalid_session && info.owned);
        assert_eq!(info.state, registry::SessionState::Authorized);
        assert_eq!(info.fence, fence);
        let retained = db::query!("SELECT encrypted_snapshot IS NOT NULL FROM telegram_sessions WHERE id={id}")
            .scalar::<bool>()
            .await?;
        assert_eq!(retained, Some(true));
        assert!(registry::acquire(owner, id).await.is_err());
        assert!(
            registry::authorize(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(
            registry::save(runtime.session.lease(), "forbidden checkpoint")
                .await
                .is_err()
        );
        assert!(
            runtime
                .restore_interactive()
                .await
                .unwrap_err()
                .downcast_ref::<InvalidSession>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        let info = registry::info(owner, id).await?;
        assert!(info.invalid_session && !info.owned);
        assert_eq!(info.state, registry::SessionState::Invalidated);
        assert_eq!(info.fence, fence + 1);
        assert_eq!(info.account_id, Some(123456789));
        assert_eq!(db::query!("SELECT encrypted_snapshot IS NULL AND verified_home_dc IS NULL AND flood_until>clock_timestamp() FROM telegram_sessions WHERE id={id}").scalar::<bool>().await?,Some(true));
        assert!(Runtime::start(owner, id, 1, Some(route), false).await.is_err());
        rpc::record_invalid_session(owner, id).await?;
        assert_eq!(registry::info(owner, id).await?.fence, info.fence);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn invalid_session_guarded_recovery_requires_original_lock_release() -> laravel::Result<()> {
        use super::super::rpc;
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = PostgresSession::open_guarded(owner, id, &spool).await?;
        let fence = registry::info(owner, id).await?.fence;
        rpc::record_invalid_session(owner, id).await?;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(registry::recover_stale_local(&spool, owner, id, fence).await.is_err());
        drop(session);
        registry::recover_stale_local(&spool, owner, id, fence).await?;
        let info = registry::info(owner, id).await?;
        assert_eq!(info.state, registry::SessionState::Invalidated);
        assert!(info.invalid_session && !info.owned);
        assert_eq!(info.fence, fence + 1);
        assert_eq!(
            db::query!("SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert!(registry::acquire(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn authentication_failure_blocks_fresh_runtime_and_requires_verified_identity() -> laravel::Result<()> {
        use super::super::{flood, rpc::AuthenticationRequired};
        use crate::models::User;
        use grammers_client::{InvocationError, sender::RpcError, session::Session};
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let runtime = Runtime::start(owner, id, 1, Some(route.clone()), false).await?;
        let fence = registry::info(owner, id).await?.fence;
        let typed = InvocationError::Rpc(RpcError {
            code: 401,
            name: "UNAUTHORIZED_fixture_sensitive_payload".into(),
            value: None,
            caused_by: None,
        });
        let error = runtime.restore_failure(typed).await;
        assert!(error.downcast_ref::<AuthenticationRequired>().is_some());
        assert!(!error.to_string().contains("fixture_sensitive_payload"));
        assert!(registry::info(owner, id).await?.authentication_required);
        assert!(registry::info(other, id).await.is_err());
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        let mut next = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(
            next.restore()
                .await
                .unwrap_err()
                .downcast_ref::<AuthenticationRequired>()
                .is_some()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        let next_fence = registry::info(owner, id).await?.fence;
        assert!(next_fence > fence);
        assert!(
            registry::authorize(next.session.lease(), 123456790, false, 2)
                .await
                .is_err()
        );
        assert!(
            registry::authorize(next.session.lease(), 123456789, false, 4)
                .await
                .is_err()
        );
        assert!(registry::info(owner, id).await?.authentication_required);
        flood::record(owner, id, 120).await?;
        // Simulate only the verified identity checkpoint; no external auth RPC.
        registry::authorize(next.session.lease(), 123456789, false, 2).await?;
        assert!(!registry::info(owner, id).await?.authentication_required);
        assert_eq!(registry::info(owner, id).await?.fence, next_fence);
        assert!(flood::ensure_ready(owner, id).await.is_err());
        next.shutdown().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn pending_reconnected_session_retains_bound_account_identity_guard() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::session::Session;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize_verified(initial.lease(), 123456789, false, 2, Some("12025550198"), None).await?;
        initial.close().await?;

        // Simulate disconnect -> reconnect (state returns to pending, snapshot cleared, account_id kept).
        laravel::db::query!(
            "UPDATE telegram_sessions
             SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL,
                 owner_token=NULL, owner_guard_identity=NULL, fence=fence+1
             WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut hello = [0u8; 2];
            socket.read_exact(&mut hello).await?;
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).await?;
            socket.write_all(&[5, 255]).await?;
            Ok::<(), std::io::Error>(())
        });

        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert_eq!(runtime.session.lease().state(), SessionState::Pending);
        assert_eq!(runtime.session.lease().account_id(), Some(123456789));

        // A mismatched number must not even open the proxy transport.
        assert!(
            runtime
                .request_code("+12025550199", "0123456789abcdef0123456789abcdef")
                .await
                .is_err()
        );
        assert!(!server.is_finished());
        // The verified number still reaches the loopback SOCKS5 transport.
        let err = runtime
            .request_code("+12025550198", "0123456789abcdef0123456789abcdef")
            .await
            .unwrap_err();
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("local proxy reached")??;
        assert!(
            err.downcast_ref::<SessionError>()
                .is_some_and(|e| matches!(e, SessionError::ProxyBeforeDispatch))
        );

        // Re-authorization must still match the original Telegram account_id.
        runtime.session.set_home_dc_id(2).await?;
        assert!(
            registry::authorize(runtime.session.lease(), 987654321, false, 2)
                .await
                .is_err()
        );
        registry::authorize(runtime.session.lease(), 123456789, false, 2).await?;
        assert_eq!(registry::info(owner, id).await?.state, SessionState::Authorized);
        runtime.shutdown().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn clear_pending_snapshot_clears_checkpoint_and_preserves_bound_account_guard() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::session::Session;

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;

        let err = registry::clear_pending_snapshot(initial.lease()).await.unwrap_err();
        assert!(
            err.downcast_ref::<SessionError>()
                .is_some_and(|e| matches!(e, SessionError::Unavailable))
        );
        assert!(registry::load::<serde_json::Value>(initial.lease()).await?.is_some());
        initial.close().await?;

        // Reset to pending while preserving bound telegram_account_id.
        laravel::db::query!(
            "UPDATE telegram_sessions
             SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL,
                 owner_token=NULL, owner_guard_identity=NULL, fence=fence+1
             WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;

        let session = PostgresSession::open(owner, id).await?;
        session.set_home_dc_id(2).await?;
        assert!(registry::load::<serde_json::Value>(session.lease()).await?.is_some());

        registry::clear_pending_snapshot(session.lease()).await?;
        assert!(registry::load::<serde_json::Value>(session.lease()).await?.is_none());
        let info = registry::info(owner, id).await?;
        assert_eq!(info.state, SessionState::Pending);
        assert_eq!(info.account_id, Some(123456789));

        session.set_home_dc_id(2).await?;
        let mismatch = registry::authorize(session.lease(), 987654321, false, 2)
            .await
            .unwrap_err();
        assert!(mismatch.downcast_ref::<SessionError>().is_some_and(|e| matches!(
            e,
            SessionError::Identity
                | SessionError::IdentityMismatch {
                    expected_id: 123456789,
                    actual_id: 987654321,
                    ..
                }
        )));
        registry::authorize(session.lease(), 123456789, false, 2).await?;
        session.close().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn discard_rejected_pending_auth_clears_poisoned_snapshot_and_releases_lease() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::session::Session;

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;

        // Simulate a poisoned pending row with encrypted_snapshot populated.
        laravel::db::query!(
            "UPDATE telegram_sessions
             SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL,
                 owner_token=NULL, owner_guard_identity=NULL, fence=fence+1
             WHERE id={id} AND user_id={owner}"
        )
        .update()
        .await?;
        let poisoned = PostgresSession::open(owner, id).await?;
        poisoned.set_home_dc_id(2).await?;
        poisoned.close().await?;

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let _server = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                drop(socket);
            }
        });

        let runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(runtime.has_persisted_checkpoint());
        assert_eq!(runtime.session.lease().account_id(), Some(123456789));

        runtime.discard_rejected_pending_auth().await?;
        let info = registry::info(owner, id).await?;
        assert!(!info.owned);
        assert_eq!(info.state, SessionState::Pending);
        assert_eq!(info.account_id, Some(123456789));

        let reopened = PostgresSession::open(owner, id).await?;
        assert!(!reopened.has_checkpoint());
        reopened.close().await?;
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn shutdown_browser_auth_releases_pending_session_when_runner_stalls() -> laravel::Result<()> {
        use crate::models::User;

        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let _blackhole = tokio::spawn(async move {
            let Ok((socket, _)) = listener.accept().await else {
                return;
            };
            let _keep_open = socket;
            tokio::time::sleep(Duration::from_secs(60)).await;
        });

        let runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        assert!(!runtime.has_persisted_checkpoint());
        let client = runtime.client.clone();
        let rpc = tokio::spawn(async move {
            let _ = client.is_authorized().await;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        rpc.abort();

        runtime.shutdown_browser_auth().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn flood_wait_blocks_runtime_restore_before_socks_connection() -> laravel::Result<()> {
        use super::super::{flood, publication::RemoteReadError};
        use crate::models::User;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        flood::record(owner, id, 120).await?;
        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        let err = runtime.restore().await.unwrap_err();
        assert!(
            matches!(err.downcast_ref::<RemoteReadError>(),Some(RemoteReadError::RateLimited(seconds)) if *seconds>0 && *seconds<=120)
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert!(registry::info(owner, id).await?.owned);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        assert!(flood::ensure_ready(owner, id).await.is_err());
        Ok(())
    }

    async fn reconnect_fixture() -> laravel::Result<(i64, i64, Runtime)> {
        use crate::models::User;
        use grammers_client::session::Session;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let mut runtime = Runtime::start(owner, id, 1, Some("socks5://127.0.0.1:1".into()), false).await?;
        // Simulate only the verified checkpoint, without contacting Telegram.
        runtime.challenge = Challenge::Verified(123456789);
        Ok((owner, id, runtime))
    }

    #[laravel::test(app = runtime_test_app)]
    async fn reconnect_identity_completion_preserves_fence_and_rejects_late_restrictions() -> laravel::Result<()> {
        use laravel::db;
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let expected = Some((123456789, 2));
        let fence = registry::info(owner, id).await?.fence;
        let snapshot = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        // Exercise the post-get_me boundary directly; no remote authentication
        // is simulated as successful. The real registry and guard are used.
        for (account, bot, dc) in [(123456790, false, 2), (123456789, true, 2), (123456789, false, 4)] {
            assert!(
                runtime
                    .finish_identity(expected, account, bot, dc, registry::VerifiedAccountProfile::default())
                    .await
                    .is_err()
            );
            assert!(runtime.forwarding_dc().is_err());
            assert_eq!(registry::info(owner, id).await?.fence, fence);
        }
        assert_eq!(
            runtime
                .finish_identity(
                    expected,
                    123456789,
                    false,
                    2,
                    registry::VerifiedAccountProfile::default()
                )
                .await?,
            AuthOutcome::Authorized(123456789)
        );
        assert_eq!(runtime.forwarding_dc()?, 2);
        assert!(registry::acquire(owner, id).await.is_err());
        super::super::rpc::record_authentication(owner, id).await?;
        let auth = db::query!("SELECT authentication_required_at::text FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        // Directly exercise the final atomic predicate, independently of
        // the earlier readiness check, modeling a late provider restriction.
        assert!(
            registry::confirm_reconnect(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(
            runtime
                .finish_identity(
                    expected,
                    123456789,
                    false,
                    2,
                    registry::VerifiedAccountProfile::default()
                )
                .await
                .is_err()
        );
        assert!(runtime.forwarding_dc().is_err());
        assert_eq!(
            db::query!("SELECT authentication_required_at::text FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            auth
        );
        db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={id}")
            .update()
            .await?;
        super::super::flood::record(owner, id, 180).await?;
        let flood = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?;
        assert!(
            registry::confirm_reconnect(runtime.session.lease(), 123456789, false, 2)
                .await
                .is_err()
        );
        assert!(
            runtime
                .finish_identity(
                    expected,
                    123456789,
                    false,
                    2,
                    registry::VerifiedAccountProfile::default()
                )
                .await
                .is_err()
        );
        assert_eq!(
            db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            flood
        );
        db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        assert_eq!(
            runtime
                .finish_identity(
                    expected,
                    123456789,
                    false,
                    2,
                    registry::VerifiedAccountProfile::default()
                )
                .await?,
            AuthOutcome::Authorized(123456789)
        );
        assert_eq!(
            db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
                .scalar::<String>()
                .await?,
            snapshot
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_rechecks_new_flood_after_join_and_releases_clean_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let fence = registry::info(owner, id).await?.fence;
        let old = runtime.runner.as_ref().unwrap().abort_handle();
        super::super::flood::record(owner, id, 120).await?;
        let error = runtime.reconnect_proxy(route.clone()).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::publication::RemoteReadError>()
                .is_some()
        );
        assert_eq!(runtime.route_reconnects, 0);
        assert!(!old.is_finished());
        laravel::db::query!(
            "UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={id}"
        )
        .update()
        .await?;
        runtime.stop().await?;
        assert!(old.is_finished() && runtime.sender_joined && runtime.runner.is_none());
        // Deterministically model a restriction recorded at the join boundary.
        super::super::flood::record(owner, id, 180).await?;
        let error = runtime.replace_joined_sender(route, 123456789, 2).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::publication::RemoteReadError>()
                .is_some()
        );
        assert!(runtime.runner.is_none());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        assert!(super::super::flood::ensure_ready(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_timeout_retains_join_handle_and_fences_replacement() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.stop().await?;
        // A controlled delayed task models a sender that has not joined yet.
        let (release, wait) = tokio::sync::oneshot::channel::<()>();
        runtime.runner = Some(tokio::spawn(async move {
            let _ = wait.await;
        }));
        runtime.sender_joined = false;
        let fence = registry::info(owner, id).await?.fence;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        assert!(matches!(
            runtime
                .stop_with_deadline(Duration::from_millis(10))
                .await
                .unwrap_err()
                .downcast_ref::<SessionError>(),
            Some(SessionError::Shutdown)
        ));
        assert!(runtime.runner.is_some());
        assert!(!runtime.sender_joined);
        assert!(runtime.ownership_failed.load(Ordering::Acquire));
        assert!(
            runtime
                .replace_joined_sender(route.clone(), 123456789, 2)
                .await
                .is_err()
        );
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        release.send(()).unwrap();
        runtime.stop_with_deadline(Duration::from_secs(2)).await?;
        assert!(runtime.sender_joined && runtime.runner.is_none());
        assert!(runtime.replace_joined_sender(route, 123456789, 2).await.is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_failed_join_never_releases_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.stop().await?;
        let pending = tokio::spawn(std::future::pending::<()>());
        pending.abort();
        runtime.runner = Some(pending);
        runtime.sender_joined = false;
        let fence = registry::info(owner, id).await?.fence;
        assert!(runtime.stop().await.is_err());
        assert!(!runtime.sender_joined);
        assert!(runtime.shutdown().await.is_err());
        let info = registry::info(owner, id).await?;
        assert!(info.owned);
        assert_eq!(info.fence, fence);
        assert!(registry::acquire(owner, id).await.is_err());
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_budget_stops_route_churn_and_preserves_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        runtime.route_reconnects = MAX_ROUTE_RECONNECTS;
        let old = runtime.runner.as_ref().unwrap().abort_handle();
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let fence = registry::info(owner, id).await?.fence;
        let error = runtime.reconnect_proxy(route.clone()).await.unwrap_err();
        assert!(matches!(
            error.downcast_ref::<SessionError>(),
            Some(SessionError::ReconnectBudget)
        ));
        assert!(runtime.reconnect_proxy(route).await.is_err());
        assert!(runtime.forwarding_dc().is_err());
        assert!(!old.is_finished());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(old.is_finished());
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn controlled_reconnect_after_join_refuses_authentication_and_stale_owner() -> laravel::Result<()> {
        let (owner, id, mut runtime) = reconnect_fixture().await?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        runtime.stop().await?;
        super::super::rpc::record_authentication(owner, id).await?;
        let error = runtime
            .replace_joined_sender(route.clone(), 123456789, 2)
            .await
            .unwrap_err();
        assert!(
            error
                .downcast_ref::<super::super::rpc::AuthenticationRequired>()
                .is_some()
        );
        assert!(runtime.runner.is_none());
        laravel::db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL,last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}").update().await?;
        assert!(runtime.replace_joined_sender(route, 123456789, 2).await.is_err());
        assert!(runtime.ownership_failed.load(Ordering::Acquire));
        assert!(runtime.runner.is_none());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn proxy_reconnect_failure_joins_old_pool_and_keeps_owner_until_shutdown() -> laravel::Result<()> {
        use crate::models::User;
        use grammers_client::session::Session;
        use laravel::db;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let owner = i64::try_from(User::factory().create().await?.id).unwrap();
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;

        // The previous lazy sender never makes a network request. Mark its
        // identity verified only in this test, so the real reconnect code can
        // be exercised without authenticating a real Telegram account.
        let mut runtime = Runtime::start(owner, id, 1, Some("socks5://127.0.0.1:1".into()), false).await?;
        let previous = runtime.runner.as_ref().unwrap().abort_handle();
        let fence = db::query!("SELECT fence FROM telegram_sessions WHERE id={id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        let denied = ProxyRoute::parse("socks5://127.0.0.1:1")?;
        assert!(runtime.reconnect_proxy(denied).await.is_err());
        assert!(!previous.is_finished());
        runtime.challenge = Challenge::Verified(123456789);

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut hello = [0; 2];
            socket.read_exact(&mut hello).await?;
            assert_eq!(hello[0], 5);
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).await?;
            assert!(methods.contains(&0));
            socket.write_all(&[5, 255]).await?;
            Ok::<(), std::io::Error>(())
        });
        let result = runtime.reconnect_proxy(route).await;
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("local proxy reached")??;
        assert!(
            result
                .unwrap_err()
                .downcast_ref::<SessionError>()
                .is_some_and(|e| matches!(e, SessionError::ProxyBeforeDispatch))
        );
        assert!(previous.is_finished());
        assert_eq!(runtime.route_reconnects, 1);
        assert!(
            runtime
                .reconnect_proxy(ProxyRoute::parse("socks5://127.0.0.1:1")?)
                .await
                .is_err()
        );
        assert_eq!(runtime.route_reconnects, 1);
        assert!(runtime.forwarding_dc().is_err());
        assert!(registry::info(owner, id).await?.owned);
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(
            db::query!("SELECT fence FROM telegram_sessions WHERE id={id}")
                .scalar::<i64>()
                .await?,
            Some(fence)
        );
        assert_eq!(
            db::query!("SELECT verified_home_dc FROM telegram_sessions WHERE id={id}")
                .scalar::<i32>()
                .await?,
            Some(2)
        );
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn proxy_forward_socks_rejection_is_safe_before_part_dispatch() -> laravel::Result<()> {
        use crate::domains::transfers::{
            ByteCount, FileSize,
            durable::{self, pipeline::TickOutcome, spool::TusReservationOptions},
        };
        use crate::models::User;
        use grammers_client::session::Session;
        use laravel::db;
        use std::num::NonZeroU32;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let initial = PostgresSession::open(owner, id).await?;
        initial.set_home_dc_id(2).await?;
        registry::authorize(initial.lease(), 123456789, false, 2).await?;
        initial.close().await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let (public_id, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(1024)?,
                NonZeroU32::new(524288).unwrap(),
                NonZeroU32::new(4000).unwrap(),
                NonZeroU32::new(1).unwrap(),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let transfer = durable::tus_info(owner, &public_id).await?.id;
        let binding = super::super::provider::bind(owner, transfer, id).await?;
        let ingress = durable::acquire_ingress(owner, transfer, 60).await?;
        spool.append_ingress(&ingress, ByteCount::ZERO, vec![42; 1024]).await?;
        durable::release_ingress(&ingress).await?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let route = format!("socks5://{}", listener.local_addr()?);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut hello = [0; 2];
            socket.read_exact(&mut hello).await?;
            assert_eq!(hello[0], 5);
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).await?;
            socket.write_all(&[5, 255]).await?;
            Ok::<(), std::io::Error>(())
        });
        let mut runtime = Runtime::start(owner, id, 1, Some(route), false).await?;
        // Test-only verified marker: no real account or MTProto connection.
        runtime.challenge = Challenge::Verified(123456789);
        let fence = registry::info(owner, id).await?.fence;
        let report = runtime.forward(&spool, binding, NonZeroU32::new(1).unwrap()).await?;
        tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("local SOCKS server reached")??;
        assert_eq!(report.outcome, TickOutcome::RetryScheduled);
        assert_eq!(report.progress.confirmed, ByteCount::ZERO);
        let key = transfer.get();
        let row=db::query!("SELECT retry_class,state,retry_count,retry_at>clock_timestamp() AS waiting,lease_owner IS NULL AS released FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
        assert_eq!(row.try_get::<String>("retry_class")?, "proxy");
        assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
        assert_eq!(row.try_get::<i32>("retry_count")?, 1);
        assert!(row.try_get::<bool>("waiting")? && row.try_get::<bool>("released")?);
        assert!(registry::acquire(owner, id).await.is_err());
        assert_eq!(registry::info(owner, id).await?.fence, fence);
        runtime.shutdown().await?;
        assert!(!registry::info(owner, id).await?.owned);
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn stale_runtime_refuses_new_work_but_clean_shutdown_releases_owner() -> laravel::Result<()> {
        use super::registry::OwnershipHealth;
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let mut runtime = Runtime::start(owner, id, 1, None, true).await?;
        runtime.check_ownership().await?;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(runtime.check_ownership().await.is_err());
        assert_eq!(
            registry::info(owner, id).await?.ownership_health,
            OwnershipHealth::Stale
        );
        // Even a manually refreshed diagnostic timestamp cannot revive this runtime.
        db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp() WHERE id={id}")
            .update()
            .await?;
        assert!(runtime.restore().await.is_err());
        assert!(registry::acquire(owner, id).await.is_err());
        runtime.shutdown().await?;
        assert_eq!(
            registry::info(owner, id).await?.ownership_health,
            OwnershipHealth::Unowned
        );
        Ok(())
    }

    #[laravel::test(app = runtime_test_app)]
    async fn heartbeat_task_updates_idle_owner_and_latches_failure() -> laravel::Result<()> {
        use crate::models::User;
        use laravel::db;
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let spool = laravel::config().section::<crate::config::SpoolStorage>().open()?;
        let session = Arc::new(PostgresSession::open_guarded(owner, id, &spool).await?);
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '30 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        let failed = Arc::new(AtomicBool::new(false));
        let (_activity, routes) = TunnelActivity::channel(false);
        let task = Runtime::spawn_heartbeat(session.clone(), failed.clone(), Duration::from_millis(10), routes);
        tokio::time::timeout(Duration::from_secs(3),async {
            loop {
                if db::query!("SELECT last_heartbeat_at>clock_timestamp()-interval '5 seconds' FROM telegram_sessions WHERE id={id}").scalar::<bool>().await.unwrap()==Some(true) {break;}
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.expect("heartbeat advances during idle work");
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .expect("heartbeat stops on stale ownership")?;
        assert!(failed.load(Ordering::Acquire));
        assert!(registry::info(owner, id).await?.owned);
        Arc::try_unwrap(session)
            .ok()
            .expect("heartbeat released its reference")
            .close()
            .await?;
        Ok(())
    }

    // Subprocess fixture: independent OS process holding the exact persistent inode.
    #[test]
    #[ignore = "subprocess fixture for session ownership crash recovery"]
    fn session_guard_subprocess_fixture() {
        use std::io::Write;
        let path = std::env::var_os("ROXI_TEST_SESSION_LOCK").expect("fixture path");
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
        rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();
        println!("SESSION_LOCK_READY");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }

    #[laravel::test(app = runtime_test_app)]
    async fn stale_session_recovery_requires_original_unlocked_inode_and_exact_fence() -> laravel::Result<()> {
        use crate::models::User;
        use laravel::db;
        use tokio::io::{AsyncBufReadExt, BufReader};
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let app_config = laravel::config();
        let config = app_config.section::<crate::config::SpoolStorage>();
        let spool = config.open()?;
        let path = std::path::Path::new(&config.path).join(format!(".telegram-session-{owner}-{id}.lock"));
        let session = PostgresSession::open_guarded(owner, id, &spool).await?;
        let info = registry::info(owner, id).await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        // Abandonment does not release the DB reservation.
        drop(session);
        assert!(registry::info(owner, id).await?.owned);
        assert!(
            registry::recover_stale_local(&spool, other, id, info.fence)
                .await
                .is_err()
        );
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence + 1)
                .await
                .is_err()
        );
        // Same bytes copied into a replacement inode do not prove the old lock is free.
        let original = path.with_extension("original");
        std::fs::rename(&path, &original)?;
        std::fs::copy(&original, &path)?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        std::fs::remove_file(&path)?;
        std::fs::rename(&original, &path)?;
        let mut child = tokio::process::Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "domains::telegram::services::runtime::tests::session_guard_subprocess_fixture",
                "--nocapture",
            ])
            .env("ROXI_TEST_SESSION_LOCK", &path)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.contains("SESSION_LOCK_READY") {
                    return;
                }
            }
            panic!("lock subprocess exited before readiness");
        })
        .await
        .expect("subprocess lock readiness");
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        child.kill().await?;
        child.wait().await?;
        registry::recover_stale_local(&spool, owner, id, info.fence).await?;
        let recovered = registry::info(owner, id).await?;
        assert!(!recovered.owned);
        assert_eq!(recovered.fence, info.fence + 1);
        assert_eq!(
            db::query!(
                "SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={id} AND user_id={owner}"
            )
            .scalar::<i64>()
            .await?,
            Some(1)
        );
        assert!(
            registry::recover_stale_local(&spool, owner, id, info.fence)
                .await
                .is_err()
        );
        let next = PostgresSession::open_guarded(owner, id, &spool).await?;
        assert!(registry::info(owner, id).await?.fence > recovered.fence);
        next.close().await?;
        // A legacy or unguarded reservation cannot use the local recovery path.
        let legacy = registry::acquire(owner, id).await?;
        let legacy_fence = registry::info(owner, id).await?.fence;
        db::query!(
            "UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}"
        )
        .update()
        .await?;
        assert!(
            registry::recover_stale_local(&spool, owner, id, legacy_fence)
                .await
                .is_err()
        );
        registry::release(&legacy).await?;
        Ok(())
    }

    #[test]
    fn authentication_input_is_bounded() {
        assert!(valid_phone("+12345678901"));
        assert!(!valid_phone("12345678901"));
        assert!(!valid_phone("+123"));
        assert!(!valid_phone("+12345 6789"));
        assert!(valid_hash("0123456789abcdef0123456789abcdef"));
        assert!(!valid_hash("secret"));
    }

    #[test]
    fn secondary_media_dc_and_file_migrate_parsing_enforce_bounds() {
        use grammers_client::sender::RpcError;
        assert!(is_valid_media_dc(1));
        assert!(is_valid_media_dc(5));
        assert!(!is_valid_media_dc(0));
        assert!(!is_valid_media_dc(6));

        let migrate_4 = InvocationError::Rpc(RpcError {
            code: 303,
            name: "FILE_MIGRATE".to_owned(),
            value: Some(4),
            caused_by: None,
        });
        assert_eq!(parse_file_migrate_dc(&migrate_4), Some(4));

        let migrate_name = InvocationError::Rpc(RpcError {
            code: 303,
            name: "FILE_MIGRATE_2".to_owned(),
            value: None,
            caused_by: None,
        });
        assert_eq!(parse_file_migrate_dc(&migrate_name), Some(2));

        let migrate_oob = InvocationError::Rpc(RpcError {
            code: 303,
            name: "FILE_MIGRATE".to_owned(),
            value: Some(9),
            caused_by: None,
        });
        assert_eq!(parse_file_migrate_dc(&migrate_oob), None);

        let unrelated = InvocationError::Rpc(RpcError {
            code: 400,
            name: "FILE_REFERENCE_EXPIRED".to_owned(),
            value: None,
            caused_by: None,
        });
        assert_eq!(parse_file_migrate_dc(&unrelated), None);
    }

    #[test]
    fn extract_created_channel_handles_broadcast_megagroup_and_errors() {
        fn channel_chat(id: i64, broadcast: bool, megagroup: bool, title: &str) -> tl::enums::Chat {
            tl::enums::Chat::Channel(tl::types::Channel {
                creator: true,
                left: false,
                broadcast,
                verified: false,
                megagroup,
                restricted: false,
                signatures: false,
                min: false,
                scam: false,
                has_link: false,
                has_geo: false,
                slowmode_enabled: false,
                call_active: false,
                call_not_empty: false,
                fake: false,
                gigagroup: false,
                noforwards: false,
                join_to_send: false,
                join_request: false,
                forum: false,
                stories_hidden: false,
                stories_hidden_min: false,
                stories_unavailable: false,
                signature_profiles: false,
                autotranslation: false,
                broadcast_messages_allowed: false,
                monoforum: false,
                forum_tabs: false,
                in_news: false,
                forum_sidebar: false,
                id,
                access_hash: Some(42_000 + id),
                title: title.to_owned(),
                username: None,
                photo: tl::enums::ChatPhoto::Empty,
                date: 1_700_000_000,
                restriction_reason: None,
                admin_rights: None,
                banned_rights: None,
                default_banned_rights: None,
                participants_count: None,
                usernames: None,
                stories_max_id: None,
                color: None,
                profile_color: None,
                emoji_status: None,
                level: None,
                subscription_until_date: None,
                bot_verification_icon: None,
                send_paid_messages_stars: None,
                linked_monoforum_id: None,
                linked_community_id: None,
                pinned_msg_id: None,
            })
        }

        let broadcast_updates = tl::enums::Updates::Updates(tl::types::Updates {
            updates: vec![],
            users: vec![],
            chats: vec![channel_chat(987654321, true, false, "Roxi Archive")],
            date: 1_700_000_000,
            seq: 1,
        });
        let (chat_id, bare_id, access_hash, title) = extract_created_channel(broadcast_updates, true).unwrap();
        assert_eq!(chat_id, -1_000_987_654_321);
        assert_eq!(bare_id, 987_654_321);
        assert_eq!(access_hash, Some(42_000 + 987_654_321));
        assert_eq!(title, "Roxi Archive");

        let group_updates = tl::enums::Updates::Combined(tl::types::UpdatesCombined {
            updates: vec![],
            users: vec![],
            chats: vec![channel_chat(112233, false, true, "Roxi Files Group")],
            date: 1_700_000_000,
            seq_start: 1,
            seq: 1,
        });
        let (chat_id, bare_id, access_hash, title) = extract_created_channel(group_updates, false).unwrap();
        assert_eq!(chat_id, -1_000_000_112_233);
        assert_eq!(bare_id, 112_233);
        assert_eq!(access_hash, Some(42_000 + 112_233));
        assert_eq!(title, "Roxi Files Group");

        let empty_updates = tl::enums::Updates::TooLong;
        assert!(matches!(
            extract_created_channel(empty_updates, true),
            Err(DiscoveryError::Unavailable(_))
        ));
    }

    #[test]
    fn extract_lookup_username_and_collectible_matching_cover_handles_and_links() {
        assert_eq!(
            extract_lookup_username("@special_choices"),
            Some("special_choices".into())
        );
        assert_eq!(
            extract_lookup_username("  https://t.me/special_choices/  "),
            Some("special_choices".into())
        );
        assert_eq!(
            extract_lookup_username("t.me/special_choices"),
            Some("special_choices".into())
        );
        assert_eq!(
            extract_lookup_username("special_choices"),
            Some("special_choices".into())
        );
        assert_eq!(extract_lookup_username("-1001234567890"), None);
        assert_eq!(extract_lookup_username("ab"), None);
        assert_eq!(extract_lookup_username("my channel"), None);

        let extra = vec![
            tl::enums::Username::Username(tl::types::Username {
                editable: false,
                active: true,
                deletable: false,
                expired: false,
                username: "special_choices".into(),
            }),
            tl::enums::Username::Username(tl::types::Username {
                editable: false,
                active: false,
                deletable: false,
                expired: true,
                username: "expired_alias".into(),
            }),
        ];
        let handles = collect_tl_usernames(Some("main_handle"), Some(&extra));
        assert_eq!(handles, vec!["main_handle", "special_choices"]);
        assert!(dialog_matches_query(
            "Music Archive",
            &handles,
            "-100112233",
            "@special_choices",
            "special_choices"
        ));
        assert!(dialog_matches_query(
            "Music Archive",
            &handles,
            "-100112233",
            "https://t.me/special_choices",
            "https://t.me/special_choices"
        ));
        assert!(!dialog_matches_query(
            "Music Archive",
            &handles,
            "-100112233",
            "expired_alias",
            "expired_alias"
        ));

        let ch_id = parse_bot_api_peer_id("-1001234567890", "channel").unwrap();
        assert_eq!(ch_id.bare_id(), Some(1234567890));
        let bare_ch = parse_bot_api_peer_id("1234567890", "channel").unwrap();
        assert_eq!(bare_ch, ch_id);
        let grp_id = parse_bot_api_peer_id("-555666777", "chat").unwrap();
        assert_eq!(grp_id.bare_id(), Some(555666777));
    }

    #[test]
    fn extract_updates_batch_separates_proofs_media_echoes_bots_and_protected() {
        let user_alice = tl::enums::User::User(tl::types::User {
            is_self: false,
            contact: false,
            mutual_contact: false,
            deleted: false,
            bot: false,
            bot_chat_history: false,
            bot_nochats: false,
            verified: false,
            restricted: false,
            min: false,
            bot_inline_geo: false,
            support: false,
            scam: false,
            apply_min_photo: false,
            fake: false,
            bot_attach_menu: false,
            premium: false,
            attach_menu_enabled: false,
            bot_can_edit: false,
            close_friend: false,
            stories_hidden: false,
            stories_unavailable: false,
            contact_require_premium: false,
            bot_business: false,
            bot_has_main_app: false,
            bot_forum_view: false,
            bot_forum_can_manage_topics: false,
            bot_can_manage_bots: false,
            bot_guestchat: false,
            bot_guard: false,
            bot_forum_sidebar: false,
            id: 5001,
            access_hash: None,
            first_name: Some("Alice".into()),
            last_name: None,
            username: None,
            phone: None,
            photo: None,
            status: None,
            bot_info_version: None,
            restriction_reason: None,
            bot_inline_placeholder: None,
            lang_code: None,
            emoji_status: None,
            usernames: None,
            stories_max_id: None,
            color: None,
            profile_color: None,
            bot_active_users: None,
            bot_verification_icon: None,
            send_paid_messages_stars: None,
            linked_community_id: None,
        });
        let user_bot = tl::enums::User::User(tl::types::User {
            is_self: false,
            contact: false,
            mutual_contact: false,
            deleted: false,
            bot: true,
            bot_chat_history: false,
            bot_nochats: false,
            verified: false,
            restricted: false,
            min: false,
            bot_inline_geo: false,
            support: false,
            scam: false,
            apply_min_photo: false,
            fake: false,
            bot_attach_menu: false,
            premium: false,
            attach_menu_enabled: false,
            bot_can_edit: false,
            close_friend: false,
            stories_hidden: false,
            stories_unavailable: false,
            contact_require_premium: false,
            bot_business: false,
            bot_has_main_app: false,
            bot_forum_view: false,
            bot_forum_can_manage_topics: false,
            bot_can_manage_bots: false,
            bot_guestchat: false,
            bot_guard: false,
            bot_forum_sidebar: false,
            id: 9001,
            access_hash: None,
            first_name: Some("HelperBot".into()),
            last_name: None,
            username: None,
            phone: None,
            photo: None,
            status: None,
            bot_info_version: None,
            restriction_reason: None,
            bot_inline_placeholder: None,
            lang_code: None,
            emoji_status: None,
            usernames: None,
            stories_max_id: None,
            color: None,
            profile_color: None,
            bot_active_users: None,
            bot_verification_icon: None,
            send_paid_messages_stars: None,
            linked_community_id: None,
        });

        let make_msg = |id: i32,
                        out: bool,
                        peer: tl::enums::Peer,
                        from_id: Option<tl::enums::Peer>,
                        text: &str,
                        media: Option<tl::enums::MessageMedia>| {
            tl::enums::Message::Message(tl::types::Message {
                out,
                mentioned: false,
                media_unread: false,
                silent: false,
                post: false,
                from_scheduled: false,
                legacy: false,
                edit_hide: false,
                pinned: false,
                noforwards: false,
                invert_media: false,
                offline: false,
                video_processing_pending: false,
                paid_suggested_post_stars: false,
                paid_suggested_post_ton: false,
                id,
                from_id,
                from_boosts_applied: None,
                from_rank: None,
                peer_id: peer,
                saved_peer_id: None,
                fwd_from: None,
                via_bot_id: None,
                via_business_bot_id: None,
                guestchat_via_from: None,
                reply_to: None,
                date: 1_765_000_100,
                message: text.into(),
                media,
                reply_markup: None,
                entities: None,
                views: None,
                forwards: None,
                replies: None,
                edit_date: None,
                post_author: None,
                grouped_id: None,
                reactions: None,
                restriction_reason: None,
                ttl_period: None,
                quick_reply_shortcut_id: None,
                effect: None,
                factcheck: None,
                report_delivery_until_date: None,
                paid_message_stars: None,
                suggested_post: None,
                schedule_repeat_period: None,
                summary_from_language: None,
                rich_message: None,
            })
        };

        let make_doc_media_with_attrs =
            |doc_id: i64, name: &str, mime: &str, mut extra: Vec<tl::enums::DocumentAttribute>| {
                let mut attrs = vec![tl::enums::DocumentAttribute::Filename(
                    tl::types::DocumentAttributeFilename { file_name: name.into() },
                )];
                attrs.append(&mut extra);
                Some(tl::enums::MessageMedia::Document(tl::types::MessageMediaDocument {
                    nopremium: false,
                    spoiler: false,
                    video: false,
                    round: false,
                    voice: false,
                    document: Some(tl::enums::Document::Document(tl::types::Document {
                        id: doc_id,
                        access_hash: 1,
                        file_reference: vec![1, 2, 3],
                        date: 1_765_000_100,
                        mime_type: mime.into(),
                        size: 2048,
                        thumbs: None,
                        video_thumbs: None,
                        dc_id: 4,
                        attributes: attrs,
                    })),
                    alt_documents: None,
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                }))
            };
        let make_doc_media =
            |doc_id: i64, name: &str, mime: &str| make_doc_media_with_attrs(doc_id, name, mime, vec![]);

        let pairing_code = "0123456789abcdef0123456789abcdef";
        let channel_code = "ROXI-CH-abcdef0123456789abcdef0123456789";
        let group_code = "ROXI-GRP-00112233445566778899aabbccddeeff";
        let audio_attr = tl::enums::DocumentAttribute::Audio(tl::types::DocumentAttributeAudio {
            voice: false,
            duration: 185,
            title: Some("  Night Drive  ".into()),
            performer: Some("  Roxi Band  ".into()),
            waveform: None,
        });
        let messages = vec![
            make_msg(
                10,
                false,
                tl::types::PeerUser { user_id: 5001 }.into(),
                None,
                pairing_code,
                None,
            ),
            make_msg(
                11,
                false,
                tl::types::PeerUser { user_id: 9001 }.into(),
                Some(tl::types::PeerUser { user_id: 9001 }.into()),
                pairing_code,
                None,
            ),
            make_msg(
                12,
                false,
                tl::types::PeerChannel { channel_id: 777 }.into(),
                None,
                channel_code,
                None,
            ),
            make_msg(
                13,
                false,
                tl::types::PeerUser { user_id: 5001 }.into(),
                None,
                "track",
                make_doc_media_with_attrs(701, "song.mp3", "audio/mpeg", vec![audio_attr]),
            ),
            make_msg(
                14,
                true,
                tl::types::PeerUser { user_id: 5001 }.into(),
                None,
                "echo",
                make_doc_media(702, "echo.pdf", "application/pdf"),
            ),
            make_msg(
                15,
                false,
                tl::types::PeerChannel { channel_id: 777 }.into(),
                None,
                "secret",
                make_doc_media(703, "vault.roxif", "application/x-roxifile-encrypted"),
            ),
            make_msg(
                16,
                false,
                tl::types::PeerUser { user_id: 5001 }.into(),
                None,
                "photo",
                make_doc_media(704, "cover.jpg", "image/jpeg"),
            ),
            make_msg(
                17,
                false,
                tl::types::PeerUser { user_id: 5001 }.into(),
                None,
                "svg",
                make_doc_media(705, "diagram.svg", "image/svg+xml"),
            ),
            make_msg(
                18,
                false,
                tl::types::PeerChannel { channel_id: 888 }.into(),
                Some(tl::types::PeerUser { user_id: 5001 }.into()),
                group_code,
                None,
            ),
            make_msg(
                19,
                false,
                tl::types::PeerChannel { channel_id: 888 }.into(),
                None,
                group_code,
                None,
            ),
        ];

        let extracted = extract_updates_batch(42, &messages, &[user_alice, user_bot]);
        assert_eq!(extracted.pairing_proofs, vec![(5001, pairing_code.to_owned())]);
        assert_eq!(
            extracted.channel_proof_candidates,
            vec![(-1_000_000_000_777, channel_code.to_owned())]
        );
        assert_eq!(
            extracted.group_proof_candidates,
            vec![(-1_000_000_000_888, 5001, group_code.to_owned())]
        );
        let inbox = extracted.inbox_messages;
        assert_eq!(inbox.len(), 5);
        assert_eq!(inbox[0].peer_kind, "direct_user");
        assert_eq!(inbox[0].message_id, 13);
        assert_eq!(inbox[0].media_kind, "audio");
        assert_eq!(inbox[0].audio_title.as_deref(), Some("Night Drive"));
        assert_eq!(inbox[0].audio_artist.as_deref(), Some("Roxi Band"));
        assert_eq!(inbox[0].audio_duration_seconds, 185);
        assert!(!inbox[0].outgoing);
        assert!(inbox[1].outgoing);
        assert_eq!(inbox[2].peer_kind, "channel");
        assert_eq!(inbox[2].peer_id, -1_000_000_000_777);
        assert_eq!(inbox[2].filename, "vault.roxif");
        assert_eq!(inbox[3].media_kind, "photo");
        assert_eq!(inbox[4].media_kind, "document");
    }

    #[test]
    fn secondary_dc_auth_errors_never_invalidate_home_session() {
        let make_rpc = |code: i32, msg: &str| {
            InvocationError::Rpc(grammers_client::sender::RpcError::from(tl::types::RpcError {
                error_code: code,
                error_message: msg.to_owned(),
            }))
        };
        let auth_unreg = make_rpc(401, "AUTH_KEY_UNREGISTERED");
        let auth_invalid = make_rpc(401, "AUTH_KEY_INVALID");
        let revoked = make_rpc(401, "SESSION_REVOKED");
        let file_migrate = make_rpc(303, "FILE_MIGRATE_4");
        let ref_expired = make_rpc(400, "FILE_REFERENCE_EXPIRED");
        let flood_wait = make_rpc(420, "FLOOD_WAIT_17");

        assert!(is_auth_key_unregistered(&auth_unreg));
        assert!(!is_auth_key_unregistered(&revoked));
        assert!(!is_auth_key_unregistered(&file_migrate));

        for err in [&auth_unreg, &auth_invalid, &revoked] {
            let mapped = map_secondary_dc_invocation_error(err);
            assert!(
                matches!(mapped, DiscoveryError::Unavailable(_)),
                "expected Unavailable for secondary DC error, got {mapped:?}"
            );
            assert_eq!(mapped.into_laravel_error().status().as_u16(), 503);
        }

        assert_eq!(
            map_secondary_dc_invocation_error(&ref_expired),
            DiscoveryError::FileReferenceExpired
        );
        assert_eq!(
            map_secondary_dc_invocation_error(&flood_wait),
            DiscoveryError::FloodWait(17)
        );

        assert_eq!(map_invocation_error(&auth_unreg), DiscoveryError::Unauthorized);
        assert_eq!(map_invocation_error(&revoked), DiscoveryError::Unauthorized);
        assert_eq!(
            map_invocation_error(&auth_unreg).into_laravel_error().status().as_u16(),
            409
        );
    }
}
