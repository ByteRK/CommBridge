//! Command enum and the cloneable handle used by Tauri commands.

use tokio::sync::{mpsc, oneshot};

use crate::channel::manager::types::{DataChannel, SendDataRequest, SendResult, StatsEvent};
use crate::channel::manager::ScriptStateEvent;
use crate::channel::session::ChannelSnapshot;
use crate::error::AppError;
use crate::logging::{LogOptions, LogState};
use crate::script::ScriptOptions;
use crate::transport::ForwardConfig;
use crate::transport::TransportConfig;
use crate::types::{ChannelRole, ConnectionId, DisplayFormat};

pub enum ManagerCommand {
    AttachDataChannel(DataChannel),
    Open {
        config: TransportConfig,
        forward: Option<ForwardConfig>,
        reply: oneshot::Sender<Result<ChannelSnapshot, AppError>>,
    },
    Close {
        role: ChannelRole,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    Send {
        request: SendDataRequest,
        reply: oneshot::Sender<Result<SendResult, AppError>>,
    },
    SetFormat {
        role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    ClearBuffer {
        role: ChannelRole,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    Disconnect {
        role: ChannelRole,
        connection_id: ConnectionId,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    SetBufferLimit {
        limit_bytes: usize,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    StartLog {
        directory: String,
        reply: oneshot::Sender<Result<LogState, AppError>>,
    },
    StopLog {
        reply: oneshot::Sender<Result<LogState, AppError>>,
    },
    SetLogOptions {
        options: LogOptions,
        reply: oneshot::Sender<Result<LogState, AppError>>,
    },
    SetForwardDirection {
        connection_id: ConnectionId,
        tx_enabled: Option<bool>,
        rx_enabled: Option<bool>,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    SetAutoAllowForwardRx {
        enabled: bool,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    SetScript {
        options: Option<ScriptOptions>,
        reply: oneshot::Sender<Result<(), AppError>>,
    },
    GetScriptState {
        reply: oneshot::Sender<Result<ScriptStateEvent, AppError>>,
    },
    GetStats {
        reply: oneshot::Sender<Result<StatsEvent, AppError>>,
    },
}

#[derive(Clone)]
pub struct ManagerHandle {
    tx: mpsc::Sender<ManagerCommand>,
}

impl ManagerHandle {
    pub fn new(tx: mpsc::Sender<ManagerCommand>) -> Self {
        Self { tx }
    }

    async fn request<T>(
        &self,
        command: ManagerCommand,
        receiver: oneshot::Receiver<Result<T, AppError>>,
        missing: &str,
    ) -> Result<T, AppError> {
        self.tx
            .send(command)
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))?;
        receiver.await.map_err(|_| AppError::internal(missing))?
    }

    pub async fn attach_data_channel(&self, channel: DataChannel) -> Result<(), AppError> {
        self.tx
            .send(ManagerCommand::AttachDataChannel(channel))
            .await
            .map_err(|_| AppError::internal("通道管理器已停止"))
    }

    pub async fn open(
        &self,
        config: TransportConfig,
        forward: Option<ForwardConfig>,
    ) -> Result<ChannelSnapshot, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::Open {
                config,
                forward,
                reply,
            },
            receiver,
            "打开通道无响应",
        )
        .await
    }

    pub async fn close(&self, role: ChannelRole) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::Close { role, reply },
            receiver,
            "关闭通道无响应",
        )
        .await
    }

    pub async fn send(&self, request: SendDataRequest) -> Result<SendResult, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::Send { request, reply },
            receiver,
            "发送无响应",
        )
        .await
    }

    pub async fn set_format(
        &self,
        role: ChannelRole,
        format: DisplayFormat,
        show_hex_offset: bool,
    ) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetFormat {
                role,
                format,
                show_hex_offset,
                reply,
            },
            receiver,
            "格式切换无响应",
        )
        .await
    }

    pub async fn clear_buffer(&self, role: ChannelRole) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::ClearBuffer { role, reply },
            receiver,
            "清空缓冲无响应",
        )
        .await
    }

    pub async fn disconnect(
        &self,
        role: ChannelRole,
        connection_id: ConnectionId,
    ) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::Disconnect {
                role,
                connection_id,
                reply,
            },
            receiver,
            "断开连接无响应",
        )
        .await
    }

    pub async fn get_stats(&self) -> Result<StatsEvent, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(ManagerCommand::GetStats { reply }, receiver, "统计无响应")
            .await
    }

    pub async fn set_buffer_limit(&self, limit_bytes: usize) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetBufferLimit { limit_bytes, reply },
            receiver,
            "设置缓冲上限无响应",
        )
        .await
    }

    pub async fn start_log(&self, directory: String) -> Result<LogState, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::StartLog { directory, reply },
            receiver,
            "启动日志无响应",
        )
        .await
    }

    pub async fn stop_log(&self) -> Result<LogState, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::StopLog { reply },
            receiver,
            "停止日志无响应",
        )
        .await
    }

    pub async fn set_log_options(&self, options: LogOptions) -> Result<LogState, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetLogOptions { options, reply },
            receiver,
            "设置日志选项无响应",
        )
        .await
    }

    pub async fn set_forward_direction(
        &self,
        connection_id: ConnectionId,
        tx_enabled: Option<bool>,
        rx_enabled: Option<bool>,
    ) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetForwardDirection {
                connection_id,
                tx_enabled,
                rx_enabled,
                reply,
            },
            receiver,
            "设置设备转发方向无响应",
        )
        .await
    }

    pub async fn set_auto_allow_forward_rx(&self, enabled: bool) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetAutoAllowForwardRx { enabled, reply },
            receiver,
            "设置自动放行 RX 无响应",
        )
        .await
    }

    pub async fn set_script(&self, options: Option<ScriptOptions>) -> Result<(), AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::SetScript { options, reply },
            receiver,
            "设置脚本无响应",
        )
        .await
    }

    pub async fn script_state(&self) -> Result<ScriptStateEvent, AppError> {
        let (reply, receiver) = oneshot::channel();
        self.request(
            ManagerCommand::GetScriptState { reply },
            receiver,
            "获取脚本状态无响应",
        )
        .await
    }
}
