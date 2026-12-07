use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use serde::{Deserialize, Serialize};

use crate::MeshResult;

/// LocalSend-inspired lightweight UDP multicast LAN discovery beacon.
/// Used to advertise/discover RoxiFile Mesh devices on the same Wi-Fi/LAN without routing
/// discovery probes over the central server. Multicast port is user-configurable and optional.
pub const DEFAULT_LAN_MULTICAST_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 77, 88)), 53318);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanPeerBeacon {
    pub protocol: String,
    pub device_id: i64,
    pub device_name: String,
    pub platform: String,
    pub tcp_port: u16,
    pub iroh_node_id: Option<String>,
}

impl LanPeerBeacon {
    pub fn new(device_id: i64, device_name: String, platform: String, tcp_port: u16) -> Self {
        Self {
            protocol: "roxifile-mesh-lan/1".to_owned(),
            device_id,
            device_name,
            platform,
            tcp_port,
            iroh_node_id: None,
        }
    }

    pub fn encode(&self) -> MeshResult<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let beacon: Self = serde_json::from_slice(bytes).ok()?;
        if beacon.protocol != "roxifile-mesh-lan/1" || beacon.tcp_port == 0 || beacon.device_id <= 0 {
            return None;
        }
        Some(beacon)
    }
}

/// Discovers the best non-loopback local IPv4 address for direct LAN hints using a
/// connectionless UDP socket connect trick (no packets sent). Falls back to 127.0.0.1 if offline.
pub fn detect_lan_ip_hint() -> IpAddr {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return IpAddr::V4(Ipv4Addr::LOCALHOST);
    };
    if sock.connect("192.0.2.1:80").is_ok()
        && let Ok(local) = sock.local_addr()
        && !local.ip().is_loopback()
        && !local.ip().is_unspecified()
    {
        return local.ip();
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beacon_roundtrip_and_rejection() {
        let b = LanPeerBeacon::new(42, "Laptop".to_owned(), "linux".to_owned(), 41820);
        let raw = b.encode().unwrap();
        assert_eq!(LanPeerBeacon::decode(&raw), Some(b));
        assert_eq!(LanPeerBeacon::decode(b"{\"protocol\":\"bad\"}"), None);
    }
}
