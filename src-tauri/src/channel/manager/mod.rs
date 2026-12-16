//! Single-owner channel actor. Commands are serialized through one task; the
//! transport event channel is the only inbound data path. A single active
//! primary channel may carry one optional forwarding leg (serial or TCP client
//! source).

mod events;
mod handle;
mod types;

pub use handle::{ManagerCommand, ManagerHandle};
pub use types::{DataChannel, ScriptStateEvent, SendDataRequest, SendResult, StatsEvent};

use std::path::Path;
use std::time::Duration;

use bytes::Bytes;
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
use crate::script::{self, ScriptAction, ScriptHost, ScriptOptions, ScriptTarget};
use crate::transport::config::TransportKind;
use crate::transport::{
    build_transport, ConnectionInfo, EventSink, ForwardConfig, SendTarget, TaggedEvent,
    TransportConfig,
};
use crate::types::{now_ms, ChannelRole, ChannelState, ConnectionId, Direction, DisplayFormat};

/// Received bytes waiting for the coalescing window to close. Consecutive
/// chunks from the same role/connection are appended to one entry, so a serial
/// driver that returns one byte per read still renders as one hex line.
struct PendingRx {
    role: ChannelRole,
    connection_id: ConnectionId,
    /// Display annotation bits (`FRAME_FLAG_*`) captured with this burst.
    flags: u16,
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
    /// Monotonic id assigned to each new session; transport events carry it so
    /// the manager can ignore late events from a replaced session.
    next_generation: u64,
    /// Forwarding server: the client whose RX is currently forwarded to the
    /// primary channel. `None` means every client is display-only.
    forward_rx_owner: Option<ConnectionId>,
    /// When true a newly accepted (or promoted) client automatically receives
    /// RX. Mirrors the "自动放行 RX" checkbox and defaults to on.
    auto_allow_forward_rx: bool,
    /// Configured send script (source + timer) for non-forward mode.
    script_options: Option<ScriptOptions>,
    script_host: Option<ScriptHost>,
    script_actions_tx: mpsc::UnboundedSender<ScriptAction>,
    script_actions_rx: mpsc::UnboundedReceiver<ScriptAction>,
    script_queue_dropped: bool,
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
    /// `script_options` is prepared from the persisted configuration at startup
    /// so the first channel open does not depend on the UI pushing it first.
    pub fn spawn(app: AppHandle, script_options: Option<ScriptOptions>) -> ManagerHandle {
        let (command_tx, command_rx) = mpsc::channel(MANAGER_COMMAND_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(MANAGER_EVENT_CAPACITY);
        let (script_actions_tx, script_actions_rx) = mpsc::unbounded_channel();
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
            next_generation: 0,
            forward_rx_owner: None,
            auto_allow_forward_rx: true,
            script_options,
            script_host: None,
            script_actions_tx,
            script_actions_rx,
            script_queue_dropped: false,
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
                        self.handle_event(tagged.role, tagged.generation, tagged.event).await;
                    }
                }
                action = self.script_actions_rx.recv() => {
                    if let Some(action) = action {
                        self.handle_script_action(action).await;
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
            ManagerCommand::SetForwardDirection {
                connection_id,
                tx_enabled,
                rx_enabled,
                reply,
            } => {
                let result = self.set_forward_direction(connection_id, tx_enabled, rx_enabled);
                let _ = reply.send(result);
            }
            ManagerCommand::SetAutoAllowForwardRx { enabled, reply } => {
                let result = self.set_auto_allow_forward_rx(enabled);
                let _ = reply.send(result);
            }
            ManagerCommand::SetScript { options, reply } => {
                let result = self.set_script(options);
                let _ = reply.send(result);
            }
            ManagerCommand::GetScriptState { reply } => {
                let _ = reply.send(Ok(self.script_state()));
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
        self.forward_rx_owner = None;
        if let Some(forward_config) = &forward {
            forward_config
                .validate_against(&config)
                .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        }
        let kind = config.kind();
        let transport = build_transport(kind)?;
        let generation = self.next_generation();
        let mut session = Session::new(ChannelRole::Primary, kind, transport, self.buffer_limit);
        session.generation = generation;
        let sink =
            EventSink::with_generation(ChannelRole::Primary, self.event_tx.clone(), generation);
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
        self.restart_script();
        Ok(snapshot)
    }

    async fn open_forward(&mut self, config: ForwardConfig) -> Result<(), AppError> {
        self.forward_rx_owner = None;
        let transport_config = config.to_transport_config();
        let kind = transport_config.kind();
        let transport = build_transport(kind)?;
        let generation = self.next_generation();
        let mut session = Session::new(ChannelRole::Forward, kind, transport, self.buffer_limit);
        session.generation = generation;
        if let Some(primary) = self.primary.as_ref() {
            session.format = primary.format;
            session.show_hex_offset = primary.show_hex_offset;
        }
        let sink =
            EventSink::with_generation(ChannelRole::Forward, self.event_tx.clone(), generation);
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
        self.utf8_tails
            .retain(|(tail_role, _, _)| *tail_role != role);
        if role == ChannelRole::Primary {
            self.forward_rx_owner = None;
            self.stop_script();
            if let Some(mut forward) = self.forward.take() {
                let _ = forward.close().await;
                self.emit_state(ChannelRole::Forward, ChannelState::Closed, None);
                self.emit_connections(ChannelRole::Forward);
            }
        } else {
            self.forward_rx_owner = None;
        }
        let Some(mut session) = self.session_take(role) else {
            return Ok(());
        };
        let result = session.close().await.map_err(AppError::from);
        self.emit_state(role, ChannelState::Closed, None);
        self.emit_connections(role);
        result
    }

    async fn send_payload(&mut self, request: SendDataRequest) -> Result<SendResult, AppError> {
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
            flags: 0,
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
        // "Only new data": flush whatever already arrived under the old format,
        // then switch without replaying the retained buffer. This keeps the
        // receive/send echo history intact instead of resetting the UI.
        self.flush_pending_rx();
        self.clear_utf8_tails();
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

    fn next_generation(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        self.next_generation
    }

    /// True when the forwarding leg is a TCP server (server passthrough).
    fn forward_is_server(&self) -> bool {
        self.forward
            .as_ref()
            .is_some_and(|session| session.kind == TransportKind::TcpServer)
    }

    /// Updates the per-client TX/RX switches of the forwarding server. RX is
    /// exclusive: enabling it for one client disables it for every other.
    fn set_forward_direction(
        &mut self,
        connection_id: ConnectionId,
        tx_enabled: Option<bool>,
        rx_enabled: Option<bool>,
    ) -> Result<(), AppError> {
        if !self.forward_is_server() {
            return Err(AppError::new(
                ErrorCode::UnsupportedOperation,
                "仅转发的服务端模式支持设备方向控制",
            ));
        }
        let session = self
            .forward
            .as_mut()
            .ok_or_else(|| AppError::new(ErrorCode::ChannelNotOpen, "转发通道未打开"))?;
        let Some(index) = session
            .connections
            .iter()
            .position(|connection| connection.id == connection_id)
        else {
            return Err(AppError::new(
                ErrorCode::ConnectionNotFound,
                format!("连接 {connection_id} 不存在或已断开"),
            ));
        };
        if let Some(enabled) = tx_enabled {
            session.connections[index].tx_enabled = enabled;
        }
        if let Some(enabled) = rx_enabled {
            if enabled {
                assign_rx_exclusive(&mut session.connections, connection_id);
                self.forward_rx_owner = Some(connection_id);
            } else {
                session.connections[index].rx_enabled = false;
                if self.forward_rx_owner == Some(connection_id) {
                    self.forward_rx_owner = None;
                }
            }
        }
        self.emit_connections(ChannelRole::Forward);
        Ok(())
    }

    fn set_auto_allow_forward_rx(&mut self, enabled: bool) -> Result<(), AppError> {
        self.auto_allow_forward_rx = enabled;
        if enabled {
            self.assign_forward_rx_to_first();
        }
        self.emit_connections(ChannelRole::Forward);
        Ok(())
    }

    fn set_script(&mut self, options: Option<ScriptOptions>) -> Result<(), AppError> {
        if let Some(options) = &options {
            script::validate(&options.source)
                .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        }
        self.script_options = options;
        self.restart_script();
        Ok(())
    }

    /// Starts or stops the script for the current channel state. Scripts are
    /// intentionally limited to non-forwarding mode.
    fn restart_script(&mut self) {
        self.stop_script();
        if self.forward.is_some() {
            return;
        }
        let Some(primary) = self.primary.as_ref() else {
            return;
        };
        if primary.state != ChannelState::Open {
            return;
        }
        let Some(options) = self.script_options.clone() else {
            return;
        };
        match ScriptHost::spawn(options, self.script_actions_tx.clone()) {
            Ok(host) => {
                self.script_host = Some(host);
                self.script_queue_dropped = false;
                self.emit_script_state(None);
            }
            Err(message) => {
                self.emit_script_state(Some(message.clone()));
                self.emit_notice("error", "script", message, None);
            }
        }
    }

    fn stop_script(&mut self) {
        let was_running = self.script_host.is_some();
        if let Some(mut host) = self.script_host.take() {
            host.stop();
        }
        // A script that ended on its own (compile/runtime error) leaves its last
        // action queued. Discard whatever the stopped generation produced so a
        // freshly restarted script cannot be stopped by a previous failure.
        while self.script_actions_rx.try_recv().is_ok() {}
        self.script_queue_dropped = false;
        if was_running {
            self.emit_script_state(None);
        }
    }

    fn script_state(&self) -> ScriptStateEvent {
        let running = self.script_host.is_some();
        ScriptStateEvent {
            running,
            name: if running {
                self.script_options
                    .as_ref()
                    .map(|options| options.name.clone())
            } else {
                None
            },
            error: None,
        }
    }

    fn emit_script_state(&self, error: Option<String>) {
        let mut state = self.script_state();
        state.error = error;
        let _ = self.app.emit("script_state_changed", state);
    }

    async fn handle_script_action(&mut self, action: ScriptAction) {
        match action {
            ScriptAction::Send { target, bytes } => {
                let target = match target {
                    ScriptTarget::Active => SendTarget::Active,
                    ScriptTarget::Connection(id) => SendTarget::Connection(id),
                };
                if let Err(error) = self.send_script_payload(target, bytes).await {
                    self.emit_notice(
                        "warning",
                        "scriptSend",
                        format!("脚本发送失败: {}", error.message),
                        None,
                    );
                }
            }
            ScriptAction::Notice { level, message } => {
                self.emit_notice(&level, "script", message, None);
            }
            ScriptAction::Failed { message } => {
                self.emit_notice("error", "script", message.clone(), None);
                self.stop_script();
                self.emit_script_state(Some(message));
            }
        }
    }

    /// Sends raw bytes produced by a script through the primary channel. The
    /// normal display echo/log entry is kept so script traffic is visible.
    async fn send_script_payload(
        &mut self,
        target: SendTarget,
        bytes: Vec<u8>,
    ) -> Result<(), AppError> {
        self.flush_pending_rx();
        let payload = Bytes::from(bytes);
        let seq = self.next_display_seq();
        let (display, role, connection_id) = {
            let session = self
                .primary
                .as_mut()
                .ok_or_else(|| AppError::new(ErrorCode::ChannelNotOpen, "当前通道未打开"))?;
            let start_offset = session.tx_start_offset();
            let display = session.format_bytes_at(&payload, start_offset);
            let written = session
                .send(target, payload)
                .await
                .map_err(AppError::from)?;
            session.record_connection_tx(target, written);
            let connection_id = match target {
                SendTarget::Connection(id) => id,
                _ => 0,
            };
            (display, session.role, connection_id)
        };
        let sent_at = now_ms();
        self.log_entry(Direction::Tx, role, connection_id, sent_at, &display);
        self.send_frame(DataFrame {
            kind: FrameKind::Entry,
            role,
            direction: Direction::Tx,
            flags: 0,
            seq,
            received_at_ms: sent_at,
            connection_id,
            payload: display.into_bytes(),
        });
        Ok(())
    }

    /// Gives RX to the earliest connected client when nobody owns it and the
    /// "自动放行 RX" option is enabled. Called on connect, disconnect and when
    /// the option is switched on; a manually selected owner is never stolen.
    fn assign_forward_rx_to_first(&mut self) {
        if self.forward_rx_owner.is_some() || !self.forward_is_server() {
            return;
        }
        let Some(session) = self.forward.as_mut() else {
            return;
        };
        let Some(owner_id) = session.connections.first().map(|connection| connection.id) else {
            return;
        };
        assign_rx_exclusive(&mut session.connections, owner_id);
        self.forward_rx_owner = Some(owner_id);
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
            return Err(AppError::new(ErrorCode::InvalidConfig, "请先选择日志目录"));
        }
        self.stop_log();
        let handle = LogHandle::spawn(
            self.app.clone(),
            Path::new(directory.trim()),
            self.log_options.clone(),
        )?;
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
        let Some((format, peer)) = self.session(role).map(|session| {
            // 一对多时把连接的对端标识（ip:port）一并写进日志，便于区分客户端。
            let peer = session
                .connections
                .iter()
                .find(|connection| connection.id == connection_id)
                .map(|connection| connection.label.trim().to_string())
                .filter(|label| !label.is_empty());
            (session.format, peer)
        }) else {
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
            peer,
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

/// Marks `owner` as the only RX-enabled connection. Kept as a free function so
/// the exclusivity rule is unit-testable without a running manager/app handle.
fn assign_rx_exclusive(connections: &mut [ConnectionInfo], owner: ConnectionId) {
    for connection in connections {
        connection.rx_enabled = connection.id == owner;
    }
}

/// Clients that should receive a primary TX chunk (turn off TX to exclude one).
fn enabled_tx_targets(connections: &[ConnectionInfo]) -> Vec<ConnectionId> {
    connections
        .iter()
        .filter(|connection| connection.tx_enabled)
        .map(|connection| connection.id)
        .collect()
}

/// Only the RX owner of a forwarding server writes back to the primary channel.
fn rx_forward_allowed(
    is_forward_server: bool,
    owner: Option<ConnectionId>,
    connection_id: ConnectionId,
) -> bool {
    !is_forward_server || owner == Some(connection_id)
}

#[cfg(test)]
mod tests {
    use super::{assign_rx_exclusive, enabled_tx_targets, rx_forward_allowed, SendDataRequest};
    use crate::transport::{ConnectionInfo, SendTarget};
    use crate::types::{ChannelRole, ConnectionId, ConnectionState, DisplayFormat, LineEnding};

    fn connection(id: ConnectionId, tx_enabled: bool, rx_enabled: bool) -> ConnectionInfo {
        ConnectionInfo {
            id,
            label: format!("192.0.2.{id}:5000"),
            state: ConnectionState::Connected,
            rx_bytes: 0,
            tx_bytes: 0,
            tx_enabled,
            rx_enabled,
        }
    }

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

    #[test]
    fn rx_assignment_is_exclusive() {
        let mut connections = vec![
            connection(1, true, true),
            connection(2, true, false),
            connection(3, true, false),
        ];
        assign_rx_exclusive(&mut connections, 2);
        assert!(!connections[0].rx_enabled);
        assert!(connections[1].rx_enabled);
        assert!(!connections[2].rx_enabled);

        let mut connections = vec![connection(1, true, true), connection(2, true, false)];
        assign_rx_exclusive(&mut connections, 1);
        assert!(connections[0].rx_enabled);
        assert!(!connections[1].rx_enabled);
    }

    #[test]
    fn earliest_connection_becomes_rx_owner_after_handover() {
        let mut connections = vec![
            connection(1, true, true),
            connection(2, true, false),
            connection(3, true, false),
        ];
        assign_rx_exclusive(&mut connections, 1);
        connections.remove(0);
        let next = connections.first().map(|connection| connection.id);
        assert_eq!(next, Some(2));
        assign_rx_exclusive(&mut connections, next.unwrap_or_default());
        assert!(connections[0].rx_enabled);
        assert!(!connections[1].rx_enabled);
    }

    #[test]
    fn connection_info_wire_format_includes_direction_switches() {
        let value = serde_json::to_value(connection(7, false, true)).expect("serialize");
        assert_eq!(value["txEnabled"], false);
        assert_eq!(value["rxEnabled"], true);
        assert_eq!(value["id"], 7);
    }

    #[test]
    fn tx_targets_skip_disabled_clients() {
        let connections = vec![
            connection(1, true, false),
            connection(2, false, false),
            connection(3, true, true),
        ];
        assert_eq!(enabled_tx_targets(&connections), vec![1, 3]);
        assert!(enabled_tx_targets(&[]).is_empty());
    }

    #[test]
    fn rx_is_forwarded_only_for_the_owner() {
        assert!(rx_forward_allowed(true, Some(2), 2));
        assert!(!rx_forward_allowed(true, Some(2), 1));
        assert!(!rx_forward_allowed(true, None, 1));
        // Directed forwarding has no per-client owner and keeps the old path.
        assert!(rx_forward_allowed(false, None, 1));
    }
}
