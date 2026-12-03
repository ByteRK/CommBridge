# CommBridge 阶段 0 架构（C 方案）

> 状态：已确认（C 方案）；阶段 1–6 已实现；v0.7.0 增加无边框自绘标题栏（可在工具栏切回系统标题栏）；v0.8.0 发送历史改为常用指令，HEX 显示去掉 ASCII 侧栏，接收块按时间窗合并；v0.9.0 增加自动定时发送、TCP 服务端多设备、日志启动时间命名与界面精简；v0.9.1 运行数据迁入 data/，回显支持自动换行，波特率改用可输入下拉；v0.9.2 统一自绘悬浮提示与复选框。
> 范围：单窗口、单活跃通道、无多标签；Windows 优先，保留跨平台能力。
> 前置：`TaskRequirements.md` v1.0；本文件只做架构定义，不包含业务实现。

## 1. 关键决策

| 决策 | 结论 |
| --- | --- |
| 多标签 | 不做。单窗口单活跃通道；串口转发时额外挂一个目标通道。 |
| 配置持久化 | 存 exe 同级 `data/commbridge.config.json`；`data/` 不可写则全内存并提示。 |
| 常用指令 | 分组/排序/备注存 `commbridge.config.json` 的 `commands` 字段；替代原发送历史。 |
| 启动行为 | 加载上次配置，但**不自动连接**、不自动开启定时发送。 |
| 多开 | 允许；第一个实例持有配置锁并写入，后续实例只读/内存；独立持久化可复制 exe 到另一目录。 |
| 传输抽象 | `Transport` trait + Manager actor；不使用 callback 接口。 |
| 接收缓冲 | 按接收段存 raw chunk；超限整段丢最旧；默认 4 MiB。 |
| 显示格式化 | `Parser` 分帧 + `Formatter` 排版，二者可插拔；默认透传 + 每段前缀。 |
| 高频 IPC | Tauri 2 `Channel<InvokeResponseBody>` 发原始二进制；低频状态用 event。 |
| 串口转发 | 定向：TCP Client 或另一个串口；服务端：TCP Server；均双向原始透传。 |
| 日志 | 默认关；开启时选目录；正文取 UI payload，前缀另加。 |
| WebView2 profile | 放 exe 同级 `data/webview-profile/`；`data/` 不可写时才回退 app-data 目录。 |
| 运行数据目录 | config / webview-profile / logs 统一放 `data/`；旧版本根目录文件启动时自动迁移。 |
| 前端 | Vue 3 + TypeScript + Vite；高频数据不进全局响应式状态。 |

## 2. 目录结构

```text
CommBridge/
  docs/
    phase-0-architecture.md
  src/                              # Vue 3 + TS
    main.ts
    App.vue
    components/
      layout/
      channel/
      receive/
      send/
      commands/
      status/
    services/                       # 所有 invoke/Channel/event 封装
      tauri/
    stores/                         # 低频 UI 状态；高频数据不放这里
    display/                        # DisplayBuffer、二进制帧解析
    styles/
      tokens.css                    # 设计 token（5.3 色板、字号、间距）
    types/
  src-tauri/
    Cargo.toml
    build.rs
    tauri.conf.json
    capabilities/default.json
    src/
      main.rs
      lib.rs
      app.rs                        # Builder、状态注入、退出清理
      commands/
        mod.rs
        channel.rs
        serial.rs
        log.rs
        network.rs                  # 本机 IPv4 枚举（监听地址下拉）
        app.rs
      events.rs
      ipc/
        mod.rs
        data_frame.rs               # 36 字节头编解码
      channel/
        mod.rs
        manager.rs                  # actor：命令 + 事件循环
        session.rs
        ring_buffer.rs
        stats.rs
      transport/
        mod.rs
        serial.rs
        tcp_client.rs
        tcp_server.rs
        udp.rs
        udp_broadcast.rs
        ws_client.rs
        ws_server.rs
      parser/
        mod.rs
        pass_through.rs
      format/
        mod.rs
        ascii.rs
        utf8.rs
        hex.rs
      logging/
        mod.rs
        writer.rs
      config/
        mod.rs
        model.rs
        persistence.rs
      error.rs
      constants.rs
    tests/
      transport_tcp.rs
      transport_udp_ws.rs
  tests/                            # 前端 Vitest
```

约束：Rust 单文件 ≤400 行，函数 ≤50 行；超限即拆模块/拆函数。

## 3. 核心接口

### 3.1 Transport

```rust
pub type EventSender = tokio::sync::mpsc::Sender<TransportEvent>;

pub trait Transport: Send {
    fn kind(&self) -> TransportKind;
    fn open(&mut self, config: TransportConfig, events: EventSender) -> Result<(), TransportError>;
    fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError>;
    fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError>;
    fn close(&mut self) -> Result<(), TransportError>;
}
```

- `open` 启动该 transport 的 I/O task；`send` 只入队，不阻塞；`close` 取消并 join。
- 每个 transport 持有 `CancellationToken`，后台任务与 Session 生命周期绑定。
- 串口使用专用阻塞线程持有 `SerialPort`，读/写都在该线程内串行化；异步上下文不直接调用阻塞 API。
- TCP/WS 使用 tokio task；TCP 服务端支持多设备同时连接，WS 服务端与串口转发服务端仍只保留一个活跃连接（转发服务端通过 `maxConnections = 1` 限制）。

```rust
pub enum SendTarget {
    Active,
    Connection(ConnectionId),
    Broadcast,
}

pub enum Direction { Rx, Tx }

pub struct ConnectionInfo {
    pub id: ConnectionId,
    pub label: String,
    pub state: ConnectionState,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

pub enum TransportEvent {
    Opened,
    Closed { reason: String },
    Data {
        connection_id: ConnectionId,
        direction: Direction,
        received_at_ms: u64,
        bytes: Bytes,
    },
    ConnectionOpened { info: ConnectionInfo },
    ConnectionClosed { connection_id: ConnectionId, reason: String },
    Error { error: TransportError },
}
```

### 3.2 Parser 与 Formatter

```rust
pub struct ChunkView<'a> {
    pub stream_id: StreamId,
    pub start_offset: u64,
    pub received_at_ms: u64,
    pub direction: Direction,
    pub connection_id: ConnectionId,
    pub payload: &'a [u8],
}

pub trait Parser: Send {
    fn name(&self) -> &'static str;
    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>);
    fn reset(&mut self);
}

pub trait Formatter: Send {
    fn name(&self) -> &'static str;
    fn feed(&mut self, frame: FrameView<'_>, blocks: &mut Vec<DisplayBlock>);
    fn reset(&mut self);
}
```

- 默认 `PassThroughParser`：每个 chunk 原样产出一个 frame。
- 默认 `PerChunkPrefixFormatter`：每个 frame 产出一个带时间/方向前缀的显示块。
- 自定义格式化器可以跨 frame/chunk 维护状态、合并、按列排版；buffer 不绑定具体格式。
- Parser 只作用于显示与日志；串口转发直接转发 raw 字节。
- 解析器/格式化器缓冲上限：`MAX_PIPELINE_BUFFER_BYTES`；超限时 flush 并 reset。
- 格式切换/缓冲区丢段：`reset()` 后从保留的 raw ring 重放；自定义 formatter 不会看到半帧。

```rust
pub struct DisplayBlock {
    pub seq: u64,
    pub role: ChannelRole,
    pub direction: Direction,
    pub connection_id: ConnectionId,
    pub received_at_ms: u64,
    pub format: DisplayFormat,
    pub text: String,          // 前端负责加 UI 前缀；日志另加日志前缀
}
```

### 3.3 接收缓冲

```rust
pub struct BufferedChunk {
    pub seq: u64,
    pub stream_id: StreamId,
    pub start_offset: u64,
    pub received_at_ms: u64,
    pub direction: Direction,
    pub connection_id: ConnectionId,
    pub payload: Bytes,
}

pub struct DropNotice {
    pub oldest_seq: u64,
    pub dropped_chunks: u64,
    pub dropped_bytes: u64,
}
```

- 一次传输 read 最多 `MAX_READ_CHUNK_BYTES = 64 KiB`。
- 连续小包在 `RECEIVE_COALESCE_WINDOW_MS = 20` 内合并为一个 chunk；时间戳取首字节时间。
- 上限按 payload 字节统计，默认 4 MiB，范围 256 KiB–64 MiB。
- 超限时按 `seq` 丢最旧的完整 chunk；不切半条；发 `DropNotice`，前端删块并显示可关闭警告条。
- 主/辅通道各自独立 ring、独立统计；接收窗口按时间合并展示，行前缀带 `PRIMARY/FORWARD`。

### 3.4 Session 与 Manager

- `ChannelManager` 是单任务 actor，持有 `primary` 与可选 `forward` 两个 `Session`。
- Tauri command 只向 `mpsc` 发 `ManagerCommand`；transport 只向 `EventSender` 发事件。
- 不使用 `Arc<Mutex<Session>>`；Manager 内部状态只在该任务里可变。
- 命令：`Open`、`Close`、`Send`、`Disconnect`、`SetFormat`、`ClearBuffer`、`StartLog`、`StopLog`、`SetLogOptions`、`Resync`、`Shutdown`。
- 退出：取消所有 transport、flush 日志、关闭文件、join 后台任务。

## 4. 数据流

```text
transport I/O task
  -> TransportEvent::Data
  -> Manager: 合并/时间戳/统计/ring push
  -> Parser -> Formatter -> DisplayBlock
       ├-> IPC 二进制 Channel -> UI
       ├-> LogWriter（UI payload + 日志前缀）
       └-> Stats（1 Hz event）
```

- 日志与 UI 使用同一份 formatter 输出，避免两套格式化逻辑。
- 格式切换：Manager reset pipeline，按 seq 从 ring 重放保留区；UI 清空后重建。
- 缓冲区丢段：Manager 发 `DropNotice`；默认 formatter 无需 reset，自定义 formatter reset + 重放。

## 5. Tauri 命令与事件

### 5.1 Commands

| 命令 | 参数 | 返回 |
| --- | --- | --- |
| `attach_data_channel` | `Channel<InvokeResponseBody>` | `()`；绑定后重放当前缓冲 |
| `open_channel` | `OpenChannelRequest { config, forward? }` | `ChannelSnapshot` |
| `close_channel` | `role` | `()` |
| `send_data` | `SendDataRequest { role, target, format, lineEnding, content }` | `SendResult { bytesWritten }` |
| `disconnect_connection` | `role, connectionId` | `()` |
| `set_display_format` | `role, format, showHexOffset` | `()` |
| `clear_buffer` | `role` | `()` |
| `list_serial_ports` | — | `SerialPortInfo[]` |
| `start_log` | `directory` | `LogState` |
| `stop_log` | — | `LogState` |
| `set_log_options` | `isTimestampEnabled, timestampFormat` | `LogState` |
| `list_local_addresses` | — | `LocalAddress[]`（本机 IPv4 与网卡名） |
| `set_buffer_limit` | `limitBytes` | `()` |
| `list_parsers` | — | `ParserInfo[]` |
| `set_parser` | `name` | `()` |
| `get_app_state` | — | `AppStateSnapshot` |
| `get_stats` | — | `ChannelStats` |
| `resync` | `role` | `()`；触发缓冲重放 |

- `attach_data_channel` 在页面加载后调用；webview 重载后重新绑定并重放。
- 所有命令返回 `Result<T, AppError>`；错误含 `code`、`message`、`detail`。
- 命令参数用请求结构体，避免超过 4 个参数。

### 5.2 Events（低频）

| 事件 | 载荷 |
| --- | --- |
| `channel_state_changed` | `{ role, state, error? }` |
| `connection_list_changed` | `{ role, connections }` |
| `stats_updated` | `{ role, stats }`，1 Hz |
| `log_state_changed` | `{ isActive, directory?, error? }` |
| `app_notice` | `{ level, code, message }` |

高频接收数据不走 event，走二进制 Channel。

### 5.3 二进制数据帧

固定 36 字节头 + UTF-8 payload，小端：

| 偏移 | 长度 | 字段 |
| --- | --- | --- |
| 0 | 4 | magic `"CBRI"`（4 字节 ASCII，按字节比较） |
| 4 | 2 | version，当前 1 |
| 6 | 2 | kind：1=entry，2=drop，3=reset，4=replay_done |
| 8 | 1 | role：0=primary，1=forward |
| 9 | 1 | direction：0=rx，1=tx，2=system |
| 10 | 2 | reserved |
| 12 | 8 | seq |
| 20 | 8 | received_at_ms |
| 28 | 4 | connection_id |
| 32 | 4 | payload_len |
| 36 | N | payload |

- `entry`：payload 为 formatter 输出文本（不含 UI 前缀）。
- `drop`：payload 为空，`seq` 为最旧保留 seq；前端删除更旧块并显示警告。
- `reset`：清空 UI 缓冲，准备重放。
- `replay_done`：重放结束。
- 前端用 `DataView` 解析；`DisplayBuffer` 不进入 Vue 深层响应式，30–60 ms 批量刷新。

## 6. 配置与持久化

### 6.1 文件

```text
<exe-dir>/
  data/
    commbridge.config.json   # 含常用指令分组
    .commbridge.lock
    webview-profile/         # WebView2 用户数据
    logs/                    # 默认日志目录
      instance-<pid>-<启动时间>/
        traffic-YYYYMMDD-HHmmss-SSS.log
```

- 配置目录 = exe 所在目录（不是进程 CWD）。
- 启动写探测：创建临时文件再删除；失败则 `isPersistenceEnabled = false`。
- 文件锁：第一个实例持有 `.commbridge.lock` 并写入；后续实例只读/内存，状态栏提示。
- 配置原子写：临时文件 + rename；保留 `.bak`；解析失败备份原文件并回退默认。
- 常用指令随配置整棵写入；旧配置缺少 `commands` 字段时按空列表处理，不丢其他配置。
- 配置目录可写时持久化，否则内存并提示。

### 6.2 配置模型

```ts
interface AppConfig {
  schemaVersion: 1;
  lastChannel?: ChannelConfig;
  presets: ChannelPreset[];       // 可选；v1 可先为空
  ui: {
    theme: 'dark' | 'light';
    columnWidthsPx: number[];
    fontSizePx: number;
  };
  log: {
    isEnabled: false;             // 启动强制 false
    lastDirectory?: string;
    isTimestampEnabled: boolean;
    timestampFormat: string;
  };
  commands: CommandGroup[];       // 常用指令：{ id, name, items: { id, content, note }[] }
}
```

- `lastChannel` 只加载，不自动打开。
- `log.isEnabled` 启动强制 false；`lastDirectory` 只用于下次选择。
- 预设（可选）：保存/加载配置，不建立并行连接；同一时刻仍只有一个活跃通道。
- 主题/栏宽/字体大小存配置；不可写则每次回默认。

### 6.3 通道配置

```ts
type ChannelConfig =
  | { kind: 'serial'; portName: string; baudRate: number; dataBits: 5|6|7|8;
      stopBits: 'one'|'two'; parity: 'none'|'odd'|'even';
      flowControl: 'none'|'software'|'hardware' }
  | { kind: 'tcpClient'; remoteHost: string; remotePort: number; reconnect: ReconnectConfig }
  | { kind: 'tcpServer'; bindAddress: string; listenPort: number; maxConnections?: number | null }
  | { kind: 'udp'; bindAddress: string; bindPort: number; remoteHost: string; remotePort: number }
  | { kind: 'udpBroadcast'; bindAddress: string; bindPort: number;
      broadcastAddress: string; broadcastPort: number }
  | { kind: 'wsClient'; url: string; subprotocol?: string;
      pingIntervalMs: number; pongTimeoutMs: number; reconnect: ReconnectConfig }
  | { kind: 'wsServer'; bindAddress: string; listenPort: number; subprotocol?: string };

type ForwardConfig =
  | { mode: 'directed'; target:
      | { kind: 'tcpClient'; remoteHost: string; remotePort: number; reconnect: ReconnectConfig }
      | { kind: 'serial'; portName: string; baudRate: number; dataBits: 5|6|7|8;
          stopBits: 'one'|'two'; parity: 'none'|'odd'|'even';
          flowControl: 'none'|'software'|'hardware' } }
  | { mode: 'server'; target:
      { kind: 'tcpServer'; bindAddress: string; listenPort: number; maxConnections: 1 } };
```

- 串口转发源是主通道 serial；目标只能 TCP Client 或串口（定向）或 TCP Server（服务端）。
- 拒绝源/目标同一串口；目标串口独立配置。
- 转发双向、raw；Parser 不参与。

## 7. 格式、日志与默认值

### 7.1 显示格式

- HEX 显示：`AA BB CC ...`；16 字节/行；大写；不再输出右侧 ASCII 侧栏。
- ASCII/UTF-8：控制字符与非法 UTF-8 序列以 `.` 占位；CR/LF 保留换行。
- 偏移默认关；打开后使用当前 session 的绝对流偏移，每次 `open` 从 0 开始。
- 接收数据先按空闲窗口（25 ms 防抖、最长 100 ms）合并后再格式化；前端再把同一来源、间隔 ≤500 ms 的接收块合成一段，避免大段内容拆成多行前缀。
- UTF-8 采用跨块增量解码，多字节字符不会被合并边界截断。
- 接收窗口行首时间戳固定 `YYYY-MM-DD HH:mm:ss.SSS`，不可配置；发送区标题右侧显示格式标签。
- 回显区不做横向滚动：超过宽度的长行按字符自动换行，虚拟滚动按换行后的行数估算高度。
- 右侧连接区只在 TCP / WebSocket 服务端模式显示，其他传输类型隐藏。
- 所有 hover 提示由全局 `v-tip` 指令渲染自绘浮窗；复选框统一自绘，不使用系统默认控件样式。
- 发送行尾：无 / CR / LF / CRLF，默认无。
- HEX 输入：发送框自动大写、按字节补空格；仍校验奇数长度与非法字符，行内提示。
- 自动定时发送：发送区设置间隔，按当前内容/格式/行尾/目标周期发送；通道关闭时自动停止。

### 7.2 日志

- 默认关；开启时用目录选择器；目录下建 `instance-<pid>-<启动时间>/`。
- 文件：`traffic-YYYYMMDD-HHmmss-SSS.log`，使用本次启动时间命名，一次运行一个文件。
- 默认时间戳格式：`%Y-%m-%d %H:%M:%S%.3f`，可在弹窗中开关/自定义。
- 前缀：`[YYYY-MM-DD HH:mm:ss.SSS] [RX|TX] [PRIMARY|FORWARD] [conn:<id>] [ASCII|UTF8|HEX]`。
- 正文 = UI payload；多行只在首行加前缀，续行缩进。
- 时间戳开关与自定义格式按 3.3；接收窗口时间戳不参与该开关。
- 写失败/队列满：丢日志行，状态栏变红，不阻塞收发；用户可重开。

### 7.3 常量

| 常量 | 值 |
| --- | --- |
| `DEFAULT_BUFFER_LIMIT_BYTES` | 4 MiB |
| `MIN_BUFFER_LIMIT_BYTES` | 256 KiB |
| `MAX_BUFFER_LIMIT_BYTES` | 64 MiB |
| `MAX_READ_CHUNK_BYTES` | 64 KiB |
| `RECEIVE_COALESCE_WINDOW_MS` | 20 |
| `STATS_WINDOW_MS` | 1000 |
| `STATS_BUCKET_MS` | 100 |
| `STATS_EMIT_INTERVAL_MS` | 1000 |
| `HEX_BYTES_PER_LINE` | 16 |
| `LOG_ROLL_BYTES` | 10 MiB |
| `LOG_RETENTION_DAYS` | 7 |
| `LOG_MAX_FILES` | 20 |
| `LOG_QUEUE_LINES` | 4096 |
| `MAX_PIPELINE_BUFFER_BYTES` | 1 MiB |
| `DATA_FRAME_HEADER_BYTES` | 36 |
| `COMPACT_BREAKPOINT_PX` | 900 |
| `DEFAULT_BAUD_RATE` | 115200 |

## 8. 错误模型

```rust
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<String>,
}

pub enum ErrorCode {
    SerialPortNotFound,
    SerialPortBusy,
    TcpPortInUse,
    TcpConnectFailed,
    WebSocketHandshakeFailed,
    UdpBindFailed,
    InvalidHex,
    InvalidConfig,
    ConfigNotWritable,
    LogWriteFailed,
    ParserError,
    ConnectionLimitReached,
    Internal,
}
```

- 生产代码不用 `unwrap/expect`；错误带上下文（port、addr、path、role）。
- 命令返回 `Result<T, AppError>`；前端按 `code` 显示行内提示/tooltip。
- 关键路径日志用 `tracing`，span 含 `role`、`conn_id`、`seq`；禁止 `println!`。

## 9. 测试矩阵

| 层 | 内容 | 方式 |
| --- | --- | --- |
| 格式 | ASCII/UTF-8/HEX、非法 UTF-8、HEX 奇数/非法字符、行尾 | Rust 单测 |
| 缓冲 | 整段丢弃、上限边界、单段上限、drop notice | Rust 单测 |
| 统计 | 1s 滑窗、bucket 滚动、总计、重连 | Rust 单测（假时钟） |
| Parser/Formatter | 跨 chunk 帧、reset、重放、丢段 | Rust 单测 |
| IPC | 36 字节头编解码、未知版本、长度校验 | Rust 单测 + TS Vitest |
| TCP | server/client 回环、多客户端接入与广播/指定发送、断线重连 | Rust 集成测试 |
| UDP/广播 | 本机回环、目标地址、广播 flag | Rust 集成测试 |
| WS | client/server 回环、子协议、心跳超时 | Rust 集成测试 |
| 串口 | 单口收发、串口↔TCP | COM4/COM5 硬件测试，`#[ignore]` |
| 串口↔串口 | 双向透传 | 需第二对独立串口；当前用 mock/集成测试，硬件验收后补 |

## 10. 阶段 0 确认清单与风险

确认后进入阶段 1（串口 + TCP + 最小 UI）：

- [ ] C 方案：单窗口单通道、无标签。
- [ ] 配置放 `data/`，不可写则内存；启动不自动连接。
- [ ] 串口↔串口保留；定向目标支持 TCP Client 和串口，服务端目标 TCP Server。
- [ ] 缓冲默认 4 MiB、空闲合并 + 前端合并显示、整段丢弃。
- [ ] 日志正文取 UI payload，前缀另加；默认关。
- [ ] 生产代码禁 `unwrap/expect`，测试代码允许。

已知风险/缺口：

1. **串口↔串口硬件验证**：COM4/COM5 是对接的一对，app 同时打开两端会回环；需第二对独立串口/两个设备，或用“物理对 + com0com 虚拟对 + 两个模拟端”。
2. **配置不可写**：便携目录只读时配置/历史仅内存；Linux AppImage 挂载只读也会走该分支。
3. **多开**：同一 exe 多开只有第一个实例写配置；需要独立配置时复制 exe 到另一目录。
4. **Tauri 版本**：IPC 原始 Channel 依赖 Tauri 2 的 `InvokeResponseBody::Raw`；锁定 2.13.x 并加 IPC 编解码测试。
5. **WebView 差异**：Windows WebView2 先验收；Linux WebKitGTK/macOS WKWebView 后续需实机验证。
