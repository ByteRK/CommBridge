//! Command enum and the cloneable handle used by Tauri commands.

use tokio::sync::{mpsc, oneshot};

use crate::channel::manager::types::{
    DataChannel, SendDataRequest, SendResult, StatsEvent,
};
use crate::channel::session::ChannelSnapshot;
use crate::error::AppError;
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
        receiver
            .await
            .map_err(|_| AppError::internal(missing))?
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
        self.request(
            ManagerCommand::GetStats { reply },
            receiver,
            "统计无响应",
        )
        .await
    }
}
