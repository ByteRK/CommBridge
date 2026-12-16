//! Transport configuration received from the frontend.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Serial,
    TcpClient,
    TcpServer,
    Udp,
    UdpBroadcast,
    WsClient,
    WsServer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopBits {
    One,
    Two,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parity {
    None,
    Odd,
    Even,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowControl {
    None,
    Software,
    Hardware,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconnectConfig {
    pub enabled: bool,
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialConfig {
    pub port_name: String,
    pub baud_rate: u32,
    pub data_bits: u8,
    pub stop_bits: StopBits,
    pub parity: Parity,
    pub flow_control: FlowControl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TcpClientConfig {
    pub remote_host: String,
    pub remote_port: u16,
    pub reconnect: ReconnectConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TcpServerConfig {
    pub bind_address: String,
    pub listen_port: u16,
    /// `None` allows unlimited clients (normal TCP server). Forwarding
    /// passthrough may set `Some(1)` to keep the single-device rule.
    #[serde(default)]
    pub max_connections: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UdpConfig {
    pub bind_address: String,
    pub bind_port: u16,
    pub remote_host: String,
    pub remote_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UdpBroadcastConfig {
    pub bind_address: String,
    pub bind_port: u16,
    pub broadcast_address: String,
    pub broadcast_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsClientConfig {
    pub url: String,
    pub subprotocol: Option<String>,
    pub ping_interval_ms: u64,
    pub pong_timeout_ms: u64,
    pub reconnect: ReconnectConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WsServerConfig {
    pub bind_address: String,
    pub listen_port: u16,
    pub subprotocol: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TransportConfig {
    Serial(SerialConfig),
    TcpClient(TcpClientConfig),
    TcpServer(TcpServerConfig),
    Udp(UdpConfig),
    UdpBroadcast(UdpBroadcastConfig),
    WsClient(WsClientConfig),
    WsServer(WsServerConfig),
}

impl TransportConfig {
    pub fn kind(&self) -> TransportKind {
        match self {
            Self::Serial(_) => TransportKind::Serial,
            Self::TcpClient(_) => TransportKind::TcpClient,
            Self::TcpServer(_) => TransportKind::TcpServer,
            Self::Udp(_) => TransportKind::Udp,
            Self::UdpBroadcast(_) => TransportKind::UdpBroadcast,
            Self::WsClient(_) => TransportKind::WsClient,
            Self::WsServer(_) => TransportKind::WsServer,
        }
    }
}

/// Forwarding target for directed mode: a TCP client or a serial port. Server
/// mode uses a plain TCP server config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ForwardTarget {
    TcpClient(TcpClientConfig),
    Serial(SerialConfig),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum ForwardConfig {
    /// Bidirectional raw passthrough to one TCP client or one serial port.
    Directed { target: ForwardTarget },
    /// Bidirectional raw passthrough to the single device that connects to the
    /// TCP server.
    Server { target: TcpServerConfig },
}

impl ForwardConfig {
    pub fn to_transport_config(&self) -> TransportConfig {
        match self {
            Self::Directed { target } => match target {
                ForwardTarget::TcpClient(config) => TransportConfig::TcpClient(config.clone()),
                ForwardTarget::Serial(config) => TransportConfig::Serial(config.clone()),
            },
            Self::Server { target } => TransportConfig::TcpServer(target.clone()),
        }
    }

    /// Forwarding is supported from a serial port or a TCP client. A directed
    /// target may not be the same endpoint as the source channel.
    pub fn validate_against(&self, source: &TransportConfig) -> Result<(), String> {
        match source {
            TransportConfig::Serial(source_serial) => {
                if let Self::Directed {
                    target: ForwardTarget::Serial(target),
                } = self
                {
                    if source_serial
                        .port_name
                        .eq_ignore_ascii_case(&target.port_name)
                    {
                        return Err("转发目标串口不能与源串口相同".to_string());
                    }
                }
            }
            TransportConfig::TcpClient(source_client) => {
                if let Self::Directed {
                    target: ForwardTarget::TcpClient(target),
                } = self
                {
                    if source_client
                        .remote_host
                        .eq_ignore_ascii_case(&target.remote_host)
                        && source_client.remote_port == target.remote_port
                    {
                        return Err("转发目标不能与源 TCP 客户端相同".to_string());
                    }
                }
            }
            _ => return Err("仅串口和 TCP 客户端支持转发".to_string()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FlowControl, ForwardConfig, ForwardTarget, Parity, ReconnectConfig, SerialConfig,
        StopBits, TcpClientConfig, TransportConfig,
    };

    fn serial(port_name: &str) -> SerialConfig {
        SerialConfig {
            port_name: port_name.to_string(),
            baud_rate: 115200,
            data_bits: 8,
            stop_bits: StopBits::One,
            parity: Parity::None,
            flow_control: FlowControl::None,
        }
    }

    fn tcp_client(remote_host: &str, remote_port: u16) -> TcpClientConfig {
        TcpClientConfig {
            remote_host: remote_host.to_string(),
            remote_port,
            reconnect: ReconnectConfig {
                enabled: true,
                initial_delay_ms: 1000,
                max_delay_ms: 10000,
            },
        }
    }

    #[test]
    fn forward_allows_serial_and_tcp_client_sources() {
        let forward = ForwardConfig::Server {
            target: super::TcpServerConfig {
                bind_address: "0.0.0.0".to_string(),
                listen_port: 9001,
                max_connections: None,
            },
        };
        let tcp_source = TransportConfig::TcpServer(super::TcpServerConfig {
            bind_address: "0.0.0.0".to_string(),
            listen_port: 9002,
            max_connections: None,
        });
        assert!(forward.validate_against(&tcp_source).is_err());
        let tcp_client_source = TransportConfig::TcpClient(tcp_client("127.0.0.1", 9000));
        assert!(forward.validate_against(&tcp_client_source).is_ok());
        let udp_source = TransportConfig::Udp(super::UdpConfig {
            bind_address: "0.0.0.0".to_string(),
            bind_port: 8000,
            remote_host: "127.0.0.1".to_string(),
            remote_port: 9000,
        });
        assert!(forward.validate_against(&udp_source).is_err());
        let serial_source = TransportConfig::Serial(serial("COM4"));
        assert!(forward.validate_against(&serial_source).is_ok());
    }

    #[test]
    fn directed_serial_target_must_differ_from_source() {
        let source = TransportConfig::Serial(serial("COM4"));
        let same = ForwardConfig::Directed {
            target: ForwardTarget::Serial(serial("com4")),
        };
        assert!(same.validate_against(&source).is_err());
        let other = ForwardConfig::Directed {
            target: ForwardTarget::Serial(serial("COM5")),
        };
        assert!(other.validate_against(&source).is_ok());
        let tcp_target = ForwardConfig::Directed {
            target: ForwardTarget::TcpClient(tcp_client("127.0.0.1", 7000)),
        };
        assert!(tcp_target.validate_against(&source).is_ok());
    }

    #[test]
    fn tcp_client_source_rejects_same_directed_target() {
        let source = TransportConfig::TcpClient(tcp_client("127.0.0.1", 9000));
        let same = ForwardConfig::Directed {
            target: ForwardTarget::TcpClient(tcp_client("127.0.0.1", 9000)),
        };
        assert!(same.validate_against(&source).is_err());
        let other = ForwardConfig::Directed {
            target: ForwardTarget::TcpClient(tcp_client("127.0.0.1", 7000)),
        };
        assert!(other.validate_against(&source).is_ok());
        let serial_target = ForwardConfig::Directed {
            target: ForwardTarget::Serial(serial("COM4")),
        };
        assert!(serial_target.validate_against(&source).is_ok());
    }
}
