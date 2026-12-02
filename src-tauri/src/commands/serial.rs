//! Serial port discovery command.

use serde::Serialize;

use crate::error::{AppError, ErrorCode};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialPortInfo {
    pub port_name: String,
    pub port_type: String,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
}

#[tauri::command]
pub async fn list_serial_ports() -> Result<Vec<SerialPortInfo>, AppError> {
    tokio::task::spawn_blocking(list_serial_ports_blocking)
        .await
        .map_err(|error| AppError::internal(format!("枚举串口任务失败: {error}")))?
}

fn list_serial_ports_blocking() -> Result<Vec<SerialPortInfo>, AppError> {
    let ports = serialport::available_ports().map_err(|error| {
        AppError::new(
            ErrorCode::SerialPortNotFound,
            format!("枚举串口失败: {error}"),
        )
    })?;
    Ok(ports
        .into_iter()
        .map(|port| {
            let (port_type, vid, pid) = match port.port_type {
                serialport::SerialPortType::UsbPort(info) => {
                    ("usb".to_string(), Some(info.vid), Some(info.pid))
                }
                serialport::SerialPortType::PciPort => ("pci".to_string(), None, None),
                serialport::SerialPortType::BluetoothPort => ("bluetooth".to_string(), None, None),
                serialport::SerialPortType::Unknown => ("unknown".to_string(), None, None),
            };
            SerialPortInfo {
                port_name: port.port_name,
                port_type,
                vid,
                pid,
            }
        })
        .collect())
}
