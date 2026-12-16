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
    logging[logging]
    config[config]
    script[script]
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
  mgr --> sess
  mgr --> fmt
  mgr --> ipc
  mgr --> logging
  mgr --> script
  mgr --> transp
  sess --> fmt
  sess --> transp
  config --> transp
  script --> types
  transp --> types
  logging --> types
  fmt --> types
  ipc --> types
  mgr --> types
```

依赖方向严格单向：`L3 → L2 → L1 → L0`。`transport` 不依赖 `channel`，新增一种传输不会波及编排层以上的代码。

## 2. 目录

| 路径 | 职责 |
| --- | --- |
| `src-tauri/src/transport/` | 7 种传输实现 + `Transport` trait。`server.rs` 为 TCP/WS 服务端共用脚手架，`reconnect.rs` 为 TCP/WS 客户端共用退避策略 |
| `src-tauri/src/channel/` | `Session`（传输 + 环形缓冲 + 统计 + 格式）、`ring_buffer`、`stats`、`manager`（单任务 actor：命令、事件、合并、转发、日志、统计发射） |
| `src-tauri/src/format/` | ASCII / UTF-8 / HEX 编解码、HEX 校验、偏移与换行 |
| `src-tauri/src/ipc/` | 二进制数据帧（`DataFrame`）编解码，高频数据不经过 JSON |
| `src-tauri/src/script.rs` | Rhai 发送脚本：独立线程、钩子调用、发送限流与错误回传 |
| `src-tauri/src/logging/` | 独立写线程、队列满丢弃、实例目录与文件命名 |
| `src-tauri/src/config/` | 配置模型、原子写入、只读目录降级与迁移 |
| `src-tauri/src/commands/` | Tauri command 薄封装，无业务逻辑 |
| `src/` | Vue 前端：`components/` 面板、`services/tauri/` 集中 IPC、`display/` 二进制帧与显示缓冲、`styles/` 设计变量 |
| `tools/stress/` | 压测驱动（独立 crate，不参与应用构建与 CI） |

## 3. 运行模型

- **单任务 actor**：`ChannelManager` 独占一个 tokio 任务，命令与传输事件都从 channel 进入，串行处理。这样 `Session`、连接表、日志句柄都不需要锁。
- **单实例单通道**：每个应用实例只持有一个主通道；串口或 TCP 客户端转发时额外挂一个 `role = forward` 的通道，两者共用同一个 actor 与显示序号。
- **事件单入口**：所有传输把 `TransportEvent` 推到同一个 `EventSink`，actor 是唯一消费者，UI 永远不会直接触达传输。
- **UI 只发命令**：`open_channel` / `send_data` / `set_display_format` / `set_script` 等 command 进入 actor 队列，返回快照或结果；接收方向走二进制 Channel，不经过 JSON。
- **脚本线程隔离**：启用发送脚本时，manager 只把 RX 事件投递到有界队列，Rhai 在独立线程执行；脚本发送通过 action 通道回到 manager，绝不直接触碰传输层。

## 4. 接收数据流

```text
transport I/O task
  -> TransportEvent::Data（原始 chunk）
  -> Manager.handle_rx
       -> Session.ring（保留原始 chunk，供缓冲丢弃与重放）
       -> 合并窗口（25 ms 空闲 / 100 ms 上限）
       -> ScriptHost.feed_rx（可选，非转发模式；与显示同一份合并数据）
       -> Formatter（ASCII / UTF-8 / HEX + 偏移开关）
       -> IPC Entry 帧 -> UI 接收窗口
       -> LogWriter（同一份 payload 文本 + 日志前缀）
```

关键设计：

- **合并窗口**：25 ms 空闲或 100 ms 上限触发一次合并，把串口「一次读 1 字节」变成一行显示，而不是一行一字节。
- **脚本看到合并后的消息**：`on_rx` 与接收窗口使用同一份合并 payload，避免驱动按字节读取把 `01 03` 拆成两次回调；脚本不经过 Formatter，仍拿到原始字节。
- **UTF-8 流式解码**：跨 chunk 的多字节字符会暂存尾部，不会被替换成乱码。
- **显示限流**：显示通道有 6 MiB/s 的令牌桶。超过预算的帧只跳过显示，原始字节仍在环形缓冲与日志里，并给出一次 `displayLimited` 提示——这样洪水流量不会把 WebView 撑爆。
- **只影响新数据**：切换显示格式/HEX 偏移不会重放或清空历史，只对之后收到的数据生效。
- **转发去向可追溯**：转发服务端的 RX 是每客户端互斥开关，每个显示块带「是否真的写入主通道」标志；接收窗口对每台设备标注 `→ 串口` / `→ TCP 客户端` / `仅显示`，来回切换 RX 来源后仍能回溯当时实际下发的数据。
- **能分清是谁发的**：一对多模式下，接收窗口把 `conn #N` 和对端地址一起显示（取连接列表里的 `label`），日志前缀写成 `[conn:N ip:port]`；串口这类单连接模式不附地址，仍是 `[conn:0]`。
- **转发优先**：转发直接透传原始字节，不经过 Formatter，也不等待合并窗口。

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
```

新增传输：实现 `Transport` 并在 `build_transport` 加一个分支，UI 与编排层都不用改。

## 6. 发送脚本

- 脚本库元数据在 `AppConfig.script`，每个脚本源码为 `data/scripts/<id>.rhai`；发送框底部的下拉框切换当前脚本。
- 脚本库由后端拥有：启动时 manager 直接从配置准备启用状态与源码，打开通道即可启动，不依赖界面先同步；界面整体保存配置（`save_config`）时会保留后端当前的脚本库，避免旧快照把启用状态改回去。
- 只在非转发模式启动；`save_script` / `set_active_script` / `set_script_enabled` 更新库并调用 manager 的 `set_script`。
- manager 把每个合并后的 RX 载荷投递到 256 条的有界队列；Rhai 线程执行 `on_rx`，队列满只丢脚本事件，不影响显示/日志/统计。
- 脚本发送以 `ScriptAction` 回到 manager，走与 UI 发送相同的 `Session::send`、TX 回显与日志路径；单次 64 KiB、50 次/秒上限在脚本线程侧限制。
- 运行期错误会停止脚本并发出 `app_notice`；启动/停止通过 `script_state_changed` 事件同步前端，发送框按钮切到“停止”，状态栏显示“运行中”。

详细接口与限制见 [scripts.md](scripts.md)。

## 7. 前端

- `App.vue` 持有页面状态（通道配置、列宽、主题、日志选项），把数据帧写入 `DisplayBuffer` 后按可视行虚拟滚动渲染。
- 脚本编辑区用 CodeMirror 6 做 Rhai 词法高亮，编辑停顿后调用 `validate_script`，复用后端 Rhai 编译器返回 1-based 行/列错误。
- 高频数据用 `Channel<ArrayBuffer>` + 自研二进制帧，避免 JSON 序列化开销；只有状态、统计、连接列表走 JSON 事件。
- 样式集中在 `src/styles/tokens.css` 的设计变量里，主题切换只改变量。

## 8. 与旧文档的关系

本文合并了已删除的 `docs/phase-0-architecture.md`（阶段 0 的临时接口草案）。草案中的 `Channel/Session`、`Parser` 接口在实现过程中做过收敛；当前版本起为保持工具简单，解析器管道已整体移除，接收窗口直接显示原始字节。这里以最终代码为准，避免两份架构说明长期不同步。
