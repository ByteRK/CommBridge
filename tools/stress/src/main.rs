//! CommBridge stress harness.
//!
//! Drives the *real* release binary through WebView2 DevTools + Tauri IPC, so
//! the numbers cover the whole product path (transport -> ring buffer ->
//! formatter -> binary IPC -> UI) rather than a synthetic loopback.
//!
//! Usage:
//!   cargo run --release -- tcp-concurrency --exe ..\src-tauri\target\release\CommBridge.exe
//!   cargo run --release -- tcp-throughput  --exe ... --clients 8 --seconds 30
//!   cargo run --release -- ws-limit        --exe ...
//!   cargo run --release -- serial          --exe ... --port COM4 --peer COM5 --baud 115200
//!   cargo run --release -- script-reply    --exe ...
//!   cargo run --release -- reconnect       --exe ... --cycles 6
//!   cargo run --release -- soak            --exe ... --minutes 32 --csv soak.csv

mod app;
mod metrics;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::SinkExt;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};

use app::App;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|item| item == name)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn text(args: &[String], name: &str, default: &str) -> String {
    flag(args, name).unwrap_or(default).to_string()
}

fn number<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    flag(args, name)
        .and_then(|value| value.parse::<T>().ok())
        .unwrap_or(default)
}

fn emit(row: Value) {
    println!("RESULT {row}");
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("ERROR {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scenario = args
        .first()
        .cloned()
        .ok_or("usage: commbridge-stress <scenario> [--exe PATH]")?;
    let exe = PathBuf::from(text(
        &args,
        "--exe",
        "src-tauri/target/release/CommBridge.exe",
    ));
    // A leaked instance from an earlier run would own the DevTools port and
    // answer with an empty page list, so every run starts from a clean slate.
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", "CommBridge.exe", "/T"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    sleep(Duration::from_millis(400)).await;
    match scenario.as_str() {
        "tcp-concurrency" => tcp_concurrency(&exe, &args).await,
        "tcp-throughput" => tcp_throughput(&exe, &args).await,
        "ws-limit" => ws_limit(&exe, &args).await,
        "serial" => serial_scenario(&exe, &args).await,
        "script-reply" => script_reply(&exe, &args).await,
        "reconnect" => reconnect(&exe, &args).await,
        "soak" => soak(&exe, &args).await,
        other => Err(format!("unknown scenario: {other}").into()),
    }
}

fn sample_row(app: &App) -> Value {
    match metrics::sample(app.pid) {
        Some(sample) => json!({
            "mem_mb": (sample.working_set_mb * 10.0).round() / 10.0,
            "private_mb": (sample.private_mb * 10.0).round() / 10.0,
            "handles": sample.handles,
        }),
        None => json!({ "mem_mb": null, "private_mb": null, "handles": null }),
    }
}

/// End-to-end smoke test for the Rhai send script: open a TCP server, install a
/// script that replies to a matching RX prefix, and verify the reply reaches a
/// real socket through the normal channel pipeline.
async fn script_reply(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41555);
    let mut app = App::launch(exe, 9331).await?;
    let source = r#"
        fn on_rx(conn_id, data) {
            if match_prefix(data, "01 03") {
                send_hex("41 42");
            }
        }
    "#;
    let saved = app
        .invoke(
            "save_script",
            json!({ "request": { "id": "main", "name": "冒烟脚本", "source": source, "intervalMs": 0 } }),
        )
        .await?;
    if saved["name"].as_str() != Some("冒烟脚本") {
        return Err(format!("save_script did not return the saved script: {saved}").into());
    }
    let library = app
        .invoke("set_script_enabled", json!({ "enabled": true }))
        .await?;
    if library["enabled"].as_bool() != Some(true) {
        return Err(format!("set_script_enabled failed: {library}").into());
    }
    let loaded = app
        .invoke("script_detail", json!({ "id": "main" }))
        .await?;
    if !loaded["source"]
        .as_str()
        .unwrap_or_default()
        .contains("match_prefix")
    {
        return Err(format!("script_detail did not return the saved source: {loaded}").into());
    }
    app.open_channel(json!({
        "kind": "tcpServer",
        "bindAddress": "127.0.0.1",
        "listenPort": port,
    }))
    .await?;
    sleep(Duration::from_millis(300)).await;
    let state = app.invoke("script_state", json!({})).await?;
    if state["running"].as_bool() != Some(true) {
        return Err(format!("script did not start: {state}").into());
    }
    sleep(Duration::from_millis(300)).await;

    let mut client = TcpStream::connect(("127.0.0.1", port)).await?;
    client.write_all(&[0x01, 0x03]).await?;
    let mut buffer = [0_u8; 8];
    let count = timeout(Duration::from_secs(3), client.read(&mut buffer)).await??;
    if &buffer[..count] != [0x41, 0x42] {
        return Err(format!(
            "script reply mismatch: {count} bytes {:02X?}",
            &buffer[..count]
        )
        .into());
    }

    app.close_channel().await?;
    sleep(Duration::from_millis(100)).await;
    let stopped = app.invoke("script_state", json!({})).await?;
    if stopped["running"].as_bool() == Some(true) {
        return Err(format!("script still running after close: {stopped}").into());
    }

    // Exercise the management commands: create, switch, delete.
    let created = app
        .invoke(
            "create_script",
            json!({ "request": { "name": "冒烟副本", "source": "", "intervalMs": 1000 } }),
        )
        .await?;
    let created_id = created["id"]
        .as_str()
        .ok_or("create_script did not return an id")?
        .to_string();
    let mut managed = app.invoke("script_library", json!({})).await?;
    if managed["scripts"].as_array().map(|list| list.len()).unwrap_or(0) < 2 {
        return Err(format!("create_script did not add a library entry: {managed}").into());
    }
    app.invoke("set_active_script", json!({ "id": created_id }))
        .await?;
    let after_delete = app
        .invoke("delete_script", json!({ "id": created_id }))
        .await?;
    if !after_delete["scripts"]
        .as_array()
        .map(|list| list.iter().all(|script| script["id"].as_str() != Some(created_id.as_str())))
        .unwrap_or(false)
    {
        return Err(format!("delete_script did not remove the entry: {after_delete}").into());
    }
    managed = app.invoke("script_library", json!({})).await?;

    let disabled = app
        .invoke("set_script_enabled", json!({ "enabled": false }))
        .await?;
    if disabled["enabled"].as_bool() != Some(false) {
        return Err(format!("set_script_enabled(false) failed: {disabled}").into());
    }
    app.kill()?;
    emit(json!({ "scenario": "script-reply", "reply_hex": "41 42", "library": managed }));
    Ok(())
}

/// Raises the connection count in steps and checks every socket is actually
/// being read by the server (a socket that only completed the TCP handshake
/// would not show up in the byte counters).
async fn tcp_concurrency(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41000);
    let steps: Vec<usize> = text(args, "--steps", "1,8,32,128,256,512")
        .split(',')
        .filter_map(|item| item.trim().parse().ok())
        .collect();

    let mut app = App::launch(exe, 9330).await?;
    app.open_channel(json!({
        "kind": "tcpServer",
        "bindAddress": "127.0.0.1",
        "listenPort": port,
    }))
    .await?;
    sleep(Duration::from_millis(400)).await;

    let baseline = metrics::sample(app.pid);
    emit(json!({
        "scenario": "tcp-concurrency",
        "event": "baseline",
        "mem_mb": baseline.map(|s| (s.working_set_mb * 10.0).round() / 10.0),
        "handles": baseline.map(|s| s.handles),
    }));

    let mut clients: Vec<TcpStream> = Vec::new();
    for step in steps {
        let mut opened = 0_usize;
        let started = Instant::now();
        while clients.len() < step {
            match timeout(Duration::from_secs(5), TcpStream::connect(("127.0.0.1", port))).await {
                Ok(Ok(stream)) => {
                    let _ = stream.set_nodelay(true);
                    clients.push(stream);
                    opened += 1;
                }
                _ => break,
            }
        }
        let connect_ms = started.elapsed().as_millis();
        if opened == 0 && clients.len() < step {
            emit(json!({
                "scenario": "tcp-concurrency",
                "clients_requested": step,
                "event": "connect_failed",
            }));
            break;
        }

        let before = app.rx_total().await?;
        let payload = vec![b'A'; 1024];
        let mut sent = 0_u64;
        for client in clients.iter_mut() {
            if client.write_all(&payload).await.is_ok() {
                sent += payload.len() as u64;
            }
        }
        let target = before + sent;
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut rx = before;
        while Instant::now() < deadline {
            rx = app.rx_total().await?;
            if rx >= target {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        emit(json!({
            "scenario": "tcp-concurrency",
            "clients": clients.len(),
            "sent_bytes": sent,
            "rx_bytes": rx - before,
            "all_read": rx >= target,
            "connect_ms": connect_ms,
            "sample": sample_row(&app),
        }));
        sleep(Duration::from_millis(300)).await;
    }

    let peak = metrics::sample(app.pid);
    drop(clients);
    sleep(Duration::from_secs(2)).await;
    app.close_channel().await.ok();
    sleep(Duration::from_millis(500)).await;
    let after = metrics::sample(app.pid);
    emit(json!({
        "scenario": "tcp-concurrency",
        "event": "after_close",
        "peak_mem_mb": peak.map(|s| (s.working_set_mb * 10.0).round() / 10.0),
        "peak_handles": peak.map(|s| s.handles),
        "mem_mb": after.map(|s| (s.working_set_mb * 10.0).round() / 10.0),
        "handles": after.map(|s| s.handles),
    }));
    app.kill()?;
    Ok(())
}

/// Saturates the receive path with N clients, then measures the transmit path
/// through `send_data` invocations.
async fn tcp_throughput(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41000);
    let clients_n: usize = number(args, "--clients", 8);
    let seconds: u64 = number(args, "--seconds", 30);
    let frame_bytes: usize = number(args, "--frame", 32768);

    let mut app = App::launch(exe, 9330).await?;
    app.open_channel(json!({
        "kind": "tcpServer",
        "bindAddress": "127.0.0.1",
        "listenPort": port,
    }))
    .await?;
    sleep(Duration::from_millis(400)).await;

    let mut clients = Vec::new();
    for _ in 0..clients_n {
        let stream = TcpStream::connect(("127.0.0.1", port)).await?;
        let _ = stream.set_nodelay(true);
        clients.push(stream);
    }
    sleep(Duration::from_millis(300)).await;

    let rate_bps: usize = number(args, "--rate-bps", 0);
    let stop = Arc::new(AtomicBool::new(false));
    let mut tasks = Vec::new();
    for (index, client) in clients.into_iter().enumerate() {
        let stop = stop.clone();
        tasks.push(tokio::spawn(async move {
            let mut client = client;
            let frame = vec![b'A' + (index % 26) as u8; frame_bytes];
            let pace = if rate_bps > 0 {
                Duration::from_secs_f64(frame_bytes as f64 / rate_bps as f64)
            } else {
                Duration::ZERO
            };
            let mut written = 0_u64;
            while !stop.load(Ordering::Relaxed) {
                if client.write_all(&frame).await.is_err() {
                    break;
                }
                written += frame.len() as u64;
                if !pace.is_zero() {
                    sleep(pace).await;
                }
            }
            written
        }));
    }
    sleep(Duration::from_secs(1)).await;

    let rx_start = app.rx_total().await?;
    let started = Instant::now();
    sleep(Duration::from_secs(seconds)).await;
    let elapsed = started.elapsed().as_secs_f64();

    stop.store(true, Ordering::Relaxed);
    let mut total_written = 0_u64;
    for task in tasks {
        total_written += task.await.unwrap_or(0);
    }

    // An unpaced run can block the webview main thread; measure how long it
    // takes until `get_stats` answers again instead of hanging forever.
    let recovery = Instant::now();
    let mut rx_end = None;
    loop {
        match timeout(Duration::from_secs(5), app.totals()).await {
            Ok(Ok((rx, _))) => {
                rx_end = Some(rx);
                break;
            }
            _ => {
                if recovery.elapsed() > Duration::from_secs(120) {
                    break;
                }
            }
        }
    }
    let recovery_ms = recovery.elapsed().as_millis() as u64;
    let rx_end = rx_end.unwrap_or(rx_start);
    let rx_mbps = (rx_end - rx_start) as f64 / elapsed / 1_048_576.0;
    emit(json!({
        "scenario": "tcp-throughput",
        "direction": "rx",
        "clients": clients_n,
        "frame_bytes": frame_bytes,
        "rate_bps_per_client": rate_bps,
        "seconds": (elapsed * 10.0).round() / 10.0,
        "bytes": rx_end - rx_start,
        "mb_per_s": (rx_mbps * 100.0).round() / 100.0,
        "client_written_bytes": total_written,
        "recovery_ms": recovery_ms,
        "ui_stalled": recovery_ms > 1000,
        "sample": sample_row(&app),
    }));

    let payload = "A".repeat(16 * 1024);
    let rounds = 200;
    let tx_start = app.totals().await?.1;
    let started = Instant::now();
    for _ in 0..rounds {
        app.send_ascii(&payload).await?;
    }
    let elapsed = started.elapsed().as_secs_f64();
    let tx_end = app.totals().await?.1;
    emit(json!({
        "scenario": "tcp-throughput",
        "direction": "tx",
        "rounds": rounds,
        "frame_bytes": payload.len(),
        "seconds": (elapsed * 100.0).round() / 100.0,
        "bytes": tx_end - tx_start,
        "mb_per_s": (((tx_end - tx_start) as f64 / elapsed / 1_048_576.0) * 100.0).round() / 100.0,
        "calls_per_s": ((rounds as f64 / elapsed) * 10.0).round() / 10.0,
        "client_written_bytes": total_written,
        "sample": sample_row(&app),
    }));
    app.kill()?;
    Ok(())
}

/// Verifies the documented single-device rule for the WebSocket server, and
/// that the slot is released after the active client disconnects.
async fn ws_limit(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41001);
    let url = format!("ws://127.0.0.1:{port}/stress");

    let mut app = App::launch(exe, 9330).await?;
    app.open_channel(json!({
        "kind": "wsServer",
        "bindAddress": "127.0.0.1",
        "listenPort": port,
        "subprotocol": null,
    }))
    .await?;
    sleep(Duration::from_millis(400)).await;

    let before = app.rx_total().await?;
    let (mut first, _) = tokio_tungstenite::connect_async(&url).await?;
    first
        .send(tokio_tungstenite::tungstenite::Message::Text(
            "first".to_string(),
        ))
        .await?;
    wait_until_rx(&app, before + 5, Duration::from_secs(5)).await?;
    emit(json!({
        "scenario": "ws-limit",
        "event": "first_client",
        "accepted": true,
        "rx_bytes": app.rx_total().await? - before,
    }));

    let second = tokio_tungstenite::connect_async(&url).await;
    let (second_state, second_error) = match second {
        Ok((mut socket, _)) => {
            let sent = socket
                .send(tokio_tungstenite::tungstenite::Message::Text(
                    "second".to_string(),
                ))
                .await;
            (format!("handshake_ok_send_{}", if sent.is_ok() { "ok" } else { "err" }), None)
        }
        Err(error) => ("rejected".to_string(), Some(error.to_string())),
    };
    sleep(Duration::from_millis(600)).await;
    let after_second = app.rx_total().await?;
    emit(json!({
        "scenario": "ws-limit",
        "event": "second_client",
        "state": second_state,
        "error": second_error,
        "rx_delta": after_second - before,
        "second_data_reached_server": after_second > before + 5,
    }));

    first.close(None).await.ok();
    drop(first);
    sleep(Duration::from_millis(900)).await;
    let third = timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(&url),
    )
    .await;
    let third_ok = matches!(third, Ok(Ok((_, _))));
    emit(json!({
        "scenario": "ws-limit",
        "event": "reconnect_after_disconnect",
        "accepted": third_ok,
    }));
    app.kill()?;
    Ok(())
}

async fn wait_until_rx(app: &App, target: u64, limit: Duration) -> Result<()> {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if app.rx_total().await? >= target {
            return Ok(());
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err("rx byte counter never reached target".into())
}

/// Serial loopback against a peer port: the app opens `--port`, this harness
/// opens `--peer`, then measures both directions at the configured baud rate.
async fn serial_scenario(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port = text(args, "--port", "COM4");
    let peer = text(args, "--peer", "COM5");
    let baud: u32 = number(args, "--baud", 115200);
    let bytes: usize = number(args, "--bytes", 65536);

    let mut app = App::launch(exe, 9330).await?;
    app.open_channel(json!({
        "kind": "serial",
        "portName": port,
        "baudRate": baud,
        "dataBits": 8,
        "stopBits": "one",
        "parity": "none",
        "flowControl": "none",
    }))
    .await?;
    sleep(Duration::from_millis(600)).await;

    let mut peer_port = serialport::new(&peer, baud)
        .data_bits(serialport::DataBits::Eight)
        .stop_bits(serialport::StopBits::One)
        .parity(serialport::Parity::None)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(200))
        .open()?;
    sleep(Duration::from_millis(200)).await;

    // RX: the peer pushes bytes; write_all blocks on the UART when the app is
    // slower than the line rate, which is exactly the back-pressure to measure.
    let rx_before = app.rx_total().await?;
    let rx_target = rx_before + bytes as u64;
    let chunk = vec![b'R'; 4096];
    let started = Instant::now();
    let mut written = 0_usize;
    while written < bytes {
        let len = chunk.len().min(bytes - written);
        match peer_port.write_all(&chunk[..len]) {
            Ok(()) => written += len,
            Err(error) => {
                emit(json!({
                    "scenario": "serial",
                    "direction": "rx",
                    "baud": baud,
                    "port": port,
                    "peer": peer,
                    "error": error.to_string(),
                }));
                break;
            }
        }
    }
    // The app decodes asynchronously (and coalesces by 25 ms), so the receive
    // rate is only known once its byte counter reaches the target.
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut rx_after = rx_before;
    while Instant::now() < deadline {
        rx_after = app.rx_total().await?;
        if rx_after >= rx_target {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    let elapsed = started.elapsed().as_secs_f64();
    let rx_bytes = rx_after.saturating_sub(rx_before);
    emit(json!({
        "scenario": "serial",
        "direction": "rx",
        "port": port,
        "peer": peer,
        "baud": baud,
        "bytes_written": written,
        "bytes_received": rx_bytes,
        "seconds": (elapsed * 100.0).round() / 100.0,
        "bytes_per_s": ((rx_bytes as f64 / elapsed) * 10.0).round() / 10.0,
        "line_rate_bytes_per_s": baud / 10,
        "sample": sample_row(&app),
    }));

    // TX: the app sends 1 KiB text frames; the peer drains them concurrently.
    // Draining only after the burst would overflow the virtual pair's small
    // receive buffer and surface as a (correctly) fatal write error.
    let tx_before = app.totals().await?.1;
    let frame_bytes: usize = number(args, "--frame-bytes", 1024);
    let payload = "T".repeat(frame_bytes);
    let frames = (bytes / payload.len()).max(1);
    let expected = frames * payload.len();
    let reader = tokio::task::spawn_blocking(move || {
        let mut peer_port = peer_port;
        let mut received = 0_usize;
        let mut buffer = [0_u8; 4096];
        let deadline = Instant::now() + Duration::from_secs(120);
        while received < expected && Instant::now() < deadline {
            match peer_port.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => received += count,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(_) => break,
            }
        }
        received
    });
    let started = Instant::now();
    let mut retries = 0_u32;
    for _ in 0..frames {
        // The serial writer queue holds 64 frames; a synthetic burst must wait
        // for it to drain instead of treating SendQueueFull as a failure.
        let mut attempts = 0_u32;
        loop {
            match app.send_ascii(&payload).await {
                Ok(_) => break,
                Err(error) => {
                    attempts += 1;
                    retries += 1;
                    if attempts >= 500 {
                        return Err(error);
                    }
                    sleep(Duration::from_millis(5)).await;
                }
            }
        }
    }
    let received = reader.await.unwrap_or(0);
    let elapsed = started.elapsed().as_secs_f64();
    let tx_after = app.totals().await?.1;
    emit(json!({
        "scenario": "serial",
        "direction": "tx",
        "port": port,
        "peer": peer,
        "baud": baud,
        "frames": frames,
        "retries": retries,
        "bytes_sent": tx_after - tx_before,
        "bytes_received": received,
        "seconds": (elapsed * 100.0).round() / 100.0,
        "bytes_per_s": ((received as f64 / elapsed) * 10.0).round() / 10.0,
        "line_rate_bytes_per_s": baud / 10,
        "sample": sample_row(&app),
    }));
    app.kill()?;
    Ok(())
}

/// Kills the listener under an active TCP client and measures how long the
/// configured backoff takes to come back, including a longer outage.
async fn reconnect(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41002);
    let cycles: usize = number(args, "--cycles", 6);

    let mut app = App::launch(exe, 9330).await?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    app.open_channel(json!({
        "kind": "tcpClient",
        "remoteHost": "127.0.0.1",
        "remotePort": port,
        "reconnect": { "enabled": true, "initialDelayMs": 200, "maxDelayMs": 2000 },
    }))
    .await?;

    let mut last_accept = Instant::now();
    for cycle in 0..=cycles {
        let accepted = timeout(Duration::from_secs(20), listener.accept()).await;
        let (socket, _) = match accepted {
            Ok(Ok(pair)) => pair,
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {
                emit(json!({
                    "scenario": "reconnect",
                    "cycle": cycle,
                    "event": "accept_timeout",
                }));
                break;
            }
        };
        let gap_ms = last_accept.elapsed().as_millis();
        emit(json!({
            "scenario": "reconnect",
            "cycle": cycle,
            "event": "accepted",
            "gap_ms": gap_ms as u64,
            "sample": sample_row(&app),
        }));
        // Odd cycles hold a healthy session (>5 s) so the backoff must reset;
        // even cycles drop right away to model a flapping peer.
        let hold_ms: u64 = number(args, "--stable-hold-ms", 6000);
        if cycle % 2 == 1 {
            sleep(Duration::from_millis(hold_ms)).await;
        }
        // Dropping the socket sends FIN, which the client sees as a disconnect
        // and answers with a reconnect attempt.
        drop(socket);
        last_accept = Instant::now();
        sleep(Duration::from_millis(300)).await;
    }

    // Longer outage: the backoff must cap at the configured maximum, and the
    // client must recover once the listener is back.
    drop(listener);
    sleep(Duration::from_secs(8)).await;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let recovery = Instant::now();
    let recovered = timeout(Duration::from_secs(15), listener.accept()).await;
    emit(json!({
        "scenario": "reconnect",
        "event": "outage_recovery",
        "recovered": recovered.is_ok(),
        "recovery_ms": recovery.elapsed().as_millis() as u64,
    }));
    app.kill()?;
    Ok(())
}

/// Long-running mixed load with per-sample memory/handle time series.
async fn soak(exe: &PathBuf, args: &[String]) -> Result<()> {
    let port: u16 = number(args, "--port", 41003);
    let clients_n: usize = number(args, "--clients", 4);
    let minutes: f64 = number(args, "--minutes", 32.0);
    let bytes_per_s: usize = number(args, "--rate", 16384);
    let csv_path = text(args, "--csv", "soak.csv");
    let duration = Duration::from_secs_f64(minutes * 60.0);

    let mut app = App::launch(exe, 9330).await?;
    app.open_channel(json!({
        "kind": "tcpServer",
        "bindAddress": "127.0.0.1",
        "listenPort": port,
    }))
    .await?;
    sleep(Duration::from_millis(500)).await;

    if flag(args, "--log").is_some() {
        let dir = text(args, "--log", "");
        if !dir.is_empty() {
            app.start_log(&dir).await?;
        }
    }

    let mut clients = Vec::new();
    for _ in 0..clients_n {
        let stream = TcpStream::connect(("127.0.0.1", port)).await?;
        clients.push(stream);
    }
    sleep(Duration::from_millis(400)).await;

    let stop = Instant::now() + duration;
    let tick = Duration::from_millis(100);
    let per_tick = (bytes_per_s / 10).max(64);
    let mut tasks = Vec::new();
    for client in clients {
        tasks.push(tokio::spawn(async move {
            let mut client = client;
            let frame = vec![b'S'; per_tick];
            while Instant::now() < stop {
                if client.write_all(&frame).await.is_err() {
                    break;
                }
                sleep(tick).await;
            }
        }));
    }

    let start_sample = metrics::sample(app.pid).ok_or("cannot sample app process")?;
    let mut file = std::fs::File::create(&csv_path)?;
    writeln!(file, "elapsed_s,{}", metrics::ProcessSample::csv_header())?;
    emit(json!({
        "scenario": "soak",
        "event": "start",
        "minutes": minutes,
        "clients": clients_n,
        "bytes_per_s_target": bytes_per_s,
        "csv": csv_path,
        "pid": app.pid,
        "mem_mb": (start_sample.working_set_mb * 10.0).round() / 10.0,
        "handles": start_sample.handles,
    }));

    let started = Instant::now();
    let mut last_report = Instant::now();
    let mut samples = 0_u64;
    while started.elapsed() < duration {
        sleep(Duration::from_secs(5)).await;
        let Some(sample) = metrics::sample(app.pid) else {
            emit(json!({ "scenario": "soak", "event": "app_gone", "elapsed_s": started.elapsed().as_secs() }));
            break;
        };
        let (rx, _) = app.totals().await?;
        let ui_ready = app
            .eval("document.readyState")
            .await
            .map(|value| value.as_str() == Some("complete"))
            .unwrap_or(false);
        writeln!(
            file,
            "{},{},{}",
            started.elapsed().as_secs(),
            sample.csv_row(),
            rx
        )?;
        samples += 1;
        if last_report.elapsed() >= Duration::from_secs(60) {
            last_report = Instant::now();
            emit(json!({
                "scenario": "soak",
                "event": "progress",
                "elapsed_s": started.elapsed().as_secs(),
                "mem_mb": (sample.working_set_mb * 10.0).round() / 10.0,
                "handles": sample.handles,
                "rx_bytes": rx,
                "ui_responsive": ui_ready,
            }));
        }
    }

    let end_sample = metrics::sample(app.pid).ok_or("cannot sample app process")?;
    let (rx_total, tx_total) = app.totals().await?;
    emit(json!({
        "scenario": "soak",
        "event": "end",
        "duration_s": started.elapsed().as_secs(),
        "samples": samples,
        "mem_start_mb": (start_sample.working_set_mb * 10.0).round() / 10.0,
        "mem_end_mb": (end_sample.working_set_mb * 10.0).round() / 10.0,
        "mem_delta_mb": ((end_sample.working_set_mb - start_sample.working_set_mb) * 10.0).round() / 10.0,
        "handles_start": start_sample.handles,
        "handles_end": end_sample.handles,
        "rx_bytes": rx_total,
        "tx_bytes": tx_total,
        "csv": csv_path,
    }));
    app.kill()?;
    Ok(())
}
