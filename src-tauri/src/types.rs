//! Shared IPC / domain enums used by transport, channel and commands.

use serde::{Deserialize, Serialize};

pub type ConnectionId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelRole {
    Primary,
    Forward,
}

impl ChannelRole {
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Primary => 0,
            Self::Forward => 1,
        }
    }

    #[cfg(test)]
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Primary),
            1 => Some(Self::Forward),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Rx,
    Tx,
    System,
}

impl Direction {
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Rx => 0,
            Self::Tx => 1,
            Self::System => 2,
        }
    }

    #[cfg(test)]
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Rx),
            1 => Some(Self::Tx),
            2 => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DisplayFormat {
    Ascii,
    Utf8,
    Hex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    None,
    Cr,
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::None => b"",
            Self::Cr => b"\r",
            Self::Lf => b"\n",
            Self::Crlf => b"\r\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelState {
    Closed,
    Opening,
    /// A client transport lost its peer but is still retrying; the channel is
    /// not terminal yet, so the UI must keep its configuration locked.
    Reconnecting,
    Open,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionState {
    Connected,
    Disconnected,
}

pub fn now_ms() -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0)
}
