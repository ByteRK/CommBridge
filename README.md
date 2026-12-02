# CommBridge（通联调试台）

多传输通讯调试工具。当前为阶段 1 垂直切片：串口、TCP 客户端、TCP 服务端、统一 Channel、最小 UI、1 秒收发统计。

架构与决策见 [docs/phase-0-architecture.md](docs/phase-0-architecture.md)。

## 已实现

- 串口：端口枚举、波特率/数据位/停止位/校验/流控、收发、1 秒统计。
- TCP 客户端：连接、断线重连、收发。
- TCP 服务端：监听、只允许一个活跃客户端、向当前客户端发送。
- 接收缓冲：按段存储、4 MiB 默认上限、整段丢弃最旧、超限提示。
- 配置持久化：exe 同级 `commbridge.config.json`，保存上次通道、格式、偏移与主题；启动只恢复配置，不自动连接。
- 显示：ASCII / UTF-8 / HEX，经典 HEX dump，偏移开关默认关闭；发送 HEX 行内校验。
- 前端：Vue 3 + TypeScript，三栏最小布局，高频数据走二进制 Channel，不进入深层响应式状态。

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

串口硬件回环测试（需要 COM4/COM5 交叉连接）：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml serial_loopback_between_com4_and_com5 -- --ignored
```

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

- 固定发送历史持久化、日志（阶段 4）。
- UDP、UDP 广播、WebSocket 客户端/服务端（阶段 2）。
- 串口转发（阶段 3）；串口↔串口硬件测试暂时不做。
- 日志、发送历史、完整 Parser/Formatter 管线（阶段 4）。
- 三栏拖拽、虚拟滚动、浅色主题完善与打包（阶段 5）。

## 目录

- `src/`：Vue 前端。
- `src-tauri/`：Rust 后端。
- `docs/`：架构与决策。
