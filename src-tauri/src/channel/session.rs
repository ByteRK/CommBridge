//! One active transport plus its raw ring, statistics and display format.

use bytes::Bytes;
use serde::Serialize;

use crate::channel::ring_buffer::{BufferedChunk, ChunkRing, DropNotice};
use crate::channel::stats::{StatsSnapshot, StatsWindow};
use crate::format;
use crate::parser::{ChunkView, Frame, Parser};
use crate::transport::config::TransportKind;
use crate::transport::{ConnectionInfo, EventSink, SendTarget, Transport};
use crate::types::{now_ms, ChannelRole, ChannelState, ConnectionId, Direction, DisplayFormat};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChannelStats {
    pub rx_bytes_total: u64,
    pub tx_bytes_total: u64,
    pub rx_bytes_per_second: u64,
    pub tx_bytes_per_second: u64,
    pub buffer_bytes: u64,
    pub buffer_limit_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSnapshot {
    pub role: ChannelRole,
    pub state: ChannelState,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
    pub buffer_bytes: u64,
    pub buffer_limit_bytes: u64,
    pub stats: ChannelStats,
}

pub struct Session {
    pub role: ChannelRole,
    pub kind: TransportKind,
    pub transport: Box<dyn Transport>,
    pub ring: ChunkRing,
    pub stats: StatsWindow,
    pub format: DisplayFormat,
    pub show_hex_offset: bool,
    pub state: ChannelState,
    pub connections: Vec<ConnectionInfo>,
    parser: Box<dyn Parser>,
    rx_offset: u64,
    tx_offset: u64,
}

impl Session {
    pub fn new(
        role: ChannelRole,
        kind: TransportKind,
        transport: Box<dyn Transport>,
        max_bytes: usize,
        parser: Box<dyn Parser>,
    ) -> Self {
        Self {
            role,
            kind,
            transport,
            ring: ChunkRing::new(max_bytes),
            stats: StatsWindow::new(now_ms()),
            format: DisplayFormat::Ascii,
            show_hex_offset: false,
            state: ChannelState::Opening,
            connections: Vec::new(),
            parser,
            rx_offset: 0,
            tx_offset: 0,
        }
    }

    pub async fn open(
        &mut self,
        config: crate::transport::TransportConfig,
        events: EventSink,
    ) -> Result<(), crate::error::TransportError> {
        self.state = ChannelState::Opening;
        self.transport.open(config, events).await?;
        self.state = ChannelState::Open;
        Ok(())
    }

    pub async fn close(&mut self) -> Result<(), crate::error::TransportError> {
        self.state = ChannelState::Closed;
        self.transport.close().await
    }

    pub async fn send(
        &mut self,
        target: SendTarget,
        payload: Bytes,
    ) -> Result<usize, crate::error::TransportError> {
        let written = payload.len();
        self.transport.send(target, payload).await?;
        self.stats.add_tx(written, now_ms());
        self.tx_offset = self.tx_offset.saturating_add(written as u64);
        Ok(written)
    }

    pub async fn disconnect(
        &mut self,
        connection_id: ConnectionId,
    ) -> Result<(), crate::error::TransportError> {
        self.transport.disconnect(connection_id).await
    }

    /// Display sequence for locally generated frames (TX echo). Managed by the
    /// channel manager so primary and forward frames share one ordering.
    pub fn tx_start_offset(&self) -> u64 {
        self.tx_offset
    }

    pub fn format_bytes_at(&self, payload: &[u8], start_offset: u64) -> String {
        format::format_bytes(self.format, payload, start_offset, self.show_hex_offset)
    }

    pub fn record_connection_rx(&mut self, connection_id: ConnectionId, bytes: usize) {
        if let Some(info) = self
            .connections
            .iter_mut()
            .find(|info| info.id == connection_id)
        {
            info.rx_bytes = info.rx_bytes.saturating_add(bytes as u64);
        }
    }

    /// Attributes a TX payload to the server-side connection(s) it was sent to.
    /// `Active`/`Broadcast` hit every connection for multi-client TCP servers.
    pub fn record_connection_tx(&mut self, target: SendTarget, bytes: usize) {
        let ids: Vec<ConnectionId> = match target {
            SendTarget::Connection(id) => vec![id],
            SendTarget::Active | SendTarget::Broadcast => {
                self.connections.iter().map(|info| info.id).collect()
            }
        };
        for info in self
            .connections
            .iter_mut()
            .filter(|info| ids.contains(&info.id))
        {
            info.tx_bytes = info.tx_bytes.saturating_add(bytes as u64);
        }
    }

    pub fn make_rx_chunk(
        &mut self,
        display_seq: u64,
        bytes: Bytes,
        received_at_ms: u64,
        connection_id: ConnectionId,
    ) -> BufferedChunk {
        let chunk = BufferedChunk {
            display_seq,
            start_offset: self.rx_offset,
            received_at_ms,
            direction: Direction::Rx,
            connection_id,
            payload: bytes,
        };
        self.rx_offset = self.rx_offset.saturating_add(chunk.payload.len() as u64);
        chunk
    }

    pub fn push_chunk(&mut self, chunk: BufferedChunk) -> Option<DropNotice> {
        self.ring.push(chunk)
    }

    pub fn record_rx(&mut self, bytes: usize) {
        self.stats.add_rx(bytes, now_ms());
    }

    /// Runs the active parser over one received chunk. Frames may be empty when
    /// a stateful parser is buffering a partial frame.
    pub fn feed_parser(&mut self, chunk: &BufferedChunk) -> Vec<Frame> {
        let mut frames = Vec::new();
        self.parser.feed(
            ChunkView {
                connection_id: chunk.connection_id,
                received_at_ms: chunk.received_at_ms,
                start_offset: chunk.start_offset,
                payload: &chunk.payload,
            },
            &mut frames,
        );
        frames
    }

    pub fn set_parser(&mut self, parser: Box<dyn Parser>) {
        self.parser = parser;
        self.parser.reset();
    }

    pub fn reset_parser(&mut self) {
        self.parser.reset();
    }

    pub fn format_frame(&self, frame: &Frame, chunk_start_offset: u64) -> String {
        format::format_bytes(
            self.format,
            &frame.payload,
            chunk_start_offset.saturating_add(frame.offset),
            self.show_hex_offset,
        )
    }

    pub fn stats_snapshot(&mut self) -> ChannelStats {
        let now = now_ms();
        let snapshot: StatsSnapshot = self.stats.snapshot(now);
        ChannelStats {
            rx_bytes_total: snapshot.rx_bytes_total,
            tx_bytes_total: snapshot.tx_bytes_total,
            rx_bytes_per_second: snapshot.rx_bytes_per_second,
            tx_bytes_per_second: snapshot.tx_bytes_per_second,
            buffer_bytes: self.ring.total_bytes() as u64,
            buffer_limit_bytes: self.ring.max_bytes() as u64,
        }
    }

    pub fn snapshot(&mut self) -> ChannelSnapshot {
        let stats = self.stats_snapshot();
        ChannelSnapshot {
            role: self.role,
            state: self.state,
            format: self.format,
            show_hex_offset: self.show_hex_offset,
            buffer_bytes: stats.buffer_bytes,
            buffer_limit_bytes: stats.buffer_limit_bytes,
            stats,
        }
    }

    pub fn clear_buffer(&mut self) {
        self.ring.clear();
    }

    pub fn add_connection(&mut self, info: ConnectionInfo) {
        self.connections.push(info);
    }

    pub fn remove_connection(&mut self, connection_id: ConnectionId) {
        self.connections.retain(|info| info.id != connection_id);
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use bytes::Bytes;

    use super::Session;
    use crate::parser::{build_parser, FRAME_DELIMITER_EXAMPLE};
    use crate::error::TransportError;
    use crate::transport::config::TransportKind;
    use crate::transport::{EventSink, SendTarget, Transport, TransportConfig};
    use crate::types::{ChannelRole, DisplayFormat};

    struct NullTransport;

    #[async_trait]
    impl Transport for NullTransport {
        async fn open(
            &mut self,
            _config: TransportConfig,
            _events: EventSink,
        ) -> Result<(), TransportError> {
            Ok(())
        }

        async fn send(
            &mut self,
            _target: SendTarget,
            _payload: Bytes,
        ) -> Result<(), TransportError> {
            Ok(())
        }

        async fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    #[test]
    fn frame_parser_pipeline_spans_chunks_and_formats_frames() {
        let parser = build_parser(FRAME_DELIMITER_EXAMPLE).expect("example parser");
        let mut session = Session::new(
            ChannelRole::Primary,
            TransportKind::TcpClient,
            Box::new(NullTransport),
            4096,
            parser,
        );
        session.format = DisplayFormat::Hex;
        session.show_hex_offset = false;

        let first = session.make_rx_chunk(1, Bytes::from_static(b"\x02A"), 0, 0);
        assert!(session.feed_parser(&first).is_empty());
        let second = session.make_rx_chunk(2, Bytes::from_static(b"B\x03"), 1, 0);
        let frames = session.feed_parser(&second);
        assert_eq!(frames.len(), 1);
        let text = session.format_frame(&frames[0], second.start_offset);
        assert_eq!(text, "02 41 42 03");

        // A format switch only changes rendering; the parser keeps its own state.
        session.format = DisplayFormat::Ascii;
        assert_eq!(session.format_frame(&frames[0], 0), ".AB.");
    }
}
