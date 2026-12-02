# CommBridge（通联调试台）

多传输通讯调试工具。当前版本 **v0.3.0（阶段 3）**：串口、TCP 客户端/服务端、UDP、UDP 广播、WebSocket 客户端/服务端、串口转发（定向转发 / 服务端透传），统一 Channel、连接管理、1 秒收发统计与最小可用 UI。

架构与决策见 [docs/phase-0-architecture.md](docs/phase-0-architecture.md)。

## 阶段进度

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| 0 | 架构确认 | 已完成 |
| 1 | 串口 + TCP + 最小 UI | 已完成（v0.1.0） |
| 2 | UDP / UDP 广播 / WebSocket 客户端与服务端 | 已完成（v0.2.0） |
| 3 | 串口转发（定向 / 服务端） | 已完成（v0.3.0） |
| 4 | 格式、日志、发送历史、统计完善 | 未开始 |
| 5 | UI 风格与打包 | 未开始 |
| 6 | Parser 扩展验证 | 未开始 |

## 已实现

- 串口：端口枚举、波特率/数据位/停止位/校验/流控、收发、1 秒统计。
- TCP 客户端：连接、断线重连、收发。
- TCP 服务端：监听、只允许一个活跃客户端、连接列表、单发/群发/断开。
- UDP：本地端口绑定、远端目标可配置、收发。
- UDP 广播：本地端口绑定、广播地址/端口可配置、收发。
- WebSocket 客户端：ws:// 与 wss://、子协议、Ping/Pong 心跳、断线重连。
- WebSocket 服务端：监听、只允许一个活跃客户端、子协议协商、连接列表、单发/群发/断开。
- 串口转发：源通道必须是串口；两种模式
  - 定向转发：双向 raw 透传到 TCP 客户端或另一个串口（拒绝与源串口同名）；
  - 服务端透传：作为 TCP 服务端等待设备接入，只允许一台设备连接，双向 raw 透传。
- 转发通道（role=forward）独立 ring、独立统计、独立连接列表；关闭源通道会一并关闭转发通道。
- 统一 `Transport` trait 与单任务 Manager actor；trait 内置 `disconnect`，服务端传输实现单连接约束。
- 连接管理：设备标识、状态、收/发字节，指定连接发送、向所有连接发送、断开指定连接；连接字节统计随 1 Hz 状态事件刷新。
- 发送回显：发送成功后以 TX 帧进入接收窗口并参与日志与统计。
- 接收缓冲：按段存储、4 MiB 默认上限、整段丢弃最旧、超限提示。
- 配置持久化：exe 同级 `commbridge.config.json`，保存上次通道（7 种配置）、格式、偏移与主题；启动只恢复配置，不自动连接。
- 显示：ASCII / UTF-8 / HEX，经典 HEX dump，偏移开关默认关闭；发送 HEX 行内校验。
- 前端：Vue 3 + TypeScript，三栏布局，高频数据走二进制 Channel，不进入深层响应式状态。

## 开发环境

- Windows 10/11 + WebView2 Runtime。
- Rust stable MSVC + Visual Studio C++ 工具链。
- Node.js 22+。

## 运行

```powershell
npm install
npm run tauri dev
```

便携 release exe：

```powershell
npm run tauri build -- --no-bundle
# 产物：src-tauri/target/release/commbridge.exe
```

## 验证

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npm run build
```

Rust 测试覆盖：TCP 服务端/客户端回环、第二连接拒绝、指定连接发送与断开；UDP 点对点回环；UDP 广播发送；WebSocket 服务端/客户端回环、第二客户端拒绝与断开；格式编解码、HEX 校验、接收缓冲丢弃、1 秒滑动统计、IPC 帧编解码、发送目标线格式、配置持久化、串口转发配置校验。

串口/串口转发硬件回环测试（需要 COM4/COM5 交叉连接）：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml serial_loopback_between_com4_and_com5 -- --ignored
```

串口转发的人工验证：串口源（如 COM4）+ 定向目标 TCP 客户端连接一个本机 TCP 工具（如 `nc`/串口助手），或服务端透传模式再用一个 TCP 客户端接入；双向发送应原样透传。自动测试覆盖转发配置校验与目标构建，真实串口链路需硬件。

WebSocket 集成测试使用本机端口 39221–39222，TCP 使用 39123–39124，UDP 使用 39201–39212；如端口被占用请先释放。这些端口只用于 `cargo test`，应用运行时不占用固定端口。

## WebView2 数据目录

应用不把 WebView2 profile 放在 `%LOCALAPPDATA%\<identifier>`，而是在 exe 同级创建
`webview-profile/`，再交给 WebView2。这样可避开部分 Windows 主机上新 profile
创建失败的问题（表现为 `Failed to setup app: 拒绝访问 (os error 5)` 或
`0x8000FFFF`）。只有 exe 目录不可写时才回退到 Tauri 的 app-data 目录。

- 不要把 `webview-profile/` 提交到 git（已在 `.gitignore`）。
- 如果 exe 放在 `Program Files` 等只读目录，请把整个应用目录复制到用户可写目录，
  例如 `D:\Tools\CommBridge\`。
- 如果仍失败，再检查安全软件是否拦截 `msedgewebview2.exe`，把应用目录和
  `C:\Program Files (x86)\Microsoft\EdgeWebView\Application\` 加入信任区。

## 尚未实现

- 日志自动保存、时间戳开关与自定义格式、实例隔离（阶段 4）。
- 固定发送历史持久化与接收缓冲上限配置（阶段 4）。
- 三栏拖拽、虚拟滚动、浅色主题完善与打包配置（阶段 5）。
- Parser/Formatter 可插拔管道与示例解析器（阶段 6）；当前为直通格式化。

## 目录

- `src/`：Vue 前端；`src/components/` 为面板组件，`src/services/tauri/` 集中 IPC 封装。
- `src-tauri/`：Rust 后端；`transport/` 为各传输实现，`channel/manager/` 为单任务 actor（命令、事件路由、透传），`channel/` 为 Session、缓冲与统计。
- `docs/`：架构与决策。
