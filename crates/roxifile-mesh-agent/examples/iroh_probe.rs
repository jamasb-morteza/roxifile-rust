use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};

use clap::{Parser, Subcommand};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, endpoint::presets};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const ALPN: &[u8] = b"roxifile/transport-probe/1";
const CHUNK: usize = 64 * 1024;
const CHUNKS: usize = 128;
const BYTES: usize = CHUNK * CHUNKS;
const DEADLINE: Duration = Duration::from_secs(60);

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    mode: Mode,
}

#[derive(Subcommand)]
enum Mode {
    Local,
    Send {
        #[arg(long, default_value = "127.0.0.1:0")]
        bind: SocketAddr,
    },
    Receive {
        #[arg(long, default_value = "127.0.0.1:0")]
        bind: SocketAddr,
    },
}

async fn endpoint(bind: SocketAddr) -> Result<Endpoint> {
    if bind.ip().is_unspecified() {
        return Err("select an explicit local interface address".into());
    }
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr(bind)?
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?)
}

fn address(ep: &Endpoint) -> EndpointAddr {
    EndpointAddr::new(ep.id()).with_ip_addr(ep.bound_sockets()[0])
}

fn fixture(index: usize, buf: &mut [u8]) {
    for (offset, byte) in buf.iter_mut().enumerate() {
        *byte = ((index * 31 + offset * 17) ^ (offset >> 8)) as u8;
    }
}

async fn send_probe(ep: &Endpoint, peer: EndpointAddr, chunks: usize) -> Result<[u8; 32]> {
    let conn = ep.connect(peer, ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    let mut buffer = vec![0; CHUNK];
    let mut hash = Sha256::new();
    for index in 0..chunks {
        fixture(index, &mut buffer);
        send.write_all(&buffer).await?;
        hash.update(&buffer);
    }
    send.finish()?;
    let expected: [u8; 32] = hash.finalize().into();
    let receipt = recv.read_to_end(32).await?;
    if receipt != expected {
        return Err("receiver digest mismatch".into());
    }
    conn.close(0u32.into(), b"probe complete");
    Ok(expected)
}

async fn receive_probe(ep: &Endpoint, expected_peer: EndpointId) -> Result<[u8; 32]> {
    let incoming = ep.accept().await.ok_or("endpoint closed")?;
    let conn = incoming.await?;
    if conn.remote_id() != expected_peer {
        conn.close(1u32.into(), b"peer not authorized");
        return Err("peer not authorized".into());
    }
    let (mut send, mut recv) = conn.accept_bi().await?;
    let mut buffer = vec![0; CHUNK];
    let mut expected = vec![0; CHUNK];
    let mut hash = Sha256::new();
    for index in 0..CHUNKS {
        recv.read_exact(&mut buffer).await?;
        fixture(index, &mut expected);
        if buffer != expected {
            return Err("probe fixture mismatch".into());
        }
        hash.update(&buffer);
    }
    if recv.read(&mut buffer[..1]).await?.is_some() {
        return Err("oversized probe".into());
    }
    let digest: [u8; 32] = hash.finalize().into();
    send.write_all(&digest).await?;
    send.finish()?;
    conn.closed().await;
    Ok(digest)
}

async fn local() -> Result<[u8; 32]> {
    let sender = endpoint("127.0.0.1:0".parse()?).await?;
    let receiver = endpoint("127.0.0.1:0".parse()?).await?;
    let result = tokio::time::timeout(DEADLINE, async {
        let (sent, received) = tokio::join!(
            send_probe(&sender, address(&receiver), CHUNKS),
            receive_probe(&receiver, sender.id())
        );
        let digest = sent?;
        if digest != received? {
            return Err("peer digest mismatch".into());
        }
        Ok(digest)
    })
    .await;
    sender.close().await;
    receiver.close().await;
    result?
}

fn read_line(prompt: &str) -> Result<String> {
    println!("{prompt}");
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

#[tokio::main]
async fn main() -> Result<()> {
    let started = Instant::now();
    let digest = match Cli::parse().mode {
        Mode::Local => local().await?,
        Mode::Send { bind } => {
            let ep = endpoint(bind).await?;
            println!("Local endpoint: {}", serde_json::to_string(&address(&ep))?);
            let peer = serde_json::from_str(&read_line("Paste receiver endpoint JSON:")?)?;
            let result = tokio::time::timeout(DEADLINE, send_probe(&ep, peer, CHUNKS)).await;
            ep.close().await;
            result??
        }
        Mode::Receive { bind } => {
            let ep = endpoint(bind).await?;
            println!("Local endpoint: {}", serde_json::to_string(&address(&ep))?);
            let peer: EndpointAddr = serde_json::from_str(&read_line("Paste authorized sender endpoint JSON:")?)?;
            let result = tokio::time::timeout(DEADLINE, receive_probe(&ep, peer.id)).await;
            ep.close().await;
            result??
        }
    };
    println!(
        "Verified {BYTES} synthetic bytes, SHA-256={digest:02x?}, elapsed={:?}, relay=disabled",
        started.elapsed()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn direct_quic_fixture_has_matching_digest() {
        local().await.unwrap();
    }

    #[tokio::test]
    async fn unauthorized_peer_is_denied_before_payload() {
        let sender = endpoint("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let receiver = endpoint("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let authorized = endpoint("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let (sent, received) = tokio::time::timeout(DEADLINE, async {
            tokio::join!(
                sender.connect(address(&receiver), ALPN),
                receive_probe(&receiver, authorized.id())
            )
        })
        .await
        .unwrap();
        assert_eq!(received.unwrap_err().to_string(), "peer not authorized");
        if let Ok(conn) = sent {
            tokio::time::timeout(DEADLINE, conn.closed()).await.unwrap();
        }
        sender.close().await;
        receiver.close().await;
        authorized.close().await;
    }

    #[tokio::test]
    async fn truncated_stream_cannot_receive_success_receipt() {
        let sender = endpoint("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let receiver = endpoint("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let (sent, received) = tokio::time::timeout(DEADLINE, async {
            tokio::join!(
                send_probe(&sender, address(&receiver), 1),
                receive_probe(&receiver, sender.id())
            )
        })
        .await
        .unwrap();
        assert!(sent.is_err());
        assert!(received.is_err());
        sender.close().await;
        receiver.close().await;
    }
}
