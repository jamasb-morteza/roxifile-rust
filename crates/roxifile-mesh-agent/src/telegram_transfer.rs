use base64::Engine;
use roxifile_mesh_core::telegram_files::{Target, open_source};
use roxifile_mesh_core::{
    MeshError, MeshResult,
    client::{MeshControlClient, TelegramMeshTransfer, TelegramMeshTransferAction, TelegramMeshTransferReply},
    confined_fs::{ConfinedRoot, RootRegistry, hex_lower},
};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const CHUNK: usize = 512 * 1024;
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

pub async fn poll_and_process(client: &MeshControlClient, bearer: &str, roots: &RootRegistry) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let _reset = Reset;
    match client.pending_telegram_mesh_transfers(bearer).await {
        Ok(transfers) => {
            for transfer in transfers {
                match process_one(client, bearer, roots, &transfer).await {
                    Ok(()) => break,
                    Err(MeshError::PathViolation(_) | MeshError::ChecksumMismatch { .. }) => {
                        let _ = client
                            .telegram_mesh_transfer_action(
                                bearer,
                                transfer.id,
                                &message(&transfer, "failed", transfer.offset),
                            )
                            .await;
                    }
                    Err(_) => eprintln!(
                        "Telegram/Mesh transfer {} deferred. Retrying on a later heartbeat.",
                        transfer.id
                    ),
                }
            }
        }
        Err(_) => eprintln!("Telegram/Mesh transfer poll failed. Will retry."),
    }
}

async fn process_one(
    client: &MeshControlClient,
    bearer: &str,
    roots: &RootRegistry,
    t: &TelegramMeshTransfer,
) -> MeshResult<()> {
    let root = roots.get(t.root_id).await?;
    #[cfg(target_os = "linux")]
    if root.pin().identity_label() != t.root_identity {
        return Err(MeshError::Protocol("shared root identity changed".into()));
    }
    let manifest = client.manifest(bearer).await?;
    let granted = manifest
        .roots
        .iter()
        .find(|r| r.id.parse::<i64>().ok() == Some(t.root_id) && r.available)
        .ok_or(MeshError::RootUnavailable(t.root_id))?;
    match t.direction.as_str() {
        "to_mesh" if granted.allow_write => receive_to_mesh(client, bearer, t, &root).await,
        "to_telegram" if granted.allow_read => send_to_telegram(client, bearer, t, &root).await,
        _ => Err(MeshError::Protocol(
            "transfer direction or root permission denied".into(),
        )),
    }
}

fn message(t: &TelegramMeshTransfer, action: &str, offset: i64) -> TelegramMeshTransferAction {
    TelegramMeshTransferAction {
        request_id: t.request_id.clone(),
        root_identity: t.root_identity.clone(),
        action: action.to_owned(),
        offset,
        size_bytes: None,
        sha256: None,
        data: None,
    }
}

// Keep the same descriptor, offset and body across transient admission failures.
async fn exchange_chunk(
    client: &MeshControlClient,
    bearer: &str,
    id: i64,
    root: &ConfinedRoot,
    chunk: &TelegramMeshTransferAction,
) -> MeshResult<TelegramMeshTransferReply> {
    let mut delay = 1;
    loop {
        root.ensure_available()?;
        match client.telegram_mesh_transfer_action(bearer, id, chunk).await {
            Err(MeshError::ControlPlane { status: 429, .. }) if delay <= 8 => {
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                delay *= 2;
            }
            result => return result,
        }
    }
}

async fn receive_to_mesh(
    client: &MeshControlClient,
    bearer: &str,
    t: &TelegramMeshTransfer,
    root: &ConfinedRoot,
) -> MeshResult<()> {
    if t.size_bytes <= 0 || !(0..=t.size_bytes).contains(&t.offset) || t.sha256.is_none() {
        return Err(MeshError::Protocol("invalid transfer size or offset".into()));
    }
    let mut target = Target::open(
        root,
        &t.path,
        &t.request_id,
        t.publish_authorized && t.offset == t.size_bytes,
    )?;
    if let Some(file) = target.stage() {
        let mut offset = i64::try_from(file.metadata().await?.len())
            .map_err(|_| MeshError::Protocol("oversize staging file".into()))?;
        if offset > t.size_bytes {
            return Err(MeshError::PathViolation(
                "staging file exceeds the transfer size".into(),
            ));
        }
        // A crash or ENOSPC may persist an unacknowledged tail. The server cursor
        // is authoritative, so discard only bytes beyond that cursor and replay them.
        if offset > t.offset {
            file.set_len(t.offset as u64).await?;
            file.sync_all().await?;
            offset = t.offset;
        }
        file.seek(std::io::SeekFrom::Start(offset as u64)).await?;
        while offset < t.size_bytes {
            let reply = exchange_chunk(client, bearer, t.id, root, &message(t, "read", offset)).await?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(reply.data.ok_or_else(|| MeshError::Protocol("missing chunk".into()))?)
                .map_err(|_| MeshError::Protocol("invalid chunk".into()))?;
            if bytes.is_empty()
                || bytes.len() > CHUNK
                || reply.offset != offset + bytes.len() as i64
                || reply.offset > t.size_bytes
            {
                return Err(MeshError::Protocol("invalid transfer boundary".into()));
            }
            file.write_all(&bytes).await?;
            file.sync_data().await?;
            offset = reply.offset;
        }
        file.sync_all().await?;
        let proof = readback(file, t, "publish").await?;
        let ack = client.telegram_mesh_transfer_action(bearer, t.id, &proof).await?;
        if ack.offset != t.size_bytes {
            return Err(MeshError::Protocol("missing publication authorization".into()));
        }
    }
    let mut published = target.publish(root, &t.path).await?;
    let receipt = readback(&mut published, t, "receipt").await?;
    client.telegram_mesh_transfer_action(bearer, t.id, &receipt).await?;
    Ok(())
}

async fn readback(file: &mut File, t: &TelegramMeshTransfer, action: &str) -> MeshResult<TelegramMeshTransferAction> {
    let (size, digest) = hash_file(file).await?;
    if size != t.size_bytes as u64 || t.sha256.as_deref() != Some(digest.as_str()) {
        return Err(MeshError::ChecksumMismatch {
            expected: t.sha256.clone().unwrap_or_default(),
            actual: digest,
        });
    }
    let mut receipt = message(t, action, size as i64);
    receipt.size_bytes = Some(size as i64);
    receipt.sha256 = Some(digest);
    Ok(receipt)
}

async fn send_to_telegram(
    client: &MeshControlClient,
    bearer: &str,
    t: &TelegramMeshTransfer,
    root: &ConfinedRoot,
) -> MeshResult<()> {
    let mut file = open_source(root, &t.path)?;
    let size = file.metadata().await?.len();
    if size == 0 || size > 4000 * CHUNK as u64 || t.offset < 0 || t.offset as u64 >= size {
        return Err(MeshError::PathViolation("unsupported source size or offset".into()));
    }
    let (actual_size, digest) = hash_file(&mut file).await?;
    if size != actual_size
        || (t.size_bytes > 0 && size != t.size_bytes as u64)
        || t.sha256.as_ref().is_some_and(|expected| expected != &digest)
    {
        return Err(MeshError::ChecksumMismatch {
            expected: t.sha256.clone().unwrap_or_default(),
            actual: digest,
        });
    }
    let mut offset = t.offset as u64;
    file.seek(std::io::SeekFrom::Start(offset)).await?;
    let mut buffer = vec![0; CHUNK];
    while offset < size {
        root.ensure_available()?;
        let count = (size - offset).min(CHUNK as u64) as usize;
        file.read_exact(&mut buffer[..count]).await?;
        let mut chunk = message(t, "write", offset as i64);
        chunk.size_bytes = Some(size as i64);
        chunk.sha256 = Some(digest.clone());
        chunk.data = Some(base64::engine::general_purpose::STANDARD.encode(&buffer[..count]));
        let reply = exchange_chunk(client, bearer, t.id, root, &chunk).await?;
        offset += count as u64;
        if reply.offset != offset as i64 {
            return Err(MeshError::Protocol("server acknowledged invalid offset".into()));
        }
    }
    Ok(())
}

async fn hash_file(file: &mut File) -> MeshResult<(u64, String)> {
    file.rewind().await?;
    let mut buf = vec![0; CHUNK];
    let mut hash = Sha256::new();
    let mut size = 0;
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hash.update(&buf[..n]);
    }
    Ok((size, hex_lower(&hash.finalize())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxifile_mesh_core::telegram_files::Target;
    use serde_json::{Value, json};
    use std::os::unix::fs::symlink;
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        net::TcpListener,
    };

    fn job(root: &ConfinedRoot, bytes: &[u8]) -> TelegramMeshTransfer {
        TelegramMeshTransfer {
            id: 7,
            request_id: "b11cbebc-9c85-4447-9ae5-4c13fdce492d".to_owned(),
            root_id: root.root_id,
            root_identity: root.pin().identity_label(),
            direction: "to_mesh".into(),
            path: "folder/file.bin".into(),
            size_bytes: bytes.len() as i64,
            sha256: Some(hex_lower(&Sha256::digest(bytes))),
            offset: 0,
            publish_authorized: false,
        }
    }

    // Exercise the production HTTP client, including the real process session header.
    async fn fixture(
        requests: Vec<(&'static str, usize, Value)>,
    ) -> (MeshControlClient, tokio::task::JoinHandle<Vec<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client =
            MeshControlClient::new_with_process_session(format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let mut received = Vec::new();
            for (action, offset, reply) in requests {
                let (socket, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).await.unwrap(), 0);
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.starts_with("post /api/v1/mesh/telegram-transfers/7 "));
                assert!(headers.contains("authorization: bearer fixture"));
                assert!(headers.contains("x-roxifile-session: "));
                let length = headers
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let mut data = vec![0; length];
                reader.read_exact(&mut data).await.unwrap();
                let body: Value = serde_json::from_slice(&data).unwrap();
                assert_eq!(body["action"], action);
                assert_eq!(body["offset"], offset);
                received.push(body);
                let status = if reply["backpressure"] == true {
                    "429 Too Many Requests"
                } else {
                    "200 OK"
                };
                let payload = reply.to_string();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                reader.get_mut().write_all(response.as_bytes()).await.unwrap();
            }
            received
        });
        (client, server)
    }

    #[tokio::test]
    async fn interrupted_receive_resumes_publishes_and_retries_lost_receipt() -> MeshResult<()> {
        let temp = tempfile::tempdir()?;
        let root = ConfinedRoot::open(11, temp.path())?;
        let bytes: Vec<u8> = (0..CHUNK * 4 + 13).map(|i| (i % 239) as u8).collect();
        let mut t = job(&root, &bytes);
        let split = CHUNK * 2 + 17;
        let mut partial = Target::open(&root, &t.path, &t.request_id, false)?;
        partial.stage().unwrap().write_all(&bytes[..split + 7]).await?;
        partial.stage().unwrap().sync_all().await?;
        drop(partial);
        t.offset = split as i64;
        let len = bytes.len();
        let mut responses = vec![("read", split, json!({"backpressure":true}))];
        let mut offset = split;
        while offset < len {
            let end = (offset + CHUNK).min(len);
            responses.push((
                "read",
                offset,
                json!({"offset":end,"data":base64::engine::general_purpose::STANDARD.encode(&bytes[offset..end])}),
            ));
            offset = end;
        }
        responses.extend([
            ("publish", len, json!({"offset":len})),
            ("receipt", len, json!({"offset":len})),
            ("receipt", len, json!({"offset":len})),
        ]);
        let (client, server) = fixture(responses).await;
        receive_to_mesh(&client, "fixture", &t, &root).await?;
        assert_eq!(tokio::fs::read(temp.path().join(&t.path)).await?, bytes);
        t.offset = len as i64;
        t.publish_authorized = true;
        receive_to_mesh(&client, "fixture", &t, &root).await?;
        let messages = server.await.unwrap();
        assert_eq!(messages[0], messages[1]);
        let receipts = &messages[messages.len() - 2..];
        assert_eq!(receipts[0]["sha256"], t.sha256.unwrap());
        assert_eq!(receipts[0], receipts[1]);
        Ok(())
    }

    #[tokio::test]
    async fn sender_restarts_at_confirmed_offset_and_refuses_changed_source() -> MeshResult<()> {
        let temp = tempfile::tempdir()?;
        let root = ConfinedRoot::open(11, temp.path())?;
        let bytes: Vec<_> = (0..CHUNK * 9 + 20).map(|i| (i % 251) as u8).collect();
        let mut t = job(&root, &bytes);
        t.direction = "to_telegram".to_string();
        t.offset = (CHUNK * 8) as i64;
        std::fs::create_dir(temp.path().join("folder"))?;
        std::fs::write(temp.path().join(&t.path), &bytes)?;
        let mut requests = vec![("write", CHUNK * 8, json!({"backpressure":true}))];
        let mut offset = CHUNK * 8;
        while offset < bytes.len() {
            let end = (offset + CHUNK).min(bytes.len());
            requests.push(("write", offset, json!({"offset":end})));
            offset = end;
        }
        let (client, server) = fixture(requests).await;
        send_to_telegram(&client, "fixture", &t, &root).await?;
        let messages = server.await.unwrap();
        assert!(messages[0] == messages[1]);
        let sent: Vec<u8> = messages[1..]
            .iter()
            .flat_map(|m| {
                base64::engine::general_purpose::STANDARD
                    .decode(m["data"].as_str().unwrap())
                    .unwrap()
            })
            .collect();
        assert!(sent == bytes[t.offset as usize..]);
        std::fs::write(temp.path().join(&t.path), vec![7; bytes.len()])?;
        assert!(matches!(
            send_to_telegram(&client, "fixture", &t, &root).await,
            Err(MeshError::ChecksumMismatch { .. })
        ));
        Ok(())
    }

    #[tokio::test]
    async fn symlinks_changed_parents_and_destination_collisions_fail_closed() -> MeshResult<()> {
        let temp = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let root = ConfinedRoot::open(11, temp.path())?;
        let t = job(&root, b"target");
        symlink(outside.path(), temp.path().join("escape"))?;
        assert!(Target::open(&root, "escape/file", &t.request_id, false).is_err());
        assert!(open_source(&root, "escape/file").is_err());
        let stage = Target::open(&root, &t.path, &t.request_id, false)?;
        std::fs::write(temp.path().join(&t.path), b"existing")?;
        assert!(stage.publish(&root, &t.path).await.is_err());
        assert_eq!(std::fs::read(temp.path().join(&t.path))?, b"existing");
        std::fs::rename(temp.path().join("folder"), temp.path().join("old"))?;
        symlink(outside.path(), temp.path().join("folder"))?;
        assert!(stage.publish(&root, &t.path).await.is_err());
        assert!(!outside.path().join("file.bin").exists());
        Ok(())
    }
}
