//! Single-owner channel actor. Commands are serialized through one task; the
//! transport event channel is the only inbound data path. A single active
//! primary channel may carry one optional forwarding leg (serial forwarding).

mod events;
mod handle;
mod types;

pub use handle::{ManagerCommand, ManagerHandle};
pub use types::{DataChannel, SendDataRequest, SendResult, StatsEvent};

use std::path::Path;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

use crate::channel::session::{ChannelSnapshot, ChannelStats, Session};
use crate::constants::{
    DEFAULT_BUFFER_LIMIT_BYTES, DISPLAY_BUDGET_BURST_BYTES, MANAGER_COMMAND_CAPACITY,
    MANAGER_EVENT_CAPACITY, MAX_BUFFER_LIMIT_BYTES, MIN_BUFFER_LIMIT_BYTES, RX_FLUSH_TICK_MS,
    STATS_EMIT_INTERVAL_MS,
};
use crate::error::{AppError, ErrorCode};
use crate::format;
use crate::ipc::data_frame::{DataFrame, FrameKind};
use crate::logging::{validate_timestamp_format, LogHandle, LogOptions, LogState};
use crate::parser::{self, Parser};
use crate::transport::{
    build_transport, EventSink, ForwardConfig, SendTarget, TaggedEvent, TransportConfig,
};
use crate::types::{
    now_ms, ChannelRole, ChannelState, ConnectionId, Direction, DisplayFormat,
};

/// Received bytes waiting for the coalescing window to close. Consecutive
/// chunks from the same role/connection are appended to one entry, so a serial
/// driver that returns one byte per read still renders as one hex line.
struct PendingRx {
    role: ChannelRole,
    connection_id: ConnectionId,
    /// Timestamp reported for the first chunk of the burst.
    received_at_ms: u64,
    /// Arrival time of the most recent chunk (drives the idle debounce).
    last_at_ms: u64,
    bytes: Vec<u8>,
}

pub struct ChannelManager {
    app: AppHandle,
    command_rx: mpsc::Receiver<ManagerCommand>,
    event_rx: mpsc::Receiver<TaggedEvent>,
    event_tx: mpsc::Sender<TaggedEvent>,
    primary: Option<Session>,
    forward: Option<Session>,
    data_channel: Option<DataChannel>,
    buffer_limit: usize,
    display_seq: u64,
    parser_name: String,
    log: Option<LogHandle>,
    log_state: LogState,
    log_options: LogOptions,
    log_dropped_reported: bool,
    pending_rx: Vec<PendingRx>,
    /// Incomplete trailing UTF-8 bytes per role/connection. Kept out of display
    /// until the next chunk completes the code point, so coalescing boundaries
    /// never corrupt multibyte text.
    utf8_tails: Vec<(ChannelRole, ConnectionId, Vec<u8>)>,
    /// Token bucket for the display IPC path (bytes currently allowed).
    display_budget: f64,
    display_budget_at_ms: u64,
    display_dropped_bytes: u64,
    display_notice_at_ms: u64,
}

impl ChannelManager {
    pub fn spawn(app: AppHandle) -> ManagerHandle {
        let (command_tx, command_rx) = mpsc::channel(MANAGER_COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(MANAGER_EVENT_CAPACITY);
        let manager = Self {
            app,
            command_rx,
            event_rx,
            event_tx,
            primary: None,
            forward: None,
            data_channel: None,
            buffer_limit: DEFAULT_BUFFER_LIMIT_BYTES
                .clamp(MIN_BUFFER_LIMIT_BYTES, MAX_BUFFER_LIMIT_BYTES),
            display_seq: 1,
            parser_name: parser::DEFAULT_PARSER.to_string(),
            log: None,
            log_state: LogState::inactive(),
            log_options: LogOptions::default(),
            log_dropped_reported: false,
            pending_rx: Vec::new(),
            utf8_tails: Vec::new(),
            display_budget: DISPLAY_BUDGET_BURST_BYTES,
            display_budget_at_ms: now_ms(),
            display_dropped_bytes: 0,
            display_notice_at_ms: 0,
        };
        tauri::async_runtime::spawn(manager.run());
        ManagerHandle::new(command_tx)
    }

    async fn run(mut self) {
        let mut ticker = tokio::time::interval(Duration::from_millis(STATS_EMIT_INTERVAL_MS));
        let mut rx_flush = tokio::time::interval(Duration::from_millis(RX_FLUSH_TICK_MS));
        loop {
            tokio::select! {
                command = self.command_rx.recv() => {
                    match command {
                        Some(command) => self.handle_command(command).await,
                        None => break,
                    }
                }
                event = self.event_rx.recv() => {
                    if let Some(tagged) = event {
                        self.handle_event(tagged.role, tagged.event).await;
                    }
                }
                _ = rx_flush.tick() => {
                    self.flush_expired_rx();
                }
                _ = ticker.tick() => {
                    self.emit_stats();
                    self.check_log_failure();
                }
            }
        }
        self.flush_pending_rx();
        self.stop_log();
        self.close_all().await;
    }

    async fn handle_command(&mut self, command: ManagerCommand) {
        match command {
            ManagerCommand::AttachDataChannel(channel) => {
                self.data_channel = Some(channel);
                self.replay_all();
            }
            ManagerCommand::Open {
                config,
                forward,
                reply,
            } => {
                let result = self.open_channel(config, forward).await;
                let _ = reply.send(result);
            }
            ManagerCommand::Close { role, reply } => {
                let result = self.close_role(role).await;
                let _ = reply.send(result);
            }
            ManagerCommand::Send { request, reply } => {
                let result = self.send_payload(request).await;
                let _ = reply.send(result);
            }
            ManagerCommand::SetFormat {
                role,
                format,
                show_hex_offset,
                reply,
            } => {
                let result = self.set_format(role, format, show_hex_offset);
                let _ = reply.send(result);
            }
            ManagerCommand::ClearBuffer { role, reply } => {
                let result = self.clear_buffers(role);
                let _ = reply.send(result);
            }
            ManagerCommand::Disconnect {
                role,
                connection_id,
                reply,
            } => {
                let result = self.disconnect_connection(role, connection_id).await;
                let _ = reply.send(result);
            }
            ManagerCommand::GetStats { reply } => {
                let result = self.current_stats();
                let _ = reply.send(result);
            }
            ManagerCommand::SetBufferLimit { limit_bytes, reply } => {
                let result = self.set_buffer_limit(limit_bytes);
                let _ = reply.send(result);
            }
            ManagerCommand::StartLog { directory, reply } => {
                let result = self.start_log(directory);
                let _ = reply.send(result);
            }
            ManagerCommand::StopLog { reply } => {
                let result = Ok(self.stop_log());
                let _ = reply.send(result);
            }
            ManagerCommand::SetLogOptions { options, reply } => {
                let result = self.set_log_options(options);
                let _ = reply.send(result);
            }
            ManagerCommand::SetParser { name, reply } => {
                let result = self.set_parser(name);
                let _ = reply.send(result);
            }
        }
    }

    async fn open_channel(
        &mut self,
        config: TransportConfig,
        forward: Option<ForwardConfig>,
    ) -> Result<ChannelSnapshot, AppError> {
        self.flush_pending_rx();
        self.close_all().await;
        if let Some(forward_config) = &forward {
            forward_config
                .validate_against(&config)
                .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        }
        let kind = config.kind();
        let transport = build_transport(kind)?;
        let mut session = Session::new(
            ChannelRole::Primary,
            kind,
            transport,
            self.buffer_limit,
            self.build_parser(),
        );
        let sink = EventSink::new(ChannelRole::Primary, self.event_tx.clone());
        if let Err(error) = session.open(config, sink).await {
            self.emit_state(
                ChannelRole::Primary,
                ChannelState::Error,
                Some(error.message.clone()),
            );
            return Err(AppError::from(error));
        }
        let snapshot = session.snapshot();
        self.primary = Some(session);
        self.emit_state(ChannelRole::Primary, snapshot.state, None);
        self.emit_connections(ChannelRole::Primary);
        if let Some(forward_config) = forward {
            if let Err(error) = self.open_forward(forward_config).await {
                self.close_all().await;
                return Err(error);
            }
        }
        Ok(snapshot)
    }

    async fn open_forward(&mut self, config: ForwardConfig) -> Result<(), AppError> {
        let transport_config = config.to_transport_config();
        let kind = transport_config.kind();
        let transport = build_transport(kind)?;
        let mut session = Session::new(
            ChannelRole::Forward,
            kind,
            transport,
            self.buffer_limit,
            self.build_parser(),
        );
        if let Some(primary) = self.primary.as_ref() {
            session.format = primary.format;
            session.show_hex_offset = primary.show_hex_offset;
        }
        let sink = EventSink::new(ChannelRole::Forward, self.event_tx.clone());
        if let Err(error) = session.open(transport_config, sink).await {
            self.emit_state(
                ChannelRole::Forward,
                ChannelState::Error,
                Some(error.message.clone()),
            );
            return Err(AppError::from(error));
        }
        self.forward = Some(session);
        self.emit_state(ChannelRole::Forward, ChannelState::Open, None);
        self.emit_connections(ChannelRole::Forward);
        Ok(())
    }

    async fn close_all(&mut self) {
        let _ = self.close_role(ChannelRole::Forward).await;
        let _ = self.close_role(ChannelRole::Primary).await;
    }

    async fn close_role(&mut self, role: ChannelRole) -> Result<(), AppError> {
        self.flush_pending_rx();
        self.utf8_tails.retain(|(tail_role, _, _)| *tail_role != role);
        if role == ChannelRole::Primary {
            if let Some(mut forward) = self.forward.take() {
                let _ = forward.close().await;
                self.emit_state(ChannelRole::Forward, ChannelState::Closed, None);
                self.emit_connections(ChannelRole::Forward);
            }
        }
        let Some(mut session) = self.session_take(role) else {
            return Ok(());
        };
        let result = session.close().await.map_err(AppError::from);
        self.emit_state(role, ChannelState::Closed, None);
        self.emit_connections(role);
        result
    }

    async fn send_payload(
        &mut self,
        request: SendDataRequest,
    ) -> Result<SendResult, AppError> {
        // Flush queued RX first so the TX echo appears after data that actually
        // arrived earlier instead of jumping ahead of the coalescing window.
        self.flush_pending_rx();
        let payload = format::encode_send(request.format, &request.content, request.line_ending)?;
        let seq = self.next_display_seq();
        let (bytes_written, display, role, connection_id) = {
            let session = self
                .session_mut(request.role)
                .ok_or_else(|| AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"))?;
            let start_offset = session.tx_start_offset();
            let display = session.format_bytes_at(&payload, start_offset);
            let bytes_written = session
                .send(request.target, payload)
                .await
                .map_err(AppError::from)?;
            session.record_connection_tx(request.target, bytes_written);
            let connection_id = match request.target {
                SendTarget::Connection(id) => id,
                _ => 0,
            };
            (bytes_written, display, session.role, connection_id)
        };
        let sent_at = now_ms();
        self.log_entry(Direction::Tx, role, connection_id, sent_at, &display);
        self.send_frame(DataFrame {
            kind: FrameKind::Entry,
            role,
            direction: Direction::Tx,
            seq,
            received_at_ms: sent_at,
            connection_id,
            payload: display.into_bytes(),
        });
        Ok(SendResult { bytes_written })
    }

    async fn disconnect_connection(
        &mut self,
        role: ChannelRole,
        connection_id: ConnectionId,
    ) -> Result<(), AppError> {
        let session = self
            .session_mut(role)
            .ok_or_else(|| AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"))?;
        session
            .disconnect(connection_id)
            .await
            .map_err(AppError::from)
    }

    fn set_format(
        &mut self,
        _role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
    ) -> Result<(), AppError> {
        let mut any = false;
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            if let Some(session) = self.session_mut(role) {
                session.format = format;
                session.show_hex_offset = show_hex_offset;
                any = true;
            }
        }
        if !any {
            return Err(AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"));
        }
        self.replay_all();
        Ok(())
    }

    fn clear_buffers(&mut self, _role: ChannelRole) -> Result<(), AppError> {
        // Clear discards everything not yet shown, including the coalescing queue
        // and any half-decoded UTF-8 tail.
        self.pending_rx.clear();
        self.utf8_tails.clear();
        let mut any = false;
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            if let Some(session) = self.session_mut(role) {
                session.clear_buffer();
                any = true;
            }
        }
        if !any {
            return Err(AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"));
        }
        self.send_reset();
        self.emit_stats();
        Ok(())
    }

    fn current_stats(&mut self) -> Result<StatsEvent, AppError> {
        let Some(session) = self.primary.as_mut() else {
            return Ok(StatsEvent {
                role: ChannelRole::Primary,
                stats: ChannelStats {
                    rx_bytes_total: 0,
                    tx_bytes_total: 0,
                    rx_bytes_per_second: 0,
                    tx_bytes_per_second: 0,
                    buffer_bytes: 0,
                    buffer_limit_bytes: self.buffer_limit as u64,
                },
            });
        };
        Ok(StatsEvent {
            role: ChannelRole::Primary,
            stats: session.stats_snapshot(),
        })
    }

    fn session(&self, role: ChannelRole) -> Option<&Session> {
        match role {
            ChannelRole::Primary => self.primary.as_ref(),
            ChannelRole::Forward => self.forward.as_ref(),
        }
    }

    fn session_mut(&mut self, role: ChannelRole) -> Option<&mut Session> {
        match role {
            ChannelRole::Primary => self.primary.as_mut(),
            ChannelRole::Forward => self.forward.as_mut(),
        }
    }

    fn session_take(&mut self, role: ChannelRole) -> Option<Session> {
        match role {
            ChannelRole::Primary => self.primary.take(),
            ChannelRole::Forward => self.forward.take(),
        }
    }

    fn next_display_seq(&mut self) -> u64 {
        let seq = self.display_seq;
        self.display_seq = self.display_seq.saturating_add(1);
        seq
    }

    fn build_parser(&self) -> Box<dyn Parser> {
        parser::build_parser(&self.parser_name).unwrap_or_else(|_| parser::default_parser())
    }

    /// Swaps the display parser for both channels and re-runs it over retained
    /// raw data so the receive window stays consistent.
    fn set_parser(&mut self, name: String) -> Result<(), AppError> {
        parser::build_parser(&name)?;
        self.parser_name = name;
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            let parser = parser::build_parser(&self.parser_name)?;
            if let Some(session) = self.session_mut(role) {
                session.set_parser(parser);
            }
        }
        self.replay_all();
        Ok(())
    }

    fn set_buffer_limit(&mut self, limit_bytes: usize) -> Result<(), AppError> {
        self.flush_pending_rx();
        let clamped = limit_bytes.clamp(MIN_BUFFER_LIMIT_BYTES, MAX_BUFFER_LIMIT_BYTES);
        self.buffer_limit = clamped;
        let mut notices = Vec::new();
        for role in [ChannelRole::Primary, ChannelRole::Forward] {
            if let Some(session) = self.session_mut(role) {
                if let Some(notice) = session.ring.set_max_bytes(clamped) {
                    notices.push((role, notice));
                }
            }
        }
        for (role, notice) in notices {
            self.handle_drop(role, notice);
        }
        self.emit_stats();
        Ok(())
    }

    fn start_log(&mut self, directory: String) -> Result<LogState, AppError> {
        if directory.trim().is_empty() {
            return Err(AppError::new(
                ErrorCode::InvalidConfig,
                "请先选择日志目录",
            ));
        }
        self.stop_log();
        let handle =
            LogHandle::spawn(self.app.clone(), Path::new(directory.trim()), self.log_options.clone())?;
        self.log_state = LogState {
            is_active: true,
            directory: Some(handle.directory().display().to_string()),
            error: None,
        };
        self.log_dropped_reported = false;
        self.log = Some(handle);
        self.emit_log_state();
        Ok(self.log_state.clone())
    }

    fn stop_log(&mut self) -> LogState {
        if let Some(handle) = self.log.take() {
            handle.stop();
        }
        self.log_state = LogState::inactive();
        self.emit_log_state();
        self.log_state.clone()
    }

    fn set_log_options(&mut self, options: LogOptions) -> Result<LogState, AppError> {
        validate_timestamp_format(&options.timestamp_format)
            .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        self.log_options = options.clone();
        if let Some(handle) = self.log.as_ref() {
            handle.set_options(options);
        }
        Ok(self.log_state.clone())
    }

    fn emit_log_state(&self) {
        let _ = self.app.emit("log_state_changed", self.log_state.clone());
    }

    /// Detects a fatal writer-thread error and surfaces it as a state change.
    fn check_log_failure(&mut self) {
        let failure = self.log.as_ref().and_then(|handle| handle.poll_failure());
        let Some(message) = failure else {
            return;
        };
        let directory = self.log_state.directory.clone();
        self.log = None;
        self.log_state = LogState {
            is_active: false,
            directory,
            error: Some(message),
        };
        self.emit_log_state();
    }

    /// Pushes one displayed line group to the log writer (non-blocking).
    pub(super) fn log_entry(
        &mut self,
        direction: crate::types::Direction,
        role: ChannelRole,
        connection_id: u32,
        received_at_ms: u64,
        text: &str,
    ) {
        let Some(format) = self.session(role).map(|session| session.format) else {
            return;
        };
        let Some(handle) = self.log.as_ref() else {
            return;
        };
        let record = crate::logging::LogRecord {
            received_at_ms,
            direction,
            role,
            connection_id,
            format,
            text: text.to_string(),
        };
        if !handle.try_record(record) && !self.log_dropped_reported {
            self.log_dropped_reported = true;
            self.emit_notice(
                "warning",
                "logQueueFull",
                "日志写入队列已满，已丢弃日志行".to_string(),
                Some(role),
            );
        }
    }

}

#[cfg(test)]
mod tests {
    use super::SendDataRequest;
    use crate::transport::SendTarget;
    use crate::types::{ChannelRole, DisplayFormat, LineEnding};

    #[test]
    fn send_target_wire_format_matches_frontend() {
        assert_eq!(
            serde_json::to_string(&SendTarget::Active).unwrap_or_default(),
            "\"active\""
        );
        assert_eq!(
            serde_json::to_string(&SendTarget::Broadcast).unwrap_or_default(),
            "\"broadcast\""
        );
        assert_eq!(
            serde_json::to_string(&SendTarget::Connection(7)).unwrap_or_default(),
            "{\"connection\":7}"
        );
    }

    #[test]
    fn send_request_deserializes_target_and_defaults_to_active() {
        let request: SendDataRequest = serde_json::from_str(
            r#"{"role":"primary","content":"41","format":"hex","lineEnding":"none","target":{"connection":7}}"#,
        )
        .expect("request with target");
        assert_eq!(request.role, ChannelRole::Primary);
        assert_eq!(request.format, DisplayFormat::Hex);
        assert_eq!(request.line_ending, LineEnding::None);
        assert_eq!(request.target, SendTarget::Connection(7));

        let legacy: SendDataRequest = serde_json::from_str(
            r#"{"role":"primary","content":"hi","format":"ascii","lineEnding":"crlf"}"#,
        )
        .expect("request without target");
        assert_eq!(legacy.target, SendTarget::Active);
    }

    #[test]
    fn forward_config_wire_format_matches_frontend() {
        let directed: crate::transport::ForwardConfig = serde_json::from_str(
            r#"{"mode":"directed","target":{"kind":"tcpClient","remoteHost":"127.0.0.1","remotePort":7000,"reconnect":{"enabled":true,"initialDelayMs":1000,"maxDelayMs":10000}}}"#,
        )
        .expect("directed forward config");
        assert_eq!(
            directed.to_transport_config().kind(),
            crate::transport::config::TransportKind::TcpClient
        );
        assert!(matches!(
            directed.to_transport_config(),
            crate::transport::TransportConfig::TcpClient(_)
        ));

        let server: crate::transport::ForwardConfig = serde_json::from_str(
            r#"{"mode":"server","target":{"kind":"tcpServer","bindAddress":"0.0.0.0","listenPort":9001}}"#,
        )
        .expect("server forward config");
        assert!(matches!(
            server.to_transport_config(),
            crate::transport::TransportConfig::TcpServer(_)
        ));
    }
}
