# CommBridge

串口、TCP、UDP、WebSocket 装进同一个窗口的通讯调试工具。一个通道、一条时间线、一份统计，省掉「串口助手 + 网络调试助手 + 抓包工具」的来回切换。

![CommBridge 交互演示](docs/images/demo.gif)

## 功能

- **七种链路**：串口、TCP 客户端、TCP 服务端、UDP、UDP 广播、WebSocket 客户端、WebSocket 服务端，参数填好点「打开」就能收发。
- **一对多连接**：服务端模式下，右栏列出每个客户端的地址、收发字节，可单独断开、单独发送或全部广播；回显和日志都会标出 `conn #N 地址`，不会分不清是谁发的。
- **串口 / TCP 客户端转发**：定向转发到 TCP 客户端或串口，或作为 TCP 服务端广播给多个设备；串口源与 TCP 客户端源使用同一套转发模式。RX 同一时间只允许一台回传，可在列表里逐台开关 TX/RX。
- **原始字节优先**：直接显示传输层字节，ASCII / UTF-8 / HEX 随时切换，保留时间戳与可选偏移，不做隐式协议解析。
- **Rhai 发送脚本**：定时发送、收到指定数据自动回复；脚本库可新建、删除、上下排序，编辑器有语法高亮和实时语法检查。
- **常用指令**：分组管理，悬停行内「发送」直接发出，也支持按间隔自动发送。
- **查看历史不被打断**：向上滚动、拖动滚动条或选中文本就暂停自动跟随，数据继续接收；点「回到底部」恢复。
- **接收缓冲**：按字节限长（256 KiB–64 MiB），超限丢最旧并提示，原始数据仍在缓冲与日志里。
- **界面**：外观跟随系统（可切浅色/深色）、可拖拽三栏、窄窗口自动变抽屉、数据字号 12–20px。
- **统计与日志**：收发总字节与 1 秒速率，日志按实例分文件、时间戳可开关可自定义、队列满不阻塞收发。
- **便携**：配置与日志放在 exe 同级的 `data/`，目录不可写时自动降级为内存保存。

## 快速开始

从 [Releases](https://github.com/ByteRK/CommBridge/releases) 下载：

| 平台 | 产物 | 说明 |
| --- | --- | --- |
| Windows x64 | `CommBridge_*_x64-portable.zip` | 解压即用，依赖系统 WebView2（Win10 1803+ / Win11 自带） |
| Windows x64 | `CommBridge_*_x64-setup.exe` | 安装包，缺 WebView2 时联网引导 |
| Linux x64 | `CommBridge_*_amd64.AppImage` | `chmod +x` 后直接运行 |
| macOS | `CommBridge_*_app.zip` / `.dmg` | 未签名，首次打开需右键「打开」放行 |

启动后：左栏选链路、填参数 → 顶部「打开」→ 中间收发。右栏可管连接和常用指令，底部状态栏看速率、缓冲和日志。

## 构建

需要 Node.js 22+、Rust stable（Windows 还需 MSVC 工具链）。

```bash
npm install
npm run tauri dev                  # 开发模式
npm run tauri build -- --no-bundle # 只出单文件 exe
npm run tauri build                # 当前平台的安装包 / AppImage / dmg
```

三平台的依赖、签名与公证风险见 [docs/packaging.md](docs/packaging.md)；推 `v*` tag 后由 GitHub Actions 自动产出全部产物。

## 文档

| 文档 | 内容 |
| --- | --- |
| [架构说明](docs/architecture.md) | 分层、模块职责、接收数据流、关键接口 |
| [协议与能力矩阵](docs/protocols.md) | 七种链路的能力差异、服务端连接约束、重连与缓冲规则 |
| [开发指南](docs/development.md) | 环境、命令、测试端口、版本号同步、发布流程 |
| [发送脚本](docs/scripts.md) | Rhai 钩子、API、限制与示例 |
| [打包与分发](docs/packaging.md) | 三平台产物、依赖、签名风险、CI |
| [压力测试报告](docs/stress-test.md) | 并发、吞吐、32 分钟长稳、内存与句柄数据 |
| [FAQ](docs/faq.md) | WebView2、串口、端口占用、数据目录等常见问题 |

压测驱动在 `tools/stress/`（独立 crate，不参与应用构建）。

## 开源协议

[MIT License](LICENSE) ｜ 作者：Ricken
