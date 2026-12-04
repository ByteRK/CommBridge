# CommBridge

一个把串口、TCP、UDP、WebSocket 收进同一个窗口的跨平台通讯调试工具。单个通道、一条时间线、一份统计，用来替代「串口助手 + 网络调试助手 + 抓包工具」的来回切换。

![CommBridge 主界面（深色）](docs/images/main-dark.png)

![CommBridge 交互演示](docs/images/demo.gif)

## 功能特性

- **七种链路，一个抽象**：串口、TCP 客户端、TCP 服务端（多客户端）、UDP、UDP 广播、WebSocket 客户端、WebSocket 服务端（单设备），统一 `Transport` 接口，UI 不依赖具体实现。
- **串口转发**：定向转发到 TCP 客户端或另一个串口；或作为 TCP 服务端广播：设备接入默认接收串口 TX，RX 同一时间只允许一台回传，可在右侧设备列表逐台开关 TX/RX。
- **原始字节优先**：接收窗口直接显示传输层原始字节，ASCII / UTF-8 / HEX 一键切换，保留时间戳与偏移，不做隐式协议解析。
- **Rhai 发送脚本**：非转发模式下可定时发送、收到指定命令自动回复；脚本库管理、编辑区语法高亮与实时语法检查（后端同一套 Rhai 编译器）、内置「编写指引」（语法速查 + Rhai 官方 Wiki 链接）、下拉切换当前脚本；编辑弹窗跟随窗口尺寸，可拖拽调整或放大到接近全屏；运行中会在发送框与状态栏标注；脚本跑在独立线程，带执行步数、发送频率与队列上限保护。
- **收发格式**：ASCII / UTF-8 / HEX 一键切换；HEX 大写空格分隔、不可打印字符占位、偏移地址可选；HEX 输入行内校验。
- **连接管理**：服务端连接列表展示标识、状态、收发字节，支持单发、群发、断开指定连接。
- **接收缓冲**：按字节限长（256 KiB–64 MiB），超限丢最旧并提示；高吞吐时显示自动限流，原始数据仍在缓冲与日志中。
- **查看历史不被打断**：接收窗口默认跟随新数据；向上滚动、拖动滚动条或选中文本即暂停自动跟随，数据继续接收但视口不动，可随时点击「回到底部 ↓」恢复；缓冲区丢弃最旧数据时按被移除高度平移视口，不会跳回底部。
- **统计与日志**：收发总字节 + 1 秒滑动速率；日志按实例隔离、时间戳可开关可自定义、队列满不阻塞收发。
- **常用指令与定时发送**：分组管理、悬停直发、按间隔自动发送。
- **工程风格界面**：外观跟随系统（可切换浅色/深色）、自绘标题栏、可拖拽三栏、虚拟滚动、12–20px 数据字号、颜色 + 图标 + 文字三重状态编码。
- **便携运行**：配置与日志放在 exe 同级 `data/`，只读目录自动降级；Windows 便携包免安装。

## 快速开始

从 [Releases](https://github.com/ByteRK/CommBridge/releases) 下载对应平台的包：

| 平台 | 推荐产物 | 说明 |
| --- | --- | --- |
| Windows x64 | `CommBridge_*_x64-portable.zip` | 解压即用，依赖系统 WebView2（Win10 1803+ / Win11 自带） |
| Windows x64 | `CommBridge_*_x64-setup.exe` | NSIS 安装包，缺 WebView2 时联网引导 |
| Linux x64 | `CommBridge_*_amd64.AppImage` | `chmod +x` 后直接运行 |
| macOS | `CommBridge_*_app.zip` / `.dmg` | 未签名，首次打开需右键「打开」放行 |

启动后在左栏选择链路类型、填好参数，点顶部「打开」即可开始收发。

## 构建

需要 Node.js 22+、Rust stable（Windows 需 MSVC 工具链）。

```bash
npm install
npm run tauri dev                       # 开发模式
npm run tauri build -- --no-bundle      # 便携单 exe
npm run tauri build                     # 当前平台的安装包 / AppImage / dmg
```

三平台依赖、签名与公证的现状与风险见 [docs/packaging.md](docs/packaging.md)；打 tag 后由 GitHub Actions 自动产出全部产物。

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
