//! Private, single-host transport for the supervisor. Only domain operations
//! cross this socket. Session keys, document locators and proxy URLs stay local.
use super::{
    discovery::{LiveDestinationCreator, TelegramDestinationCreator},
    session_manager::{self, SessionPool},
};
use crate::domains::{
    media::{
        actions::library,
        dto::library::{SyncReporter, SyncStage},
    },
    telegram::{
        actions::{discovery, pairing_receiver},
        dto::discovery::{ListDialogsQuery, ListMessagesQuery, StreamRangeOutput},
    },
    transfers::durable::spool::Spool,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use laravel::crypt;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::ErrorKind,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::{mpsc, watch},
    time::timeout,
};

const REQUEST_LIMIT: usize = 64 * 1024;
const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const CHUNK_LIMIT: usize = 512 * 1024;
const MAX_CALLS: usize = 96;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const FIRST_REPLY: Duration = Duration::from_secs(200);
type Chunks = mpsc::Receiver<laravel::Result<Vec<u8>>>;

#[derive(Serialize, Deserialize)]
pub(crate) enum Command {
    Dialogs {
        session: i64,
        query: ListDialogsQuery,
    },
    History {
        session: i64,
        query: ListMessagesQuery,
    },
    Sync {
        chat: i64,
        session: Option<i64>,
        full: bool,
        limit: Option<usize>,
        #[serde(default)]
        playlist_id: Option<i64>,
    },
    Refresh {
        document: i64,
    },
    Stream {
        document: i64,
        range: Option<String>,
    },
    Create {
        session: i64,
        kind: String,
        title: String,
        about: String,
    },
    IsShared {
        session: i64,
    },
    Retire {
        session: i64,
    },
    Inbox {
        account: i64,
    },
    Notify {
        session: i64,
        message: i64,
        direct: bool,
    },
}

#[derive(Serialize, Deserialize)]
struct Request {
    #[serde(default)]
    progress: bool,
    owner: i64,
    command: Command,
    challenge: [u8; 32],
}

fn unavailable() -> laravel::Error {
    laravel::abort_with(503, "Telegram session supervisor is unavailable.")
}

fn check_peer(stream: &UnixStream) -> laravel::Result<()> {
    if stream.peer_cred()?.uid() != rustix::process::geteuid().as_raw() {
        return Err(laravel::abort(403));
    }
    Ok(())
}

async fn write_frame(socket: &mut UnixStream, data: &[u8]) -> laravel::Result<()> {
    timeout(IO_TIMEOUT, async {
        socket.write_u32(u32::try_from(data.len())?).await?;
        socket.write_all(data).await?;
        Ok::<_, laravel::Error>(())
    })
    .await
    .map_err(|_| unavailable())?
}
async fn read_frame(socket: &mut UnixStream, max: usize) -> laravel::Result<Vec<u8>> {
    let length = socket.read_u32().await? as usize;
    if length == 0 || length > max {
        return Err(unavailable());
    }
    let mut data = vec![0; length];
    socket.read_exact(&mut data).await?;
    Ok(data)
}

// A missing listener allows standalone operation. Once anything is dispatched
// never repeat it on a second runtime, especially creation or delivery.
async fn exchange<T: DeserializeOwned>(
    owner: i64,
    command: Command,
    progress: Option<&SyncReporter>,
) -> laravel::Result<Option<(T, UnixStream)>> {
    if session_manager::supervised() {
        return Ok(None);
    }
    let Ok(spool) = laravel::config().section::<crate::config::SpoolStorage>().open() else {
        return Ok(None);
    };
    let mut socket = match timeout(IO_TIMEOUT, UnixStream::connect(spool.telegram_socket()))
        .await
        .map_err(|_| unavailable())?
    {
        Ok(s) => s,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => return Ok(None),
        Err(_) => return Err(unavailable()),
    };
    check_peer(&socket)?;
    let mut challenge = [0u8; 32];
    timeout(IO_TIMEOUT, socket.read_exact(&mut challenge))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    let delivery = matches!(command, Command::Notify { .. });
    // A lost acknowledgement after dispatch is not permission to send a second message.
    let lost_reply = || if delivery { laravel::abort(504) } else { unavailable() };
    let encrypted = crypt::encrypt(Request {
        progress: progress.is_some(),
        owner,
        command,
        challenge,
    })?;
    if encrypted.len() > REQUEST_LIMIT {
        return Err(laravel::abort(422));
    }
    write_frame(&mut socket, encrypted.as_bytes())
        .await
        .map_err(|_| lost_reply())?;
    // Each frame is evidence of progress. Large archives can take many minutes.
    let (status, bytes) = loop {
        let receive = timeout(FIRST_REPLY, async {
            let status = socket.read_u16().await?;
            let bytes = read_frame(&mut socket, if status == 102 { 256 } else { RESPONSE_LIMIT }).await?;
            Ok::<_, laravel::Error>((status, bytes))
        });
        let (status, bytes) = if let Some(report) = progress {
            tokio::select! {
                result = receive => result,
                _ = report.closed() => return Err(laravel::abort(499)),
            }
        } else {
            receive.await
        }
        .map_err(|_| laravel::abort(504))?
        .map_err(|_| lost_reply())?;
        if status != 102 {
            break (status, bytes);
        }
        let report = progress.ok_or_else(unavailable)?;
        let _ = report.try_send(serde_json::from_slice::<SyncStage>(&bytes)?);
    };
    if status != 200 {
        return Err(laravel::abort_with(
            status,
            String::from_utf8_lossy(&bytes).into_owned(),
        ));
    }
    Ok(Some((
        serde_json::from_slice(&bytes).map_err(|_| lost_reply())?,
        socket,
    )))
}

pub(crate) async fn request<T: DeserializeOwned>(owner: i64, command: Command) -> laravel::Result<Option<T>> {
    request_reporting(owner, command, None).await
}

pub(crate) async fn request_reporting<T: DeserializeOwned>(
    owner: i64,
    command: Command,
    progress: Option<&SyncReporter>,
) -> laravel::Result<Option<T>> {
    Ok(exchange(owner, command, progress).await?.map(|(value, _)| value))
}

pub(crate) async fn stream(
    owner: i64,
    document: i64,
    range: Option<&str>,
) -> laravel::Result<Option<(StreamRangeOutput, Option<Chunks>)>> {
    let Some((output, socket)) = exchange::<StreamRangeOutput>(
        owner,
        Command::Stream {
            document,
            range: range.map(str::to_owned),
        },
        None,
    )
    .await?
    else {
        return Ok(None);
    };
    receive_stream(output, socket).await.map(Some)
}

async fn receive_stream(
    mut output: StreamRangeOutput,
    mut socket: UnixStream,
) -> laravel::Result<(StreamRangeOutput, Option<Chunks>)> {
    if output.status_code == 416 {
        return Ok((output, None));
    }
    let length = output
        .end_inclusive
        .checked_sub(output.start)
        .and_then(|n| n.checked_add(1))
        .ok_or_else(unavailable)?;
    output.bytes = timeout(IO_TIMEOUT, read_frame(&mut socket, CHUNK_LIMIT))
        .await
        .map_err(|_| unavailable())??;
    let mut left = length.checked_sub(output.bytes.len() as u64).ok_or_else(unavailable)?;
    if left == 0 {
        return Ok((output, None));
    }
    let (tx, rx) = mpsc::channel(2);
    laravel::task::spawn(async move {
        while left > 0 {
            let read = tokio::select! {
                _ = tx.closed() => break,
                result = timeout(FIRST_REPLY, read_frame(&mut socket, CHUNK_LIMIT)) => result,
            };
            let chunk = match read {
                Ok(Ok(chunk)) if chunk.len() as u64 <= left => chunk,
                _ => {
                    let _ = timeout(IO_TIMEOUT, tx.send(Err(unavailable()))).await;
                    break;
                }
            };
            left -= chunk.len() as u64;
            if !matches!(timeout(IO_TIMEOUT, tx.send(Ok(chunk))).await, Ok(Ok(()))) {
                break;
            }
        }
    });
    Ok((output, Some(rx)))
}

struct Reply {
    metadata: Vec<u8>,
    body: Option<(Vec<u8>, Option<Chunks>)>,
}
impl Reply {
    fn json(value: impl Serialize) -> laravel::Result<Self> {
        Ok(Self {
            metadata: serde_json::to_vec(&value)?,
            body: None,
        })
    }
}

async fn dispatch(pool: &SessionPool, request: Request, progress: Option<SyncReporter>) -> laravel::Result<Reply> {
    let owner = request.owner;
    let actor = discovery::broker_actor(owner).await?;
    match request.command {
        Command::Dialogs { session, query } => {
            Reply::json(discovery::list_session_dialogs(&actor, session, query).await?)
        }
        Command::History { session, query } => {
            Reply::json(discovery::list_session_messages(&actor, session, query).await?)
        }
        Command::Sync {
            chat,
            session,
            full,
            limit,
            playlist_id,
        } => Reply::json(
            library::sync_chat_live_reporting(&actor, chat, session, full, limit, playlist_id, progress.as_ref())
                .await?,
        ),
        Command::Refresh { document } => Reply::json(discovery::refresh_document_reference(&actor, document).await?),
        Command::Stream { document, range } => {
            let (output, chunks) = discovery::stream_document_range(&actor, document, range.as_deref(), false).await?;
            let mut reply = Reply::json(&output)?;
            if !output.bytes.is_empty() {
                reply.body = Some((output.bytes, chunks));
            }
            Ok(reply)
        }
        Command::Create {
            session,
            kind,
            title,
            about,
        } => {
            super::super::actions::connections::require_verified_owner(&actor).await?;
            Reply::json(
                LiveDestinationCreator
                    .create_destination(owner, session, &kind, &title, &about)
                    .await?,
            )
        }
        Command::IsShared { session } => Reply::json(session_manager::is_shared(owner, session).await?),
        Command::Retire { session } => {
            pool.retire((owner, session)).await?;
            Reply::json(())
        }
        Command::Inbox { account } => {
            pairing_receiver::receive_for_owner(account, Some(owner)).await?;
            Reply::json(())
        }
        Command::Notify {
            session,
            message,
            direct,
        } => {
            crate::domains::identity::system_messaging::deliver_claimed(owner, session, message, direct).await?;
            Reply::json(())
        }
    }
}

async fn serve(
    mut socket: UnixStream,
    pool: Arc<SessionPool>,
    mut shutdown: watch::Receiver<()>,
) -> laravel::Result<()> {
    check_peer(&socket)?;
    let mut challenge = [0u8; 32];
    getrandom::fill(&mut challenge).map_err(|_| unavailable())?;
    timeout(IO_TIMEOUT, socket.write_all(&challenge))
        .await
        .map_err(|_| unavailable())??;
    let frame = timeout(IO_TIMEOUT, read_frame(&mut socket, REQUEST_LIMIT))
        .await
        .map_err(|_| unavailable())??;
    let request: Request = crypt::decrypt(std::str::from_utf8(&frame)?)?;
    if request.challenge != challenge || request.owner <= 0 {
        return Err(laravel::abort(403));
    }
    let cancellable = matches!(request.command, Command::Dialogs { .. } | Command::Stream { .. });
    let response = if request.progress && matches!(request.command, Command::Sync { .. }) {
        let (tx, rx) = mpsc::channel(8);
        let job = pool.scope(dispatch(&pool, request, Some(tx)));
        let forward = async {
            let mut rx = rx;
            let mut extra = [0];
            loop {
                let stage = tokio::select! {
                    _ = shutdown.changed() => return Err(unavailable()),
                    _ = socket.read(&mut extra) => return Err(unavailable()),
                    stage = rx.recv() => stage,
                };
                let Some(stage) = stage else { break };
                socket.write_u16(102).await?;
                write_frame(&mut socket, &serde_json::to_vec(&stage)?).await?;
            }
            Ok::<_, laravel::Error>(())
        };
        // Losing a progress listener must not replay or interrupt a library write.
        let (result, sent) = tokio::join!(job, forward);
        sent?;
        result
    } else if cancellable {
        let mut extra = [0];
        tokio::select! {
            _ = shutdown.changed() => return Ok(()),
            _ = socket.read(&mut extra) => return Ok(()),
            result = pool.scope(dispatch(&pool, request, None)) => result,
        }
    } else {
        pool.scope(dispatch(&pool, request, None)).await
    };
    let reply = match response {
        Ok(reply) if reply.metadata.len() <= RESPONSE_LIMIT => reply,
        other => {
            let error = other.err().unwrap_or_else(unavailable);
            let status = error.status().as_u16();
            let label = super::discovery::public_error(&error);
            socket.write_u16(status).await?;
            return write_frame(&mut socket, label.as_bytes()).await;
        }
    };
    socket.write_u16(200).await?;
    write_frame(&mut socket, &reply.metadata).await?;
    if let Some((first, Some(mut chunks))) = reply.body {
        write_frame(&mut socket, &first).await?;
        let mut extra = [0];
        loop {
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = socket.read(&mut extra) => break,
                chunk = chunks.recv() => match chunk {
                    Some(data) => write_frame(&mut socket, &data?).await?,
                    None => break,
                }
            }
        }
    } else if let Some((first, None)) = reply.body {
        write_frame(&mut socket, &first).await?;
    }
    Ok(())
}

pub(crate) struct Broker {
    stop: watch::Sender<()>,
    task: tokio::task::JoinHandle<laravel::Result<()>>,
}
impl Broker {
    // The caller retains the spool supervisor lock for the listener's entire lifetime.
    pub(crate) fn start(spool: &Spool, pool: Arc<SessionPool>) -> laravel::Result<Self> {
        let path = spool.telegram_socket();
        if let Ok(meta) = std::fs::symlink_metadata(&path) {
            if !meta.file_type().is_socket() || meta.uid() != rustix::process::geteuid().as_raw() {
                return Err(unavailable());
            }
            std::fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let (stop, mut rx) = watch::channel(());
        let root = spool.clone();
        let task = laravel::task::spawn(async move {
            let _root = root;
            let mut calls = FuturesUnordered::new();
            let mut reap = tokio::time::interval(Duration::from_secs(2));
            let mut maintenance = FuturesUnordered::new();
            loop {
                tokio::select! {
                    _ = rx.changed() => break,
                    accepted = listener.accept(), if calls.len() < MAX_CALLS => {
                        match accepted {
                            Ok((socket, _)) => calls.push(laravel::task::spawn(serve(socket, pool.clone(), rx.clone()))),
                            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                        }
                    }
                    Some(result) = calls.next(), if !calls.is_empty() => {
                        if result.is_err() {
                            tracing::warn!("Telegram socket task failed");
                        }
                    }
                    _ = reap.tick(), if maintenance.is_empty() => {
                        let sessions=pool.clone();
                        maintenance.push(async move { sessions.drain(false).await });
                    }
                    Some(result) = maintenance.next(), if !maintenance.is_empty() => {
                        if result.is_err() {
                            tracing::warn!("Telegram idle sender could not drain");
                        }
                    }
                }
            }
            drop(listener);
            let _ = std::fs::remove_file(path);
            while maintenance.next().await.is_some() {}
            while calls.next().await.is_some() {}
            Ok(())
        });
        Ok(Self { stop, task })
    }
    pub(crate) async fn shutdown(self) -> laravel::Result<()> {
        let _ = self.stop.send(());
        self.task.await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> StreamRangeOutput {
        StreamRangeOutput {
            status_code: 206,
            filename: "fixture.mp3".into(),
            mime_type: "audio/mpeg".into(),
            total_size: 64,
            start: 8,
            end_inclusive: 15,
            bytes: vec![],
            refreshed_reference: false,
        }
    }

    #[laravel::test(app = crate::testing::create)]
    async fn range_handoff_streams_in_order_and_rejects_truncated_or_oversize_frames() -> laravel::Result<()> {
        let (mut server, client) = UnixStream::pair()?;
        write_frame(&mut server, b"abc").await?;
        let (first, chunks) = receive_stream(range(), client).await?;
        assert_eq!(first.bytes, b"abc");
        let mut chunks = chunks.unwrap();
        write_frame(&mut server, b"defgh").await?;
        assert_eq!(chunks.recv().await.unwrap()?, b"defgh");
        assert!(chunks.recv().await.is_none());

        let (mut server, client) = UnixStream::pair()?;
        write_frame(&mut server, b"abc").await?;
        drop(server);
        let (_, chunks) = receive_stream(range(), client).await?;
        assert!(chunks.unwrap().recv().await.unwrap().is_err());

        let (mut server, client) = UnixStream::pair()?;
        server.write_u32(CHUNK_LIMIT as u32 + 1).await?;
        assert!(receive_stream(range(), client).await.is_err());
        let (mut server, client) = UnixStream::pair()?;
        write_frame(&mut server, b"123456789").await?;
        assert!(receive_stream(range(), client).await.is_err());
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn closing_playback_releases_the_socket_before_another_chunk_arrives() -> laravel::Result<()> {
        let (mut server, client) = UnixStream::pair()?;
        write_frame(&mut server, b"abc").await?;
        let (_, chunks) = receive_stream(range(), client).await?;
        drop(chunks);
        assert_eq!(timeout(Duration::from_secs(2), server.read(&mut [0])).await??, 0);
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn request_is_bound_to_its_socket_before_dispatch() -> laravel::Result<()> {
        let (server, mut client) = UnixStream::pair()?;
        let (_stop, rx) = watch::channel(());
        let task = laravel::task::spawn(serve(server, Arc::new(SessionPool::default()), rx));
        let mut challenge = [0u8; 32];
        client.read_exact(&mut challenge).await?;
        challenge[0] ^= 1;
        let request = crypt::encrypt(Request {
            progress: false,
            owner: 1,
            command: Command::Retire { session: 1 },
            challenge,
        })?;
        write_frame(&mut client, request.as_bytes()).await?;
        assert_eq!(task.await?.unwrap_err().status().as_u16(), 403);
        Ok(())
    }

    #[test]
    fn sync_command_round_trips_playlist_id_and_defaults_to_none() -> serde_json::Result<()> {
        let with_playlist = Command::Sync {
            chat: 12,
            session: Some(3),
            full: false,
            limit: Some(50),
            playlist_id: Some(77),
        };
        let encoded = serde_json::to_value(&with_playlist)?;
        assert_eq!(encoded["Sync"]["playlist_id"], serde_json::json!(77));
        let decoded: Command = serde_json::from_value(encoded)?;
        match decoded {
            Command::Sync { playlist_id, .. } => assert_eq!(playlist_id, Some(77)),
            _ => panic!("expected Sync command"),
        }

        let legacy: Command = serde_json::from_value(serde_json::json!({
            "Sync": { "chat": 12, "session": 3, "full": false, "limit": null }
        }))?;
        match legacy {
            Command::Sync { playlist_id, .. } => assert_eq!(playlist_id, None),
            _ => panic!("expected Sync command"),
        }
        Ok(())
    }
}
