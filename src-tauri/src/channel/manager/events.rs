//! Transport-event routing, receive buffering and serial-forward passthrough.

use bytes::Bytes;
use tauri::Emitter;

use super::types::{AppNoticeEvent, ChannelStateEvent, ConnectionListEvent, StatsEvent};
use super::ChannelManager;
use crate::channel::ring_buffer::DropNotice;
use crate::ipc::data_frame::{self, DataFrame, FrameKind};
use crate::transport::config::TransportKind;
use crate::transport::{SendTarget, TransportEvent};
use crate::types::{now_ms, ChannelRole, ChannelState, Direction};

impl ChannelManager {
    pub(super) async fn handle_event(&mut self, role: ChannelRole, event: TransportEvent) {
        match event {
            TransportEvent::Opened => {
                if let Some(session) = self.session_mut(role) {
                    session.state = ChannelState::Open;
                }
                self.emit_state(role, ChannelState::Open, None);
            }
            TransportEvent::Closed { reason } => {
                if let Some(session) = self.session_mut(role) {
                    session.state = ChannelState::Closed;
                    session.connections.clear();
                }
                self.emit_state(role, ChannelState::Closed, Some(reason));
                self.emit_connections(role);
            }
            TransportEvent::Data {
                connection_id,
                direction,
                bytes,
                received_at_ms,
            } => {
                if direction == Direction::Rx {
                    self.handle_rx(role, connection_id, bytes, received_at_ms)
                        .await;
                }
            }
            TransportEvent::ConnectionOpened { info } => {
                if let Some(session) = self.session_mut(role) {
                    session.add_connection(info);
                }
                self.emit_connections(role);
            }
            TransportEvent::ConnectionClosed {
                connection_id,
                reason,
            } => {
                if let Some(session) = self.session_mut(role) {
                    session.remove_connection(connection_id);
                }
                self.emit_connections(role);
                self.emit_notice("info", "connectionClosed", reason, Some(role));
            }
            TransportEvent::Error { error } => {
                self.emit_notice(
                    "error",
                    &format!("{:?}", error.code),
                    error.message,
                    Some(role),
                );
            }
        }
    }

    async fn handle_rx(
        &mut self,
        role: ChannelRole,
        connection_id: u32,
        bytes: Bytes,
        received_at_ms: u64,
    ) {
        let needs_forward = match role {
            ChannelRole::Primary => self.forward.is_some(),
            ChannelRole::Forward => self.primary.is_some(),
        };
        let forward_payload = if needs_forward {
            Some(bytes.clone())
        } else {
            None
        };
        let base_seq = self.next_display_seq();
        let mut parsed_frames = Vec::new();
        let mut chunk_start_offset = 0_u64;
        let mut drop_notice = None;
        if let Some(session) = self.session_mut(role) {
            session.record_connection_rx(connection_id, bytes.len());
            let chunk = session.make_rx_chunk(base_seq, bytes, received_at_ms, connection_id);
            chunk_start_offset = chunk.start_offset;
            session.record_rx(chunk.payload.len());
            parsed_frames = session.feed_parser(&chunk);
            drop_notice = session.push_chunk(chunk);
        }
        let mut first_frame = true;
        for frame in parsed_frames {
            let seq = if first_frame {
                first_frame = false;
                base_seq
            } else {
                self.next_display_seq()
            };
            let Some(text) = self.session(role).map(|session| {
                session.format_frame(&frame, chunk_start_offset)
            }) else {
                break;
            };
            self.log_entry(Direction::Rx, role, connection_id, received_at_ms, &text);
            self.send_frame(DataFrame {
                kind: FrameKind::Entry,
                role,
                direction: Direction::Rx,
                seq,
                received_at_ms,
                connection_id,
                payload: text.into_bytes(),
            });
        }
        if let Some(notice) = drop_notice {
            self.handle_drop(role, notice);
        }
        if let Some(payload) = forward_payload {
            self.forward_payload(role, payload).await;
        }
    }

    /// Raw bidirectional passthrough: primary RX goes to the forward leg and
    /// forward RX goes back to the primary transport. Parser/formatting never
    /// touches forwarded bytes.
    async fn forward_payload(&mut self, origin: ChannelRole, payload: Bytes) {
        let target_role = match origin {
            ChannelRole::Primary => ChannelRole::Forward,
            ChannelRole::Forward => ChannelRole::Primary,
        };
        let result = {
            let Some(session) = self.session_mut(target_role) else {
                return;
            };
            // A forwarding server with no connected device drops silently
            // instead of raising one error per received packet.
            if session.kind == TransportKind::TcpServer && session.connections.is_empty() {
                return;
            }
            session.send(SendTarget::Active, payload).await
        };
        if let Err(error) = result {
            let label = match target_role {
                ChannelRole::Primary => "PRIMARY",
                ChannelRole::Forward => "FORWARD",
            };
            self.emit_notice(
                "warning",
                "forwardFailed",
                format!("{label} 通道转发失败: {}", error.message),
                Some(target_role),
            );
        }
    }

    pub(super) fn handle_drop(&mut self, role: ChannelRole, notice: DropNotice) {
        self.send_frame(DataFrame {
            kind: FrameKind::Drop,
            role,
            direction: Direction::System,
            seq: notice.oldest_display_seq,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
        self.emit_notice(
            "warning",
            "bufferOverflow",
            format!(
                "缓冲区已达上限，已丢弃 {} 段/{} 字节最旧数据",
                notice.dropped_chunks, notice.dropped_bytes
            ),
            Some(role),
        );
    }

    /// Clears the UI and re-runs the active parser over all retained raw chunks,
    /// also refreshing each chunk's display sequence so later drop notices stay
    /// consistent.
    pub(super) fn replay_all(&mut self) {
        self.send_reset();
        let mut frames = Vec::new();
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            let Some(chunks) = self.session_mut(role).map(|session| {
                session.reset_parser();
                session.ring.take_chunks()
            }) else {
                continue;
            };
            for mut chunk in chunks {
                let base_seq = self.next_display_seq();
                chunk.display_seq = base_seq;
                let chunk_start_offset = chunk.start_offset;
                let received_at_ms = chunk.received_at_ms;
                let connection_id = chunk.connection_id;
                let direction = chunk.direction;
                let mut parsed = Vec::new();
                if let Some(session) = self.session_mut(role) {
                    parsed = session.feed_parser(&chunk);
                }
                if let Some(session) = self.session_mut(role) {
                    let _ = session.push_chunk(chunk);
                }
                let mut first_frame = true;
                for frame in parsed {
                    let seq = if first_frame {
                        first_frame = false;
                        base_seq
                    } else {
                        self.next_display_seq()
                    };
                    let Some(text) = self
                        .session(role)
                        .map(|session| session.format_frame(&frame, chunk_start_offset))
                    else {
                        break;
                    };
                    frames.push(DataFrame {
                        kind: FrameKind::Entry,
                        role,
                        direction,
                        seq,
                        received_at_ms,
                        connection_id,
                        payload: text.into_bytes(),
                    });
                }
            }
        }
        for frame in frames {
            self.send_frame(frame);
        }
        self.send_frame(DataFrame {
            kind: FrameKind::ReplayDone,
            role: ChannelRole::Primary,
            direction: Direction::System,
            seq: 0,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
    }

    pub(super) fn send_reset(&mut self) {
        self.send_frame(DataFrame {
            kind: FrameKind::Reset,
            role: ChannelRole::Primary,
            direction: Direction::System,
            seq: 0,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
    }

    pub(super) fn send_frame(&mut self, frame: DataFrame) {
        let mut drop_channel = false;
        if let Some(channel) = self.data_channel.as_ref() {
            let bytes = data_frame::encode(&frame);
            if channel.send(tauri::ipc::InvokeResponseBody::Raw(bytes)).is_err() {
                drop_channel = true;
            }
        }
        if drop_channel {
            self.data_channel = None;
        }
    }

    pub(super) fn emit_stats(&mut self) {
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            let payload = {
                let Some(session) = self.session_mut(role) else {
                    continue;
                };
                (
                    StatsEvent {
                        role,
                        stats: session.stats_snapshot(),
                    },
                    !session.connections.is_empty(),
                )
            };
            let _ = self.app.emit("stats_updated", payload.0);
            if payload.1 {
                self.emit_connections(role);
            }
        }
    }

    pub(super) fn emit_state(
        &self,
        role: ChannelRole,
        state: ChannelState,
        error: Option<String>,
    ) {
        let _ = self.app.emit(
            "channel_state_changed",
            ChannelStateEvent { role, state, error },
        );
    }

    pub(super) fn emit_connections(&self, role: ChannelRole) {
        let connections = self
            .session(role)
            .map_or_else(Vec::new, |session| session.connections.clone());
        let _ = self.app.emit(
            "connection_list_changed",
            ConnectionListEvent { role, connections },
        );
    }

    pub(super) fn emit_notice(
        &self,
        level: &str,
        code: &str,
        message: String,
        role: Option<ChannelRole>,
    ) {
        let message = match role {
            Some(ChannelRole::Forward) => format!("[FORWARD] {message}"),
            _ => message,
        };
        let _ = self.app.emit(
            "app_notice",
            AppNoticeEvent {
                level: level.to_string(),
                code: code.to_string(),
                message,
            },
        );
    }
}
