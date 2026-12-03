# 架构说明

CommBridge 是 Tauri 2 桌面应用：Rust 负责通讯调度、缓冲、格式化、日志与统计，Vue 3 负责渲染与交互。本文说明分层、模块职责与关键数据流。

## 1. 分层

```mermaid
graph TD
  subgraph L3["入口层"]
    lib[lib.rs / app.rs]
    cmds[commands/*]
  end
  subgraph L2["编排层"]
    mgr[channel/manager]
    sess[channel/session]
  end
  subgraph L1["能力层"]
    fmt[format]
    ipc[ipc]
    parser[parser]
    logging[logging]
    config[config]
    transp[transport]
  end
  subgraph L0["基础层"]
    types[types]
    consts[constants]
    err[error]
  end

  lib --> cmds
  lib --> mgr
  lib --> config
  cmds --> mgr
  cmds --> config
  cmds --> logging
  cmds --> parser
  mgr --> sess
  mgr --> fmt
  mgr --> ipc
  mgr --> parser
  mgr --> logging
  mgr --> transp
  sess --> fmt
  sess --> parser
  sess --> transp
  config --> transp
  config --> parser
  transp --> types
  parser --> types
  logging --> types
  fmt --> types
  ipc --> types
  mgr --> types
```

依赖方向严格单向：`L3 → L2 → L1 → L0`。`transport` 不依赖 `channel`，`parser` 不依赖 `transport`，所以新增一种传输或一种解析器都不会波及另一端。

## 2. 目录

| 路径 | 职责 |
| --- | --- |
| `src-tauri/src/transport/` | 7 种传输实现 + `Transport` trait。`server.rs` 为 TCP/WS 服务端共用脚手架，`reconnect.rs` 为 TCP/WS 客户端共用退避策略 |
| `src-tauri/src/channel/` | `Session`（传输 + 环形缓冲 + 统计 + 格式）、`ring_buffer`、`stats`、`manager`（单任务 actor：命令、事件、合并、转发、日志、统计发射） |
| `src-tauri/src/format/` | ASCII / UTF-8 / HEX 编解码、HEX 校验、偏移与换行 |
| `src-tauri/src/ipc/` | 二进制数据帧（`DataFrame`）编解码，高频数据不经过 JSON |
| `src-tauri/src/parser/` | 可插拔解析管道（透传、STX/ETX 示例） |
| `src-tauri/src/logging/` | 独立写线程、队列满丢弃、实例目录与文件命名 |
| `src-tauri/src/config/` | 配置模型、原子写入、只读目录降级与迁移 |
| `src-tauri/src/commands/` | Tauri command 薄封装，无业务逻辑 |
| `src/` | Vue 前端：`components/` 面板、`services/tauri/` 集中 IPC、`display/` 二进制帧与显示缓冲、`styles/` 设计变量 |
| `tools/stress/` | 压测驱动（独立 crate，不参与应用构建与 CI） |

## 3. 运行模型

- **单任务 actor**：`ChannelManager` 独占一个 tokio 任务，命令与传输事件都从 channel 进入，串行处理。这样 `Session`、连接表、日志句柄都不需要锁。
- **单实例单通道**：每个应用实例只持有一个主通道；串口转发时额外挂一个 `role = forward` 的通道，两者共用同一个 actor 与显示序号。
- **事件单入口**：所有传输把 `TransportEvent` 推到同一个 `EventSink`，actor 是唯一消费者，UI 永远不会直接触达传输。
- **UI 只发命令**：`open_channel` / `send_data` / `set_display_format` 等 command 进入 actor 队列，返回快照或结果；接收方向走二进制 Channel，不经过 JSON。

## 4. 接收数据流

```text
transport I/O task
  -> TransportEvent::Data（原始 chunk）
  -> Manager.handle_rx
       -> Session.ring（保留原始 chunk，供缓冲丢弃与重放）
       -> Parser.feed(chunk) -> Frame[]
       -> Formatter（ASCII / UTF-8 / HEX + 偏移开关）
       -> IPC Entry 帧 -> UI 接收窗口
       -> LogWriter（同一份 payload 文本 + 日志前缀）
```

关键设计：

- **合并窗口**：25 ms 空闲或 100 ms 上限触发一次合并，把串口「一次读 1 字节」变成一行显示，而不是一行一字节。
- **UTF-8 流式解码**：跨 chunk 的多字节字符会暂存尾部，不会被替换成乱码。
- **显示限流**：显示通道有 6 MiB/s 的令牌桶。超过预算的帧只跳过显示，原始字节仍在环形缓冲与日志里，并给出一次 `displayLimited` 提示——这样洪水流量不会把 WebView 撑爆。
- **转发优先**：串口转发直接透传原始字节，不经过 Parser 与 Formatter，也不等待合并窗口。

## 5. 关键接口

```rust
// transport/mod.rs
#[async_trait]
pub trait Transport: Send {
    async fn open(&mut self, config: TransportConfig, events: EventSink) -> Result<(), TransportError>;
    async fn send(&mut self, target: SendTarget, payload: Bytes) -> Result<(), TransportError>;
    async fn close(&mut self) -> Result<(), TransportError>;
    async fn disconnect(&mut self, connection_id: ConnectionId) -> Result<(), TransportError>;
}

// parser/mod.rs
pub trait Parser: Send {
    fn name(&self) -> &'static str;
    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>);
    fn reset(&mut self);
}
```

新增传输：实现 `Transport` 并在 `build_transport` 加一个分支。新增解析器：实现 `Parser` 并在 `parser::build_parser` 注册，UI 与传输层都不用改（见 [parsers.md](parsers.md)）。

## 6. 前端

- `App.vue` 持有页面状态（通道配置、列宽、主题、日志选项），把数据帧写入 `DisplayBuffer` 后按可视行虚拟滚动渲染。
- 高频数据用 `Channel<ArrayBuffer>` + 自研二进制帧，避免 JSON 序列化开销；只有状态、统计、连接列表走 JSON 事件。
- 样式集中在 `src/styles/tokens.css` 的设计变量里，主题切换只改变量。

## 7. 与旧文档的关系

本文合并了已删除的 `docs/phase-0-architecture.md`（阶段 0 的临时接口草案）。草案中的 `Channel/Session`、`Parser` 接口在实现过程中做了收敛（例如 `Parser` 改为 `feed(chunk, frames)` 以支持跨 chunk 半帧），这里以最终代码为准，避免两份架构说明长期不同步。
