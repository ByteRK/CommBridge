//! Single-owner channel actor. Commands are serialized through one task; the
//! transport event channel is the only inbound data path. A single active
//! primary channel may carry one optional forwarding leg (serial forwarding).

mod events;
mod handle;
mod types;

pub use handle::{ManagerCommand, ManagerHandle};
pub use types::{DataChannel, SendDataRequest, SendResult, StatsEvent};

use std::time::Duration;

use tauri::AppHandle;
use tokio::sync::mpsc;

use crate::channel::session::{ChannelSnapshot, ChannelStats, Session};
use crate::constants::{
    DEFAULT_BUFFER_LIMIT_BYTES, MANAGER_COMMAND_CAPACITY, MANAGER_EVENT_CAPACITY,
    MAX_BUFFER_LIMIT_BYTES, MIN_BUFFER_LIMIT_BYTES, STATS_EMIT_INTERVAL_MS,
};
use crate::error::{AppError, ErrorCode};
use crate::format;
use crate::ipc::data_frame::{DataFrame, FrameKind};
use crate::transport::{
    build_transport, EventSink, ForwardConfig, SendTarget, TaggedEvent, TransportConfig,
};
use crate::types::{now_ms, ChannelRole, ChannelState, ConnectionId, DisplayFormat};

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
        };
        tauri::async_runtime::spawn(manager.run());
        ManagerHandle::new(command_tx)
    }

    async fn run(mut self) {
        let mut ticker = tokio::time::interval(Duration::from_millis(STATS_EMIT_INTERVAL_MS));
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
                _ = ticker.tick() => self.emit_stats(),
            }
        }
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
        }
    }

    async fn open_channel(
        &mut self,
        config: TransportConfig,
        forward: Option<ForwardConfig>,
    ) -> Result<ChannelSnapshot, AppError> {
        self.close_all().await;
        if let Some(forward_config) = &forward {
            forward_config
                .validate_against(&config)
                .map_err(|message| AppError::new(ErrorCode::InvalidConfig, message))?;
        }
        let kind = config.kind();
        let transport = build_transport(kind)?;
        let mut session = Session::new(ChannelRole::Primary, kind, transport, self.buffer_limit);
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
        let mut session =
            Session::new(ChannelRole::Forward, kind, transport, self.buffer_limit);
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
        self.send_frame(DataFrame {
            kind: FrameKind::Entry,
            role,
            direction: crate::types::Direction::Tx,
            seq,
            received_at_ms: now_ms(),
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
