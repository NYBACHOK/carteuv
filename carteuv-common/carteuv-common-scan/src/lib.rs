//! UDP `MAVLink` autodetection.
//!
//! GCS connections are normally `udpin` sockets on one of the well-known
//! `MAVLink` ports. We briefly bind the candidate ports and look for a valid
//! `MAVLink` frame before handing the winning port to the real connection.

use std::time::Duration;

use carteuv_core::{ScanPort, ScanResult};
use tokio::{net::UdpSocket, task::JoinSet, time::Instant};

// Default MAVLink streams publish a heartbeat at 1 Hz, so a 2 s window is
// enough to catch at least one frame for detection.
const SCAN_TIMEOUT: Duration = Duration::from_secs(2);
const CANDIDATE_PORTS: &[u16] = &[
    14440, 14441, 14540, 14541, 14542, 14543, 14544, 14545, 14546, 14547, 14548, 14549, 14550,
    14551, 14552, 14553, 14554, 14555, 14556, 14557, 14558, 14559, 14560, 14565, 14570, 14580,
    14590,
];

pub async fn scan_ports() -> ScanResult {
    let mut tasks = JoinSet::new();

    for &port in CANDIDATE_PORTS {
        tasks.spawn(scan_one(port));
    }

    let mut ports = Vec::new();

    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Some(port)) => ports.push(port),
            Ok(None) => {}
            Err(error) => tracing::debug!(error = ?error, "MAVLink port scan task failed"),
        }
    }

    ports.sort_by_key(|port| port.port);
    ScanResult { ports }
}

async fn scan_one(port: u16) -> Option<ScanPort> {
    let socket = match UdpSocket::bind(("0.0.0.0", port)).await {
        Ok(socket) => socket,
        Err(error) => {
            if error.kind() == std::io::ErrorKind::AddrInUse {
                tracing::debug!(port, error = ?error, "UDP scan skipped, port already in use");
            } else {
                tracing::warn!(port, error = ?error, "UDP scan bind failed");
            }
            return None;
        }
    };
    let deadline = Instant::now() + SCAN_TIMEOUT;
    let mut buffer = [0_u8; 4096];

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }

        let received = tokio::time::timeout(remaining, socket.recv_from(&mut buffer)).await;

        match received {
            Ok(Ok((length, _peer))) => {
                if let Some(system_id) = mavlink_system_id(&buffer[..length]) {
                    return Some(ScanPort {
                        port,
                        url: format!("udpin:0.0.0.0:{port}"),
                        system_id: Some(system_id),
                    });
                }
            }
            Ok(Err(error)) => {
                tracing::debug!(port, error = ?error, "UDP scan receive failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(_) => return None,
        }
    }
}

/// Heuristic frame check used only to find candidate UDP ports.
///
/// This validates the magic byte, frame length and reserved system id. The
/// resulting port is immediately handed to the real `MAVLink` connection, which
/// performs full framing/CRC validation before any message reaches the core.
fn mavlink_system_id(packet: &[u8]) -> Option<u8> {
    let system_id = match packet {
        [
            0xFE,
            payload_len,
            _seq,
            system_id,
            _component_id,
            _message_id,
            ..,
        ] if usize::from(*payload_len) + 8 <= packet.len() => *system_id,
        [
            0xFD,
            payload_len,
            _incompat,
            _compat,
            _seq,
            system_id,
            _component_id,
            ..,
        ] if usize::from(*payload_len) + 12 <= packet.len() => *system_id,
        _ => return None,
    };

    (system_id != 0).then_some(system_id)
}
