//! Optional Rhai send scripts.
//!
//! A script runs on its own OS thread, never on the channel-manager task, so a
//! slow or runaway script cannot stall transport I/O. Events flow in through a
//! bounded queue; sends and diagnostics flow back through the manager's action
//! channel. The script is only started in non-forwarding mode.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rhai::{Blob, Dynamic, Engine, EvalAltResult, Scope, AST};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::types::now_ms;

/// Upper bound for the script source accepted by the dialog/command.
pub const MAX_SCRIPT_BYTES: usize = 256 * 1024;
/// Upper bound for one script-generated payload.
pub const MAX_SEND_BYTES: usize = 64 * 1024;
/// Bounded RX queue: a flood drops script events instead of growing memory.
pub const SCRIPT_QUEUE_CAPACITY: usize = 256;
/// Sends per second before the script is throttled.
pub const MAX_SENDS_PER_SECOND: u32 = 50;
const MAX_OPERATIONS: u64 = 200_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptOptions {
    pub id: String,
    pub name: String,
    pub source: String,
    pub interval_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptTarget {
    Active,
    Connection(u32),
}

/// Messages from the script thread back to the manager.
#[derive(Debug)]
pub enum ScriptAction {
    Send {
        target: ScriptTarget,
        bytes: Vec<u8>,
    },
    Notice {
        level: String,
        message: String,
    },
    Failed {
        message: String,
    },
}

enum ScriptEvent {
    Rx { connection_id: u32, bytes: Vec<u8> },
    Shutdown,
}

pub struct ScriptHost {
    events: Option<SyncSender<ScriptEvent>>,
    join: Option<JoinHandle<()>>,
}

impl ScriptHost {
    pub fn spawn(
        options: ScriptOptions,
        actions: UnboundedSender<ScriptAction>,
    ) -> Result<Self, String> {
        let (events, receiver) = sync_channel(SCRIPT_QUEUE_CAPACITY);
        let join = thread::Builder::new()
            .name("commbridge-script".to_string())
            .spawn(move || run(options, receiver, actions))
            .map_err(|error| format!("启动脚本线程失败: {error}"))?;
        Ok(Self {
            events: Some(events),
            join: Some(join),
        })
    }

    /// Queues one coalesced RX payload for `on_rx`. Returns false when the queue
    /// is full (the payload is still displayed/logged; only the script misses it).
    pub fn feed_rx(&self, connection_id: u32, bytes: Vec<u8>) -> bool {
        let Some(events) = self.events.as_ref() else {
            return false;
        };
        match events.try_send(ScriptEvent::Rx {
            connection_id,
            bytes,
        }) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }
    }

    /// Stops the script thread and waits for it to exit.
    ///
    /// The shutdown request is queued first for a prompt exit, but the sender is
    /// then dropped unconditionally: if the bounded event queue happens to be
    /// full the request cannot be queued, and closing the channel is what wakes
    /// the thread with `Disconnected`. Joining must never block the manager
    /// forever on an undeliverable message.
    pub fn stop(&mut self) {
        let Some(join) = self.join.take() else {
            return;
        };
        if let Some(events) = self.events.take() {
            let _ = events.try_send(ScriptEvent::Shutdown);
            drop(events);
        }
        let _ = join.join();
    }
}

impl Drop for ScriptHost {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Fast syntax check used by the save command before touching the file or the
/// running script.
pub fn validate(source: &str) -> Result<(), String> {
    if source.len() > MAX_SCRIPT_BYTES {
        return Err(format!(
            "脚本超过 {} KiB，无法保存",
            MAX_SCRIPT_BYTES / 1024
        ));
    }
    match diagnose(source)? {
        Some(diagnostic) => Err(format!(
            "脚本语法错误（第 {} 行第 {} 列）: {}",
            diagnostic.line, diagnostic.column, diagnostic.message
        )),
        None => Ok(()),
    }
}

/// One Rhai syntax error reported to the script editor. Line/column are 1-based
/// and refer to the current source text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptDiagnostic {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Compiles the source and returns the first syntax error, if any. The editor
/// calls this on every edit to underline the offending token.
pub fn diagnose(source: &str) -> Result<Option<ScriptDiagnostic>, String> {
    if source.len() > MAX_SCRIPT_BYTES {
        return Err(format!(
            "脚本超过 {} KiB，无法检查",
            MAX_SCRIPT_BYTES / 1024
        ));
    }
    let engine = Engine::new();
    match engine.compile(source) {
        Ok(_) => Ok(None),
        Err(error) => {
            let position = error.position();
            Ok(Some(ScriptDiagnostic {
                line: position.line().unwrap_or(1) as u32,
                column: position.position().unwrap_or(1) as u32,
                message: error.err_type().to_string(),
            }))
        }
    }
}

pub fn new_script_template() -> &'static str {
    r#"// 新脚本：只在非转发模式运行
// 钩子：on_open() / on_rx(conn_id, data) / on_timer()
// 发送：send(data) / send_to(conn_id, data) / send_hex("01 02") / send_text("...")
// 匹配：match_prefix(data, "01") / match_exact / contains_hex
// 状态：state_set("key", value) / state_get("key") / state_remove("key")
// 其它：print("...") / now_ms()

fn on_open() {
}

fn on_rx(conn_id, data) {
}
"#
}

pub fn default_script() -> &'static str {
    r#"// CommBridge Rhai 发送脚本（仅非转发模式启用）
//
// 钩子：
//   fn on_open()                 通道打开、脚本启动时执行一次
//   fn on_rx(conn_id, data)      每次收到合并后的接收数据时执行；data 是字节数组（BLOB）
//   fn on_timer()                每隔 intervalMs 执行一次；intervalMs = 0 时不触发
//
// 函数：
//   send(data) / send_to(conn_id, data)          发送字节
//   send_hex("01 03 00 00") / send_hex_to(...)   发送 HEX
//   send_text("AT\r\n") / send_text_to(...)      发送文本
//   match_prefix(data, "01 03") / match_exact / contains_hex
//   state_set("key", value) / state_get("key") / state_remove("key")
//   print("...") / log("...") / now_ms()
//
// 示例：收到 01 03 开头的数据后回复固定帧；定时器每次发送一次心跳。

fn on_open() {
    print("script started");
}

fn on_rx(conn_id, data) {
    if match_prefix(data, "01 03") {
        send_hex("01 03 00 00 00 01 84 0A");
    }
}

fn on_timer() {
    send_hex("AA 55");
}
"#
}

fn run(
    options: ScriptOptions,
    receiver: Receiver<ScriptEvent>,
    actions: UnboundedSender<ScriptAction>,
) {
    let sink = Rc::new(Sink::new(actions));
    let engine = build_engine(sink.clone());
    let ast = match engine.compile(&options.source) {
        Ok(ast) => ast,
        Err(error) => {
            sink.failed(format!("脚本编译失败: {error}"));
            return;
        }
    };

    let mut scope = Scope::new();
    // Execute top-level statements once (function definitions are hoisted).
    // Cross-callback state must go through state_set/state_get.
    if let Err(error) = engine.eval_ast_with_scope::<()>(&mut scope, &ast) {
        sink.failed(format!("脚本初始化失败: {error}"));
        return;
    }
    if has_hook(&ast, "on_open", 0) {
        if let Err(error) = engine.call_fn::<()>(&mut scope, &ast, "on_open", ()) {
            sink.failed(format!("on_open 执行失败: {error}"));
            return;
        }
    }

    let on_rx = has_hook(&ast, "on_rx", 2);
    let on_timer = options.interval_ms > 0 && has_hook(&ast, "on_timer", 0);
    let interval = Duration::from_millis(options.interval_ms.max(1));
    let mut next_tick = Instant::now() + interval;

    loop {
        if on_timer {
            let timeout = next_tick.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(timeout) {
                Ok(ScriptEvent::Rx {
                    connection_id,
                    bytes,
                }) => {
                    if on_rx && !run_rx(&engine, &mut scope, &ast, connection_id, bytes, &sink) {
                        return;
                    }
                }
                Ok(ScriptEvent::Shutdown) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                if let Err(error) = engine.call_fn::<()>(&mut scope, &ast, "on_timer", ()) {
                    sink.failed(format!("on_timer 执行失败: {error}"));
                    return;
                }
                next_tick += interval;
                if next_tick <= Instant::now() {
                    // The script overran one or more ticks; skip them instead
                    // of firing a burst of catch-up calls.
                    next_tick = Instant::now() + interval;
                }
            }
        } else {
            match receiver.recv() {
                Ok(ScriptEvent::Rx {
                    connection_id,
                    bytes,
                }) => {
                    if on_rx && !run_rx(&engine, &mut scope, &ast, connection_id, bytes, &sink) {
                        return;
                    }
                }
                Ok(ScriptEvent::Shutdown) | Err(_) => return,
            }
        }
    }
}

fn run_rx(
    engine: &Engine,
    scope: &mut Scope,
    ast: &AST,
    connection_id: u32,
    bytes: Vec<u8>,
    sink: &Sink,
) -> bool {
    let data = Dynamic::from_blob(bytes);
    match engine.call_fn::<()>(scope, ast, "on_rx", (connection_id as i64, data)) {
        Ok(()) => true,
        Err(error) => {
            sink.failed(format!("on_rx 执行失败: {error}"));
            false
        }
    }
}

fn has_hook(ast: &AST, name: &str, arity: usize) -> bool {
    ast.iter_functions()
        .any(|function| function.name == name && function.params.len() == arity)
}

fn build_engine(sink: Rc<Sink>) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_OPERATIONS);
    engine.set_max_call_levels(32);
    engine.set_max_variables(64);
    engine.set_max_string_size(64 * 1024);
    engine.set_max_array_size(4096);
    engine.set_max_map_size(128);

    let print_sink = sink.clone();
    engine.on_print(move |text| print_sink.notice("info", text.to_string()));

    let log_sink = sink.clone();
    engine.register_fn("log", move |text: &str| {
        log_sink.notice("info", text.to_string())
    });

    let send_sink = sink.clone();
    engine.register_fn("send", move |data: Blob| {
        send_sink.send(ScriptTarget::Active, data)
    });

    let send_to_sink = sink.clone();
    engine.register_fn(
        "send_to",
        move |connection_id: i64, data: Blob| match connection_target(connection_id) {
            Some(target) => send_to_sink.send(target, data),
            None => send_to_sink.notice("warning", format!("无效连接 id: {connection_id}")),
        },
    );

    let send_hex_sink = sink.clone();
    engine.register_fn(
        "send_hex",
        move |text: &str| -> Result<(), Box<EvalAltResult>> {
            let bytes = parse_hex(text).map_err(|error| -> Box<EvalAltResult> { error.into() })?;
            send_hex_sink.send(ScriptTarget::Active, bytes);
            Ok(())
        },
    );

    let send_hex_to_sink = sink.clone();
    engine.register_fn(
        "send_hex_to",
        move |connection_id: i64, text: &str| -> Result<(), Box<EvalAltResult>> {
            let bytes = parse_hex(text).map_err(|error| -> Box<EvalAltResult> { error.into() })?;
            match connection_target(connection_id) {
                Some(target) => send_hex_to_sink.send(target, bytes),
                None => {
                    return Err(format!("无效连接 id: {connection_id}").into());
                }
            }
            Ok(())
        },
    );

    let send_text_sink = sink.clone();
    engine.register_fn("send_text", move |text: &str| {
        send_text_sink.send(ScriptTarget::Active, text.as_bytes().to_vec())
    });

    let send_text_to_sink = sink.clone();
    engine.register_fn(
        "send_text_to",
        move |connection_id: i64, text: &str| match connection_target(connection_id) {
            Some(target) => send_text_to_sink.send(target, text.as_bytes().to_vec()),
            None => send_text_to_sink.notice("warning", format!("无效连接 id: {connection_id}")),
        },
    );

    engine.register_fn(
        "match_prefix",
        move |data: Blob, text: &str| -> Result<bool, Box<EvalAltResult>> {
            let pattern =
                parse_hex(text).map_err(|error| -> Box<EvalAltResult> { error.into() })?;
            Ok(data.starts_with(&pattern))
        },
    );

    engine.register_fn(
        "match_exact",
        move |data: Blob, text: &str| -> Result<bool, Box<EvalAltResult>> {
            let pattern =
                parse_hex(text).map_err(|error| -> Box<EvalAltResult> { error.into() })?;
            Ok(data.as_slice() == pattern.as_slice())
        },
    );

    engine.register_fn(
        "contains_hex",
        move |data: Blob, text: &str| -> Result<bool, Box<EvalAltResult>> {
            let pattern =
                parse_hex(text).map_err(|error| -> Box<EvalAltResult> { error.into() })?;
            if pattern.is_empty() {
                return Ok(true);
            }
            Ok(data
                .windows(pattern.len())
                .any(|window| window == pattern.as_slice()))
        },
    );

    engine.register_fn("now_ms", || -> i64 { i64::try_from(now_ms()).unwrap_or(0) });

    let state_set_sink = sink.clone();
    engine.register_fn("state_set", move |key: &str, value: Dynamic| {
        state_set_sink.state_set(key, value)
    });

    let state_get_sink = sink.clone();
    engine.register_fn("state_get", move |key: &str| -> Dynamic {
        state_get_sink.state_get(key)
    });

    let state_remove_sink = sink.clone();
    engine.register_fn("state_remove", move |key: &str| {
        state_remove_sink.state_remove(key)
    });

    engine
}

fn connection_target(connection_id: i64) -> Option<ScriptTarget> {
    if connection_id > 0 && connection_id <= u32::MAX as i64 {
        Some(ScriptTarget::Connection(connection_id as u32))
    } else {
        None
    }
}

/// Parses "01 03 aa", "0103AA", "0x01,0x03" into bytes.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let cleaned = text.replace("0x", "").replace("0X", "");
    let mut digits = String::with_capacity(cleaned.len());
    for character in cleaned.chars() {
        if character.is_ascii_hexdigit() {
            digits.push(character);
        } else if character.is_whitespace()
            || character == ','
            || character == ':'
            || character == '-'
        {
            continue;
        } else {
            return Err(format!("非法十六进制字符: {character}"));
        }
    }
    if digits.len() % 2 != 0 {
        return Err("十六进制字符数必须为偶数".to_string());
    }
    let mut bytes = Vec::with_capacity(digits.len() / 2);
    for index in (0..digits.len()).step_by(2) {
        let pair = &digits[index..index + 2];
        let byte =
            u8::from_str_radix(pair, 16).map_err(|error| format!("解析 {pair} 失败: {error}"))?;
        bytes.push(byte);
    }
    Ok(bytes)
}

struct Sink {
    actions: UnboundedSender<ScriptAction>,
    sends: Mutex<SendWindow>,
    notices: Mutex<SendWindow>,
    state: Mutex<HashMap<String, Dynamic>>,
}

#[derive(Default)]
struct SendWindow {
    second: u64,
    count: u32,
    last_notice_ms: u64,
}

impl Sink {
    fn new(actions: UnboundedSender<ScriptAction>) -> Self {
        Self {
            actions,
            sends: Mutex::new(SendWindow::default()),
            notices: Mutex::new(SendWindow::default()),
            state: Mutex::new(HashMap::new()),
        }
    }

    fn state_set(&self, key: &str, value: Dynamic) {
        if let Ok(mut state) = self.state.lock() {
            state.insert(key.to_string(), value);
        }
    }

    fn state_get(&self, key: &str) -> Dynamic {
        self.state
            .lock()
            .ok()
            .and_then(|state| state.get(key).cloned())
            .unwrap_or(Dynamic::UNIT)
    }

    fn state_remove(&self, key: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.remove(key);
        }
    }

    fn send(&self, target: ScriptTarget, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if bytes.len() > MAX_SEND_BYTES {
            self.notice(
                "warning",
                format!("脚本单次发送超过 {} KiB，已忽略", MAX_SEND_BYTES / 1024),
            );
            return;
        }
        let now = now_ms();
        let second = now / 1000;
        let allowed = {
            let mut window = self
                .sends
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if window.second != second {
                window.second = second;
                window.count = 0;
            }
            if window.count >= MAX_SENDS_PER_SECOND {
                false
            } else {
                window.count += 1;
                true
            }
        };
        if !allowed {
            self.notice(
                "warning",
                format!("脚本发送超过 {MAX_SENDS_PER_SECOND} 次/秒，已限流"),
            );
            return;
        }
        let _ = self.actions.send(ScriptAction::Send { target, bytes });
    }

    fn notice(&self, level: &str, message: String) {
        let now = now_ms();
        let second = now / 1000;
        let allowed = {
            let mut window = self
                .notices
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if window.second != second {
                window.second = second;
                window.count = 0;
            }
            if window.count >= 10 {
                if now.saturating_sub(window.last_notice_ms) >= 1000 {
                    window.last_notice_ms = now;
                    window.count = 0;
                    true
                } else {
                    false
                }
            } else {
                window.count += 1;
                true
            }
        };
        if !allowed {
            return;
        }
        let _ = self.actions.send(ScriptAction::Notice {
            level: level.to_string(),
            message,
        });
    }

    fn failed(&self, message: String) {
        let _ = self.actions.send(ScriptAction::Failed { message });
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        default_script, parse_hex, validate, Engine, ScriptAction, ScriptHost, ScriptOptions,
    };

    fn options(source: &str, interval_ms: u64) -> ScriptOptions {
        ScriptOptions {
            id: "main".to_string(),
            name: "测试脚本".to_string(),
            source: source.to_string(),
            interval_ms,
        }
    }

    #[test]
    fn template_compiles_and_bad_syntax_is_reported_with_position() {
        validate(default_script()).expect("template should compile");
        assert!(validate(&"x".repeat(super::MAX_SCRIPT_BYTES + 1)).is_err());
        assert!(validate("fn broken(").is_err());

        assert!(
            super::diagnose(default_script())
                .expect("template should check")
                .is_none(),
            "template should have no diagnostics"
        );
        let diagnostic = super::diagnose("fn ok() {}\nlet value = 1 +;\n")
            .expect("source fits")
            .expect("broken source should report a diagnostic");
        // 1-based line and character column pointing at the unexpected `;`.
        assert_eq!(
            (diagnostic.line, diagnostic.column),
            (2, 16),
            "{diagnostic:?}"
        );
        assert!(diagnostic.message.contains("Unexpected"));

        // The save path surfaces the same position in its inline error.
        let message = validate("let value = 1 +;").expect_err("broken source must be rejected");
        assert!(
            message.contains("第 1 行第 16 列"),
            "unexpected message: {message}"
        );

        // Columns count characters, not UTF-8 bytes (Chinese text before the error).
        let wide = super::diagnose("let text = \"中文\"; let value = 1 +;\n")
            .expect("source fits")
            .expect("broken source should report a diagnostic");
        assert_eq!((wide.line, wide.column), (1, 33), "{wide:?}");
    }

    #[test]
    fn guide_snippets_compile() {
        let snippets = [
            r#"let count = 0;        // 整数
const LIMIT = 10;     // 常量
let name = "bridge";  // 字符串
let data = blob(4, 0); // BLOB（字节数组）
count += 1;
/* 也支持
   块注释 */
"#,
            r#"if count > LIMIT {
    count = 0;
} else if count == LIMIT {
    count -= 1;
} else {
    count += 1;
}

switch count {
    0 => print("zero"),
    1 | 2 => print("small"),
    _ => print("large")
}

for index in 0..10 {
    if index == 3 { continue; }
    if index == 8 { break; }
}

let total = 0;
while total < 100 {
    total += 1;
}
"#,
            r#"let values = [1, 2, 3];
values.push(4);
print(`values=${values.len}`);

let device = #{ name: "bridge", baud: 115200 };
print(device.name);
device.baud = 9600;
"#,
            r#"fn sum(a, b) {
    a + b
}

fn on_open() {
    print("script started");
}

fn on_rx(conn_id, data) {
    if match_prefix(data, "01 03") {
        send_hex("01 03 00 00 00 01 84 0A");
    }
}

fn on_timer() {
    send_text("PING\r\n");
}
"#,
            r#"fn on_open() {
    state_set("count", 0);
}

fn on_rx(conn_id, data) {
    let count = state_get("count");
    state_set("count", count + 1);
}
"#,
        ];
        for (index, snippet) in snippets.iter().enumerate() {
            if let Some(diagnostic) = super::diagnose(snippet).expect("snippet fits") {
                panic!("guide snippet {index} failed: {diagnostic:?}\n{snippet}");
            }
        }
    }

    #[test]
    fn guide_runtime_snippets_work() {
        let engine = Engine::new();
        let blob_len: i64 = engine
            .eval("let data = blob(4, 0); data.len")
            .expect("blob should be available");
        assert_eq!(blob_len, 4);
        let array_len: i64 = engine
            .eval("let values = [1, 2, 3]; values.push(4); values.len")
            .expect("array methods should be available");
        assert_eq!(array_len, 4);
        let device_name: String = engine
            .eval(r#"let device = #{ name: "bridge", baud: 115200 }; device.name"#)
            .expect("object maps should be available");
        assert_eq!(device_name, "bridge");
    }

    #[test]
    fn hex_parser_accepts_common_separators() {
        assert_eq!(parse_hex("01 03 aa").expect("spaces"), vec![1, 3, 0xaa]);
        assert_eq!(parse_hex("0103AA").expect("bare"), vec![1, 3, 0xaa]);
        assert_eq!(parse_hex("0x01,0x03").expect("0x prefix"), vec![1, 3]);
        assert!(parse_hex("01 0").is_err());
        assert!(parse_hex("01 0G").is_err());
    }

    fn wait_for_send(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<ScriptAction>,
    ) -> Option<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(ScriptAction::Send { bytes, .. }) => return Some(bytes),
                Ok(_) => continue,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
        None
    }

    #[test]
    fn script_replies_to_matching_rx() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(
            options(
                r#"
                    fn on_rx(conn_id, data) {
                        if match_prefix(data, "01 03") {
                            send_hex("41 42");
                        }
                    }
                "#,
                0,
            ),
            actions,
        )
        .expect("spawn script");
        assert!(host.feed_rx(7, vec![0x01, 0x03, 0x00]));
        let bytes = wait_for_send(&mut action_rx).expect("script should reply");
        assert_eq!(bytes, vec![0x41, 0x42]);
        host.stop();
    }

    #[test]
    fn compile_error_reaches_the_manager() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(options("fn broken(", 0), actions).expect("spawn script");
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut failed = false;
        while Instant::now() < deadline {
            match action_rx.try_recv() {
                Ok(ScriptAction::Failed { .. }) => {
                    failed = true;
                    break;
                }
                Ok(_) => continue,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        assert!(failed, "compile error should be reported");
        host.stop();
    }

    #[test]
    fn timer_hook_fires() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(
            options(
                r#"
                    fn on_timer() {
                        send_hex("01");
                    }
                "#,
                100,
            ),
            actions,
        )
        .expect("spawn script");
        let bytes = wait_for_send(&mut action_rx).expect("timer should send");
        assert_eq!(bytes, vec![0x01]);
        host.stop();
    }

    #[test]
    fn print_becomes_a_notice() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(
            options(
                r#"
                    fn on_open() {
                        print("hello from script");
                    }
                "#,
                0,
            ),
            actions,
        )
        .expect("spawn script");
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut noticed = false;
        while Instant::now() < deadline {
            match action_rx.try_recv() {
                Ok(ScriptAction::Notice { message, .. }) if message.contains("hello") => {
                    noticed = true;
                    break;
                }
                Ok(_) => continue,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        assert!(noticed, "print should become a notice");
        host.stop();
    }

    #[test]
    fn state_survives_between_callbacks() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(
            options(
                r#"
                    fn on_open() {
                        state_set("count", 0);
                    }
                    fn on_rx(conn_id, data) {
                        let count = state_get("count");
                        state_set("count", count + 1);
                        if count == 1 {
                            send_hex("02");
                        }
                    }
                "#,
                0,
            ),
            actions,
        )
        .expect("spawn script");
        let _ = host.feed_rx(1, vec![1]);
        let _ = host.feed_rx(1, vec![2]);
        let bytes = wait_for_send(&mut action_rx).expect("second callback should send");
        assert_eq!(bytes, vec![0x02]);
        host.stop();
    }

    #[test]
    fn runtime_error_stops_the_script() {
        let (actions, mut action_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut host = ScriptHost::spawn(
            options(
                r#"
                    fn on_rx(conn_id, data) {
                        throw "boom";
                    }
                "#,
                0,
            ),
            actions,
        )
        .expect("spawn script");
        assert!(host.feed_rx(1, vec![1]));
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut failed = false;
        while Instant::now() < deadline {
            match action_rx.try_recv() {
                Ok(ScriptAction::Failed { .. }) => {
                    failed = true;
                    break;
                }
                Ok(_) => continue,
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        assert!(failed, "runtime error should be reported");
        host.stop();
    }
}
