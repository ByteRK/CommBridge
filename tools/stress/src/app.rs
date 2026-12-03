//! Launches the real CommBridge binary and drives it through the WebView2
//! DevTools protocol, so every measurement goes through the same IPC, ring
//! buffer and formatting path a user would hit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;

use crate::Result;

pub struct App {
    child: Child,
    pub pid: u32,
    cdp: Arc<Cdp>,
}

impl App {
    /// Starts the executable with remote debugging enabled and waits until the
    /// webview is ready to accept `invoke` calls.
    pub async fn launch(exe: &Path, cdp_port: u16) -> Result<Self> {
        let exe = std::fs::canonicalize(exe)?;
        let workdir: PathBuf = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut command = Command::new(&exe);
        command
            .current_dir(&workdir)
            .env(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                format!("--remote-debugging-port={cdp_port}"),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = command.spawn()?;
        let pid = child.id();

        let ws_url = match wait_for_devtools(cdp_port, Duration::from_secs(45)).await {
            Ok(url) => url,
            Err(error) => {
                // Never leave a half-started app behind holding the DevTools port.
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                return Err(error);
            }
        };
        let cdp = Arc::new(Cdp::connect(&ws_url).await?);
        wait_for_app_ready(&cdp, Duration::from_secs(30)).await?;
        Ok(Self { child, pid, cdp })
    }

    pub async fn invoke(&self, command: &str, args: Value) -> Result<Value> {
        self.cdp.invoke(command, args).await
    }

    pub async fn eval(&self, expression: &str) -> Result<Value> {
        self.cdp.eval(expression).await
    }

    pub async fn open_channel(&self, config: Value) -> Result<Value> {
        self.invoke("open_channel", json!({ "config": config, "forward": null }))
            .await
    }

    pub async fn close_channel(&self) -> Result<()> {
        self.invoke("close_channel", json!({ "role": "primary" }))
            .await?;
        Ok(())
    }

    /// `(rx_total, tx_total)` as reported by the backend statistics.
    pub async fn totals(&self) -> Result<(u64, u64)> {
        let value = self.invoke("get_stats", json!({})).await?;
        let stats = &value["stats"];
        Ok((
            stats["rxBytesTotal"].as_u64().unwrap_or(0),
            stats["txBytesTotal"].as_u64().unwrap_or(0),
        ))
    }

    pub async fn rx_total(&self) -> Result<u64> {
        Ok(self.totals().await?.0)
    }

    /// Sends a text payload exactly as the send box would (`ascii`, no line
    /// ending, broadcast/active target).
    pub async fn send_ascii(&self, content: &str) -> Result<usize> {
        let value = self
            .invoke(
                "send_data",
                json!({
                    "request": {
                        "role": "primary",
                        "content": content,
                        "format": "ascii",
                        "lineEnding": "none",
                        "target": "active"
                    }
                }),
            )
            .await?;
        Ok(value["bytesWritten"].as_u64().unwrap_or(0) as usize)
    }

    pub async fn start_log(&self, directory: &str) -> Result<()> {
        self.invoke("start_log", json!({ "directory": directory }))
            .await?;
        Ok(())
    }

    pub fn kill(&mut self) -> Result<()> {
        // /T also reaps the msedgewebview2.exe children.
        let _ = Command::new("taskkill")
            .args(["/PID", &self.pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = Command::new("taskkill")
                .args(["/PID", &self.pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = self.child.wait();
        }
    }
}

/// Minimal HTTP/1.1 GET against the DevTools endpoint. The endpoint keeps the
/// connection open, so the read stops as soon as `Content-Length` is satisfied.
async fn http_get(port: u16, path: &str) -> Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 8192];
    let _ = timeout(Duration::from_secs(3), async {
        loop {
            if response_complete(&buffer) {
                break;
            }
            match stream.read(&mut chunk).await {
                Ok(0) => break,
                Ok(count) => buffer.extend_from_slice(&chunk[..count]),
                Err(_) => break,
            }
        }
    })
    .await;
    Ok(String::from_utf8_lossy(&buffer).to_string())
}

fn header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

fn response_complete(buffer: &[u8]) -> bool {
    let Some(end) = header_end(buffer) else {
        return false;
    };
    let headers = String::from_utf8_lossy(&buffer[..end]).to_ascii_lowercase();
    let Some(length) = headers.lines().find_map(|line| {
        line.strip_prefix("content-length:")
            .and_then(|value| value.trim().parse::<usize>().ok())
    }) else {
        return false;
    };
    buffer.len() >= end + length
}

async fn wait_for_devtools(port: u16, limit: Duration) -> Result<String> {
    let deadline = tokio::time::Instant::now() + limit;
    let mut last_error = String::new();
    while tokio::time::Instant::now() < deadline {
        match http_get(port, "/json").await {
            Ok(raw) => {
                let body = raw
                    .split_once("\r\n\r\n")
                    .map(|(_, body)| body)
                    .unwrap_or(raw.as_str());
                if let Ok(targets) = serde_json::from_str::<Value>(body) {
                    if let Some(url) = targets
                        .as_array()
                        .and_then(|list| list.iter().find(|target| target["type"] == "page"))
                        .and_then(|target| target["webSocketDebuggerUrl"].as_str())
                    {
                        return Ok(url.to_string());
                    }
                }
                last_error = format!(
                    "no page target in: {}",
                    body.chars().take(160).collect::<String>()
                );
            }
            Err(error) => last_error = error.to_string(),
        }
        sleep(Duration::from_millis(250)).await;
    }
    Err(format!("DevTools endpoint on {port} never became ready: {last_error}").into())
}

async fn wait_for_app_ready(cdp: &Cdp, limit: Duration) -> Result<()> {
    let deadline = tokio::time::Instant::now() + limit;
    while tokio::time::Instant::now() < deadline {
        let ready = cdp
            .eval("Boolean(window.__TAURI_INTERNALS__) && document.readyState === 'complete'")
            .await
            .unwrap_or(Value::Bool(false));
        if ready.as_bool() == Some(true) {
            // The app attaches its binary data channel on mount; give it a beat.
            sleep(Duration::from_millis(800)).await;
            return Ok(());
        }
        sleep(Duration::from_millis(250)).await;
    }
    Err("CommBridge page did not finish booting".into())
}

struct Cdp {
    writer: mpsc::UnboundedSender<String>,
    calls: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    next_id: AtomicU64,
}

impl Cdp {
    async fn connect(url: &str) -> Result<Self> {
        let (socket, _) = tokio_tungstenite::connect_async(url).await?;
        let (mut sink, mut stream) = socket.split();
        let (writer, mut write_rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(message) = write_rx.recv().await {
                if sink.send(Message::Text(message)).await.is_err() {
                    break;
                }
            }
        });

        let calls: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let pending = calls.clone();
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let Ok(value) = serde_json::from_str::<Value>(message.to_text().unwrap_or("")) else {
                    continue;
                };
                if let Some(id) = value["id"].as_u64() {
                    if let Some(sender) = pending.lock().await.remove(&id) {
                        let _ = sender.send(value);
                    }
                }
            }
        });

        Ok(Self {
            writer,
            calls,
            next_id: AtomicU64::new(0),
        })
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (sender, receiver) = oneshot::channel();
        self.calls.lock().await.insert(id, sender);
        let payload = json!({ "id": id, "method": method, "params": params });
        self.writer.send(payload.to_string())?;
        let response = timeout(Duration::from_secs(60), receiver).await??;
        if let Some(error) = response.get("error") {
            return Err(format!("CDP {method} failed: {error}").into());
        }
        Ok(response.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn eval(&self, expression: &str) -> Result<Value> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
            )
            .await?;
        if let Some(details) = result.get("exceptionDetails") {
            let text = details["exception"]["description"]
                .as_str()
                .or_else(|| details["exception"]["value"].as_str())
                .map(str::to_string)
                .unwrap_or_else(|| details.to_string());
            return Err(format!("evaluate failed: {text}").into());
        }
        Ok(result
            .get("result")
            .and_then(|inner| inner.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn invoke(&self, command: &str, args: Value) -> Result<Value> {
        // Catch inside the page so a rejected command surfaces its real
        // `{code, message}` payload instead of a generic CDP exception.
        let expression = format!(
            "(async () => {{ try {{ return {{ ok: true, value: await window.__TAURI_INTERNALS__.invoke({}, {}) }}; }}\
             catch (error) {{ return {{ ok: false, code: error && error.code, \
             message: (error && error.message) || String(error) }}; }} }})()",
            serde_json::to_string(command)?,
            serde_json::to_string(&args)?
        );
        let value = self.eval(&expression).await?;
        if value["ok"].as_bool() == Some(true) {
            return Ok(value["value"].clone());
        }
        let code = value["code"].as_str().unwrap_or("unknown");
        let message = value["message"].as_str().unwrap_or("no message");
        Err(format!("invoke {command} failed [{code}]: {message}").into())
    }
}
