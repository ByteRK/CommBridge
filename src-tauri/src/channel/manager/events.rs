//! Transport-event routing, receive buffering and forwarding passthrough.

use bytes::Bytes;
use tauri::Emitter;

use super::types::{AppNoticeEvent, ChannelStateEvent, ConnectionListEvent, StatsEvent};
use super::{enabled_tx_targets, rx_forward_allowed, ChannelManager, PendingRx};
use crate::channel::ring_buffer::DropNotice;
use crate::constants::{
    DISPLAY_BUDGET_BURST_BYTES, DISPLAY_BUDGET_BYTES_PER_S, DISPLAY_LIMIT_NOTICE_INTERVAL_MS,
    MAX_PENDING_RX_BYTES, RX_COALESCE_IDLE_MS, RX_COALESCE_MAX_HOLD_MS,
};
use crate::error::ErrorCode;
use crate::ipc::data_frame::{
    self, DataFrame, FrameKind, FRAME_FLAG_RX_FORWARDED, FRAME_FLAG_RX_FORWARD_SERVER,
};
use crate::transport::{SendTarget, TransportEvent};
use crate::types::{now_ms, ChannelRole, ChannelState, ConnectionId, Direction, DisplayFormat};

impl ChannelManager {
    pub(super) async fn handle_event(
        &mut self,
        role: ChannelRole,
        generation: u64,
        event: TransportEvent,
    ) {
        // A transport that was closed/replaced may still flush events. Only the
        // session that owns the current generation is allowed to drive state.
        if !self
            .session(role)
            .is_some_and(|session| session.generation == generation)
        {
            return;
        }
        match event {
            TransportEvent::Opened => {
                let Some(session) = self.session_mut(role) else {
                    return;
                };
                session.state = ChannelState::Open;
                self.emit_state(role, ChannelState::Open, None);
            }
            TransportEvent::Reconnecting { reason } => {
                // The retry loop is still running; keep the session so the UI
                // can show “reconnecting” and lock its configuration instead of
                // treating the channel as closed.
                if self.session(role).is_none() {
                    return;
                }
                self.flush_pending_rx();
                if let Some(session) = self.session_mut(role) {
                    session.state = ChannelState::Reconnecting;
                    session.connections.clear();
                }
                self.emit_state(role, ChannelState::Reconnecting, Some(reason));
                self.emit_connections(role);
            }
            TransportEvent::Closed { reason } => {
                // A late event from a task that was already cancelled must not
                // resurrect a stale error after the user closed the channel.
                if self.session(role).is_none() {
                    return;
                }
                // Deliver anything still inside the coalescing window first so
                // a short final burst is not lost when the transport goes away.
                self.flush_pending_rx();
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
            TransportEvent::ConnectionOpened { mut info } => {
                if role == ChannelRole::Forward && self.forward_is_server() {
                    // TX broadcasts to every client by default; RX starts off
                    // until the auto-allow rule or the user picks an owner.
                    info.tx_enabled = true;
                    info.rx_enabled = false;
                    if self.auto_allow_forward_rx && self.forward_rx_owner.is_none() {
                        info.rx_enabled = true;
                        self.forward_rx_owner = Some(info.id);
                    }
                }
                if let Some(session) = self.session_mut(role) {
                    session.add_connection(info);
                }
                self.emit_connections(role);
            }
            TransportEvent::ConnectionClosed {
                connection_id,
                reason,
            } => {
                let was_rx_owner =
                    role == ChannelRole::Forward && self.forward_rx_owner == Some(connection_id);
                if let Some(session) = self.session_mut(role) {
                    session.remove_connection(connection_id);
                }
                if was_rx_owner {
                    self.forward_rx_owner = None;
                    if self.auto_allow_forward_rx {
                        self.assign_forward_rx_to_first();
                    }
                }
                self.emit_connections(role);
                self.emit_notice("info", "connectionClosed", reason, Some(role));
            }
            TransportEvent::Error { error } => {
                if self.session(role).is_none() {
                    return;
                }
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
        connection_id: ConnectionId,
        bytes: Bytes,
        received_at_ms: u64,
    ) {
        // Raw forwarding must not wait for the display coalescing window.
        let needs_forward = match role {
            ChannelRole::Primary => self.forward.is_some(),
            ChannelRole::Forward => self.primary.is_some(),
        };
        // Only the RX owner of a forwarding server writes back to the primary
        // channel. Every other client is still displayed and counted; the display
        // frame carries the fate so the UI can mark it.
        let forward_server = role == ChannelRole::Forward && self.forward_is_server();
        let rx_allowed = role != ChannelRole::Forward
            || rx_forward_allowed(
                self.forward_is_server(),
                self.forward_rx_owner,
                connection_id,
            );
        let flags = rx_display_flags(forward_server, rx_allowed);
        let forward_payload = if needs_forward && rx_allowed {
            Some(bytes.clone())
        } else {
            None
        };
        if let Some(session) = self.session_mut(role) {
            session.record_connection_rx(connection_id, bytes.len());
            session.record_rx(bytes.len());
        }
        self.queue_rx(role, connection_id, flags, bytes, received_at_ms);
        if let Some(payload) = forward_payload {
            self.forward_payload(role, payload).await;
        }
    }

    /// Appends a received chunk to the pending coalescing entry for its
    /// role/connection. Consecutive chunks within the flush window are merged so
    /// drivers that deliver one byte per read still produce one display block.
    fn queue_rx(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
        flags: u16,
        bytes: Bytes,
        received_at_ms: u64,
    ) {
        if bytes.is_empty() {
            return;
        }
        if let Some(pending) = self.pending_rx.iter_mut().rev().find(|pending| {
            pending.role == role && pending.connection_id == connection_id && pending.flags == flags
        }) {
            pending.bytes.extend_from_slice(&bytes);
            pending.last_at_ms = received_at_ms;
        } else {
            self.pending_rx.push(PendingRx {
                role,
                connection_id,
                flags,
                received_at_ms,
                last_at_ms: received_at_ms,
                bytes: bytes.to_vec(),
            });
        }
        let total: usize = self
            .pending_rx
            .iter()
            .map(|pending| pending.bytes.len())
            .sum();
        if total >= MAX_PENDING_RX_BYTES {
            self.flush_pending_rx();
        }
    }

    /// Flushes bursts that have been idle long enough (or held for too long),
    /// while leaving an actively growing burst for the next tick.
    pub(super) fn flush_expired_rx(&mut self) {
        if self.pending_rx.is_empty() {
            return;
        }
        let now = now_ms();
        let mut ready: Vec<PendingRx> = Vec::new();
        let mut keep: Vec<PendingRx> = Vec::new();
        for pending in std::mem::take(&mut self.pending_rx) {
            let idle = now.saturating_sub(pending.last_at_ms) >= RX_COALESCE_IDLE_MS;
            let held = now.saturating_sub(pending.received_at_ms) >= RX_COALESCE_MAX_HOLD_MS;
            if idle || held {
                ready.push(pending);
            } else {
                keep.push(pending);
            }
        }
        self.pending_rx = keep;
        for pending in ready {
            self.process_rx(
                pending.role,
                pending.connection_id,
                pending.flags,
                Bytes::from(pending.bytes),
                pending.received_at_ms,
            );
        }
    }

    fn take_utf8_tail(&mut self, role: ChannelRole, connection_id: ConnectionId) -> Vec<u8> {
        if let Some(index) = self
            .utf8_tails
            .iter()
            .position(|(tail_role, tail_conn, _)| *tail_role == role && *tail_conn == connection_id)
        {
            return self.utf8_tails.swap_remove(index).2;
        }
        Vec::new()
    }

    fn store_utf8_tail(&mut self, role: ChannelRole, connection_id: ConnectionId, tail: Vec<u8>) {
        if tail.is_empty() {
            return;
        }
        if let Some((_, _, existing)) = self
            .utf8_tails
            .iter_mut()
            .find(|(tail_role, tail_conn, _)| *tail_role == role && *tail_conn == connection_id)
        {
            *existing = tail;
        } else {
            self.utf8_tails.push((role, connection_id, tail));
        }
    }

    pub(super) fn clear_utf8_tails(&mut self) {
        self.utf8_tails.clear();
    }

    /// Incremental UTF-8 decoding across coalescing boundaries. Returns
    /// the displayable text and stores an incomplete trailing code point for the
    /// next chunk instead of rendering replacement characters.
    fn decode_utf8_stream(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
        payload: &[u8],
    ) -> String {
        let tail = self.take_utf8_tail(role, connection_id);
        let mut combined = Vec::with_capacity(tail.len() + payload.len());
        combined.extend_from_slice(&tail);
        combined.extend_from_slice(payload);
        let mut output = String::with_capacity(combined.len());
        let mut rest: &[u8] = &combined;
        loop {
            match std::str::from_utf8(rest) {
                Ok(text) => {
                    push_utf8_display_text(&mut output, text);
                    break;
                }
                Err(error) => {
                    let valid_len = error.valid_up_to();
                    if valid_len > 0 {
                        if let Ok(text) = std::str::from_utf8(&rest[..valid_len]) {
                            push_utf8_display_text(&mut output, text);
                        }
                    }
                    match error.error_len() {
                        Some(invalid_len) => {
                            output.push('.');
                            rest = &rest[valid_len + invalid_len..];
                        }
                        None => {
                            self.store_utf8_tail(role, connection_id, rest[valid_len..].to_vec());
                            break;
                        }
                    }
                }
            }
        }
        output
    }

    /// Formats one received chunk for display/log. UTF-8 uses the streaming
    /// decoder so a multibyte character split across chunks is not corrupted.
    fn format_chunk_text(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
        payload: &[u8],
        start_offset: u64,
    ) -> Option<String> {
        let format = self.session(role).map(|session| session.format)?;
        if format == DisplayFormat::Utf8 {
            Some(self.decode_utf8_stream(role, connection_id, payload))
        } else {
            self.session(role)
                .map(|session| session.format_bytes_at(payload, start_offset))
        }
    }

    /// Turns every queued RX burst into display/log/ring entries. Called before
    /// operations that must see all received data (close/send/replay/clear).
    pub(super) fn flush_pending_rx(&mut self) {
        if self.pending_rx.is_empty() {
            return;
        }
        for pending in std::mem::take(&mut self.pending_rx) {
            self.process_rx(
                pending.role,
                pending.connection_id,
                pending.flags,
                Bytes::from(pending.bytes),
                pending.received_at_ms,
            );
        }
    }

    /// Hands one coalesced RX payload to the script host. The script sees the
    /// same logical message as the receive window instead of whatever chunk
    /// size the OS driver happened to return.
    fn feed_script_rx(&mut self, connection_id: ConnectionId, payload: &[u8]) {
        if payload.is_empty() || self.script_host.is_none() {
            return;
        }
        let queued = self
            .script_host
            .as_ref()
            .map(|host| host.feed_rx(connection_id, payload.to_vec()));
        if queued == Some(false) && !self.script_queue_dropped {
            self.script_queue_dropped = true;
            self.emit_notice(
                "warning",
                "scriptQueueFull",
                "脚本处理队列已满，部分接收数据未送入脚本".to_string(),
                None,
            );
        }
    }

    fn process_rx(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
        flags: u16,
        bytes: Bytes,
        received_at_ms: u64,
    ) {
        let base_seq = self.next_display_seq();
        let mut chunk_start_offset = 0_u64;
        let mut payload = Bytes::new();
        let mut format = DisplayFormat::Ascii;
        let mut drop_notice = None;
        if let Some(session) = self.session_mut(role) {
            let chunk =
                session.make_rx_chunk(base_seq, bytes, received_at_ms, connection_id, flags);
            chunk_start_offset = chunk.start_offset;
            payload = chunk.payload.clone();
            format = session.format;
            drop_notice = session.push_chunk(chunk);
        }
        // Scripts match logical messages, not driver read boundaries: feed the
        // same coalesced payload the receive window formats, so a command split
        // as 0x01 + 0x03 still reaches on_rx as one BLOB.
        if role == ChannelRole::Primary {
            self.feed_script_rx(connection_id, &payload);
        }
        let text = if format == DisplayFormat::Utf8 {
            self.decode_utf8_stream(role, connection_id, &payload)
        } else {
            self.session(role)
                .map(|session| session.format_bytes_at(&payload, chunk_start_offset))
                .unwrap_or_default()
        };
        if !text.is_empty() {
            self.log_entry(Direction::Rx, role, connection_id, received_at_ms, &text);
            if self.take_display_budget(text.len(), role) {
                self.send_frame(DataFrame {
                    kind: FrameKind::Entry,
                    role,
                    direction: Direction::Rx,
                    flags,
                    seq: base_seq,
                    received_at_ms,
                    connection_id,
                    payload: text.into_bytes(),
                });
            }
        }
        if let Some(notice) = drop_notice {
            self.handle_drop(role, notice);
        }
    }

    /// Raw bidirectional passthrough: primary RX goes to the forward leg and
    /// forward RX goes back to the primary transport. Formatting never touches
    /// forwarded bytes.
    async fn forward_payload(&mut self, origin: ChannelRole, payload: Bytes) {
        let target_role = match origin {
            ChannelRole::Primary => ChannelRole::Forward,
            ChannelRole::Forward => ChannelRole::Primary,
        };

        // Primary -> clients: honour every client's TX switch. Sending one copy
        // per enabled client keeps per-device byte counters accurate; the
        // overall primary-side statistics are already counted once on the
        // primary session.
        if target_role == ChannelRole::Forward && self.forward_is_server() {
            let ids: Vec<ConnectionId> = self
                .forward
                .as_ref()
                .map(|session| enabled_tx_targets(&session.connections))
                .unwrap_or_default();
            for id in ids {
                let result = {
                    let Some(session) = self.session_mut(target_role) else {
                        return;
                    };
                    session
                        .send(SendTarget::Connection(id), payload.clone())
                        .await
                };
                match result {
                    Ok(written) => {
                        if let Some(session) = self.session_mut(target_role) {
                            session.record_connection_tx(SendTarget::Connection(id), written);
                        }
                    }
                    Err(error) if error.code == ErrorCode::ConnectionNotFound => {
                        // The client disappeared between collecting the ids and
                        // writing this chunk; the disconnect event cleans up.
                    }
                    Err(error) => {
                        self.emit_notice(
                            "warning",
                            "forwardFailed",
                            format!("FORWARD 通道转发到连接 {id} 失败: {}", error.message),
                            Some(target_role),
                        );
                    }
                }
            }
            return;
        }

        let result = {
            let Some(session) = self.session_mut(target_role) else {
                return;
            };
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
            flags: 0,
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

    /// Clears the UI and re-renders all retained raw chunks, refreshing each
    /// chunk's display sequence so later drop notices stay consistent. Frames
    /// are streamed out as they are produced: a full 64 MiB buffer would
    /// otherwise be formatted twice and held in memory at once.
    pub(super) fn replay_all(&mut self) {
        self.flush_pending_rx();
        self.clear_utf8_tails();
        self.send_reset();
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            let Some(chunks) = self
                .session_mut(role)
                .map(|session| session.ring.take_chunks())
            else {
                continue;
            };
            for mut chunk in chunks {
                let base_seq = self.next_display_seq();
                chunk.display_seq = base_seq;
                let chunk_start_offset = chunk.start_offset;
                let received_at_ms = chunk.received_at_ms;
                let connection_id = chunk.connection_id;
                let direction = chunk.direction;
                let flags = chunk.flags;
                let payload = chunk.payload.clone();
                if let Some(session) = self.session_mut(role) {
                    let _ = session.push_chunk(chunk);
                }
                let Some(text) =
                    self.format_chunk_text(role, connection_id, &payload, chunk_start_offset)
                else {
                    continue;
                };
                if text.is_empty() {
                    continue;
                }
                self.send_frame(DataFrame {
                    kind: FrameKind::Entry,
                    role,
                    direction,
                    flags,
                    seq: base_seq,
                    received_at_ms,
                    connection_id,
                    payload: text.into_bytes(),
                });
            }
        }
        self.send_frame(DataFrame {
            kind: FrameKind::ReplayDone,
            role: ChannelRole::Primary,
            direction: Direction::System,
            flags: 0,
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
            flags: 0,
            seq: 0,
            received_at_ms: now_ms(),
            connection_id: 0,
            payload: Vec::new(),
        });
    }

    /// Token bucket in front of the display IPC path. A peer that floods the
    /// channel would otherwise queue gigabytes inside the webview; bytes above
    /// the budget are skipped for display only (ring buffer and log keep them).
    pub(super) fn take_display_budget(&mut self, bytes: usize, role: ChannelRole) -> bool {
        let now = now_ms();
        let elapsed_ms = now.saturating_sub(self.display_budget_at_ms);
        self.display_budget_at_ms = now;
        self.display_budget = (self.display_budget
            + DISPLAY_BUDGET_BYTES_PER_S * (elapsed_ms as f64 / 1000.0))
            .min(DISPLAY_BUDGET_BURST_BYTES);
        if bytes as f64 <= self.display_budget {
            self.display_budget -= bytes as f64;
            true
        } else {
            self.display_dropped_bytes = self.display_dropped_bytes.saturating_add(bytes as u64);
            self.report_display_limit(role);
            false
        }
    }

    /// Tells the user once per interval that the display is behind, so a silent
    /// gap in the receive window never looks like a transport problem.
    fn report_display_limit(&mut self, role: ChannelRole) {
        let now = now_ms();
        if now.saturating_sub(self.display_notice_at_ms) < DISPLAY_LIMIT_NOTICE_INTERVAL_MS {
            return;
        }
        self.display_notice_at_ms = now;
        let dropped = std::mem::take(&mut self.display_dropped_bytes);
        self.emit_notice(
            "warning",
            "displayLimited",
            format!(
                "数据速率过高，显示已限流（跳过 {dropped} 字节）；原始数据仍保留在缓冲区与日志中"
            ),
            Some(role),
        );
    }

    pub(super) fn send_frame(&mut self, frame: DataFrame) {
        let mut drop_channel = false;
        if let Some(channel) = self.data_channel.as_ref() {
            let bytes = data_frame::encode(&frame);
            if channel
                .send(tauri::ipc::InvokeResponseBody::Raw(bytes))
                .is_err()
            {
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

    pub(super) fn emit_state(&self, role: ChannelRole, state: ChannelState, error: Option<String>) {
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

/// Mirrors `format::format_utf8` sanitising rules for an already valid UTF-8
/// slice: control characters become `.`, newlines/tabs are preserved.
fn push_utf8_display_text(output: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '\u{FFFD}' => output.push('.'),
            '\n' | '\r' | '\t' => output.push(character),
            value if value.is_control() => output.push('.'),
            value => output.push(value),
        }
    }
}

/// Display annotation bits for one received chunk. Only forwarding-server
    /// traffic is annotated: RX there is exclusive and toggled per client, so the
    /// receive window must show whether the chunk actually reached the primary channel.
fn rx_display_flags(forward_server: bool, forwarded: bool) -> u16 {
    if !forward_server {
        return 0;
    }
    FRAME_FLAG_RX_FORWARD_SERVER
        | if forwarded {
            FRAME_FLAG_RX_FORWARDED
        } else {
            0
        }
}

#[cfg(test)]
mod tests {
    use super::rx_display_flags;
    use crate::ipc::data_frame::{FRAME_FLAG_RX_FORWARDED, FRAME_FLAG_RX_FORWARD_SERVER};

    #[test]
    fn primary_and_directed_traffic_is_not_annotated() {
        assert_eq!(rx_display_flags(false, true), 0);
        assert_eq!(rx_display_flags(false, false), 0);
    }

    #[test]
    fn forwarding_server_marks_whether_rx_reached_serial() {
        assert_eq!(
            rx_display_flags(true, true),
            FRAME_FLAG_RX_FORWARD_SERVER | FRAME_FLAG_RX_FORWARDED
        );
        assert_eq!(rx_display_flags(true, false), FRAME_FLAG_RX_FORWARD_SERVER);
    }
}
