//! 36-byte little-endian header + UTF-8 payload for the raw Tauri Channel.

#[cfg(test)]
use thiserror::Error;

use crate::constants::{DATA_FRAME_HEADER_BYTES, DATA_FRAME_VERSION};
use crate::types::{ChannelRole, Direction};

const MAGIC: [u8; 4] = *b"CBRI";

/// Entry flags (header bytes 10..12).
///
/// Set when this chunk was actually handed to the opposite leg. The UI uses it
/// to annotate forwarding-server traffic: the RX switch is per client, so data
/// from a client that is not the RX owner is displayed but never written to the
/// primary channel.
pub const FRAME_FLAG_RX_FORWARDED: u16 = 1 << 0;
/// Set when the chunk came from a forwarding-server client, where RX is
/// exclusive and toggled per connection. Directed forwarding has no such
/// per-client state, so it never sets this flag.
pub const FRAME_FLAG_RX_FORWARD_SERVER: u16 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum FrameKind {
    Entry = 1,
    Drop = 2,
    Reset = 3,
    ReplayDone = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFrame {
    pub kind: FrameKind,
    pub role: ChannelRole,
    pub direction: Direction,
    /// `FRAME_FLAG_*` bits; zero for frames that carry no annotation.
    pub flags: u16,
    pub seq: u64,
    pub received_at_ms: u64,
    pub connection_id: u32,
    pub payload: Vec<u8>,
}

#[cfg(test)]
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame too short")]
    TooShort,
    #[error("frame magic mismatch")]
    BadMagic,
    #[error("unsupported frame version: {0}")]
    BadVersion(u16),
    #[error("frame payload length mismatch")]
    BadLength,
    #[error("unknown frame kind: {0}")]
    BadKind(u16),
    #[error("unknown channel role: {0}")]
    BadRole(u8),
    #[error("unknown direction: {0}")]
    BadDirection(u8),
}

pub fn encode(frame: &DataFrame) -> Vec<u8> {
    let payload_len = frame.payload.len() as u32;
    let mut output = Vec::with_capacity(DATA_FRAME_HEADER_BYTES + frame.payload.len());
    output.extend_from_slice(&MAGIC);
    output.extend_from_slice(&DATA_FRAME_VERSION.to_le_bytes());
    output.extend_from_slice(&(frame.kind as u16).to_le_bytes());
    output.push(frame.role.as_u8());
    output.push(frame.direction.as_u8());
    output.extend_from_slice(&frame.flags.to_le_bytes());
    output.extend_from_slice(&frame.seq.to_le_bytes());
    output.extend_from_slice(&frame.received_at_ms.to_le_bytes());
    output.extend_from_slice(&frame.connection_id.to_le_bytes());
    output.extend_from_slice(&payload_len.to_le_bytes());
    output.extend_from_slice(&frame.payload);
    output
}

#[cfg(test)]
pub fn decode(bytes: &[u8]) -> Result<DataFrame, FrameError> {
    if bytes.len() < DATA_FRAME_HEADER_BYTES {
        return Err(FrameError::TooShort);
    }
    if bytes[0..4] != MAGIC {
        return Err(FrameError::BadMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != DATA_FRAME_VERSION {
        return Err(FrameError::BadVersion(version));
    }
    let kind = u16::from_le_bytes([bytes[6], bytes[7]]);
    let kind = match kind {
        1 => FrameKind::Entry,
        2 => FrameKind::Drop,
        3 => FrameKind::Reset,
        4 => FrameKind::ReplayDone,
        other => return Err(FrameError::BadKind(other)),
    };
    let role = ChannelRole::from_u8(bytes[8]).ok_or(FrameError::BadRole(bytes[8]))?;
    let direction = Direction::from_u8(bytes[9]).ok_or(FrameError::BadDirection(bytes[9]))?;
    let flags = u16::from_le_bytes([bytes[10], bytes[11]]);
    let seq = u64::from_le_bytes(bytes[12..20].try_into().map_err(|_| FrameError::TooShort)?);
    let received_at_ms =
        u64::from_le_bytes(bytes[20..28].try_into().map_err(|_| FrameError::TooShort)?);
    let connection_id =
        u32::from_le_bytes(bytes[28..32].try_into().map_err(|_| FrameError::TooShort)?);
    let payload_len =
        u32::from_le_bytes(bytes[32..36].try_into().map_err(|_| FrameError::TooShort)?);
    let payload_len = payload_len as usize;
    if bytes.len() < DATA_FRAME_HEADER_BYTES + payload_len {
        return Err(FrameError::BadLength);
    }
    Ok(DataFrame {
        kind,
        role,
        direction,
        flags,
        seq,
        received_at_ms,
        connection_id,
        payload: bytes[DATA_FRAME_HEADER_BYTES..DATA_FRAME_HEADER_BYTES + payload_len].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, DataFrame, FrameError, FrameKind};
    use crate::types::{ChannelRole, Direction};

    fn sample() -> DataFrame {
        DataFrame {
            kind: FrameKind::Entry,
            role: ChannelRole::Primary,
            direction: Direction::Rx,
            flags: 0,
            seq: 42,
            received_at_ms: 1_700_000_000_000,
            connection_id: 7,
            payload: b"hello".to_vec(),
        }
    }

    #[test]
    fn round_trip() {
        let frame = sample();
        let bytes = encode(&frame);
        assert_eq!(bytes.len(), 36 + 5);
        assert_eq!(decode(&bytes), Ok(frame));
    }

    #[test]
    fn round_trip_preserves_forward_annotations() {
        let mut frame = sample();
        frame.role = ChannelRole::Forward;
        frame.flags = super::FRAME_FLAG_RX_FORWARD_SERVER | super::FRAME_FLAG_RX_FORWARDED;
        let decoded = decode(&encode(&frame)).expect("frame should decode");
        assert_eq!(decoded.flags, frame.flags);
        assert_eq!(decoded, frame);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = encode(&sample());
        bytes[0] = 0;
        assert_eq!(decode(&bytes), Err(FrameError::BadMagic));
    }

    #[test]
    fn rejects_short_payload() {
        let bytes = encode(&sample());
        assert_eq!(decode(&bytes[..39]), Err(FrameError::BadLength));
    }
}
