# CommBridge（通联调试台）

多传输通讯调试工具。当前版本 **v0.7.0**：串口、TCP 客户端/服务端、UDP、UDP 广播、WebSocket 客户端/服务端、串口转发（定向转发 / 服务端透传），统一 Channel、连接管理、日志、发送历史、可配置接收缓冲、1 秒收发统计、可拖拽三栏与虚拟滚动 UI、可插拔 Parser 管道（含示例 STX/ETX 帧解析器），以及无边框自绘标题栏（可在工具栏切回系统标题栏）。

架构与决策见 [docs/phase-0-architecture.md](docs/phase-0-architecture.md)，打包说明见 [docs/packaging.md](docs/packaging.md)，解析器扩展见 [docs/parsers.md](docs/parsers.md)。

## 阶段进度

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| 0 | 架构确认 | 已完成 |
| 1 | 串口 + TCP + 最小 UI | 已完成（v0.1.0） |
| 2 | UDP / UDP 广播 / WebSocket 客户端与服务端 | 已完成（v0.2.0） |
| 3 | 串口转发（定向 / 服务端） | 已完成（v0.3.0） |
| 4 | 格式、日志、发送历史、统计完善 | 已完成（v0.4.0） |
| 5 | UI 风格与打包 | 已完成（v0.5.0） |
| 6 | Parser 扩展验证 | 已完成（v0.6.0） |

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
- 日志：默认关闭，开启时选择目录；按实例隔离（`instance-<pid>-<启动时间戳>/`），文件按日滚动 `traffic-YYYYMMDD.log`；时间戳可开关、格式可自定义（默认 `HH:mm:ss.fff`）；前缀包含方向、通道角色、连接与格式；多行只有首行带前缀；写失败状态栏变红并可重新开启；队列满丢弃日志行不阻塞收发。
- 发送历史：由后端记录每次成功发送（内容、格式、目标通道、时间、字节数）；固定项持久化到 exe 同级 `commbridge.history.jsonl`，非固定项仅内存；支持固定/取消固定、删除单条、清空未固定/全部清空；目录不可写时仅内存并提示。
- 接收缓冲：默认 4 MiB，可在 256 KiB–64 MiB 间配置；超限整段丢弃最旧数据并可一键调整；超限提示条可关闭。
- 接收/发送格式：ASCII / UTF-8 / HEX 可切换；HEX dump 带空格、不可打印字符 `.` 占位、偏移开关默认关闭；发送 HEX 行内校验。
- 可插拔 Parser 管道：传输原始 chunk → `Parser`（可跨 chunk 缓存半帧）→ 格式化显示与日志；工具栏可切换 `透传` / 示例 `STX/ETX 帧` 解析器，切换后重放当前缓冲；串口转发仍为原始字节直通。新增解析器只需实现 trait 并在后端注册表登记，传输层与 UI 无需改动（步骤见 [docs/parsers.md](docs/parsers.md)）。
- 接收/发送统计：总字节与 1 秒滑动窗口速度，1 Hz 刷新。
- UI：深色默认 + 浅色主题；**默认无系统边框、使用自绘标题栏**（品牌、版本、最小化/最大化/关闭，拖拽区支持双击最大化），工具栏“系统标题栏”开关可随时切回系统标题栏并持久化；左/中/右三栏宽度可拖拽（双击复位、键盘方向键调整）；接收窗口按文本行高做虚拟滚动（只渲染可视区），向上滚动暂停跟随并提供“回到底部”；数据区字号 12–16px 可配置；窗口宽度 < 1024px 时右栏自动变抽屉、左栏可收起；连接/转发/日志状态均为颜色+图标+文字三重编码；`Ctrl+Enter` 发送、`Esc` 关闭抽屉并移出焦点。
- 打包：便携单 exe（`tauri build --no-bundle`）、Windows NSIS、Linux AppImage、macOS DMG 的配置与依赖说明见 [docs/packaging.md](docs/packaging.md)；WebView2 缺失说明、数据目录与只读目录降级均已记录。
- 配置持久化：exe 同级 `commbridge.config.json`，保存上次通道（7 种配置）、转发配置、主题、格式、偏移、缓冲上限、日志目录与时间戳选项；启动只恢复配置，不自动连接、不自动开日志。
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
# 产物：src-tauri/target/release/commbridge.exe（单文件，依赖系统 WebView2）
```

安装包与跨平台构建（Windows NSIS / Linux AppImage / macOS DMG、依赖与图标说明）见
[docs/packaging.md](docs/packaging.md)。

## 验证

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npm run build

# 便携单 exe 构建验证（release + LTO，约 2 分钟）
npm run tauri build -- --no-bundle
# 产物：src-tauri/target/release/commbridge.exe（约 9 MB）
```

release 冒烟：启动该 exe 应创建窗口、exe 同级 `webview-profile/` 与 `.commbridge.lock`；
若 WebView2 不可用请参考下方「WebView2 数据目录」。

Rust 测试覆盖：TCP 服务端/客户端回环、第二连接拒绝、指定连接发送与断开；UDP 点对点回环；UDP 广播发送；WebSocket 服务端/客户端回环、第二客户端拒绝与断开；格式编解码、HEX 校验、接收缓冲丢弃与上限调整、1 秒滑动统计、IPC 帧编解码、发送目标线格式、配置持久化（含日志/缓冲上限/栏宽/字号/解析器字段）、串口转发配置校验、日志行渲染与实例目录写盘、固定发送历史持久化/取消固定/删除/清空、Parser 注册表与 STX/ETX 跨 chunk 拼帧、Parser→Formatter 管线。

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

## 尚未实现 / 后续计划

- Linux / macOS 实机打包与 WebView 差异验证（配置与步骤已写入打包文档，Windows 已验证）。
- 更多协议解析器（Modbus、自定义帧头帧尾等）：接口与注册步骤已就绪，见 [docs/parsers.md](docs/parsers.md)。

## 目录

- `src/`：Vue 前端；`src/components/` 为面板组件，`src/services/tauri/` 集中 IPC 封装。
- `src-tauri/`：Rust 后端；`transport/` 为各传输实现，`channel/manager/` 为单任务 actor（命令、事件路由、透传），`channel/` 为 Session、缓冲与统计，`logging/` 为日志写入线程，`history/` 为发送历史存储，`parser/` 为可插拔解析管道。
- `docs/`：架构与决策；`docs/packaging.md` 为各平台打包说明。
