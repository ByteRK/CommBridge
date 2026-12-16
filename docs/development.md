# 开发指南

## 1. 环境

| 依赖 | 版本 | 说明 |
| --- | --- | --- |
| Node.js | 22+ | 前端构建 |
| Rust | stable（MSVC 工具链） | 后端 |
| Visual Studio C++ Build Tools | 2019+ | Windows 链接器 |
| WebView2 Runtime | 系统自带 | Windows 10 1803+ / 11 默认已装 |
| Linux 额外依赖 | `libwebkit2gtk-4.1-dev` 等 | 见 [packaging.md](packaging.md) |

## 2. 常用命令

```powershell
npm install                 # 安装前端依赖
npm run tauri dev           # 开发模式（Vite + 热更新）
npm run build               # 只构建前端（vue-tsc + vite）
npm run tauri build -- --no-bundle   # 便携单 exe，产物 src-tauri/target/release/CommBridge.exe
cargo test --manifest-path src-tauri/Cargo.toml          # Rust 单测
cargo test --manifest-path src-tauri/Cargo.toml -- --ignored   # 需要硬件的串口回环
```

## 3. 测试

- 单测覆盖：TCP 服务端/客户端回环、多客户端广播与指定发送、UDP 与 UDP 广播、WebSocket 回环与单设备约束、格式编解码与 HEX 校验、环形缓冲丢弃、1 秒滑动统计、IPC 帧编解码、配置持久化与迁移、日志渲染与写盘、串口 / TCP 客户端转发校验与 RX 互斥分配、连接交接、Rhai 脚本编译/钩子/限流/错误回传。
- 固定测试端口：TCP `39123–39124`、UDP `39201–39212`、WebSocket `39221–39222`。被占用时先释放，应用运行时不占用固定端口。
- 需要硬件的用例默认 `#[ignore]`：

```powershell
# COM4/COM5 必须交叉接线（TX↔RX、共地）
cargo test --manifest-path src-tauri/Cargo.toml serial_loopback_between_com4_and_com5 -- --ignored
```

## 4. 版本号

一次版本升级要同步五处（构建与展示都依赖它们）：

- `package.json` → `version`
- `package-lock.json` → 根 `version` 与 `packages[""].version`
- `src-tauri/Cargo.toml` → `[package] version`
- `src-tauri/tauri.conf.json` → `version`
- `src/constants.ts` → `APP_VERSION`

`src-tauri/Cargo.lock` 里 `commbridge` 的版本由 cargo 在下次构建时自动更新。

## 5. 发布流程

1. 合并到 `master`，确认 `cargo test` 与 `npm run build` 通过。
2. 按上节同步版本号，提交 `chore(release): vX.Y.Z`。
3. 打 tag 并推送：

```powershell
git tag v1.0.0
git push origin master --tags
```

4. GitHub Actions 的 `.github/workflows/release.yml` 会在 tag 推送后构建三平台产物并挂到 Release：

| 平台 | 产物 |
| --- | --- |
| Windows | `CommBridge_<version>_x64-setup.exe`（NSIS）、`CommBridge_<version>_x64-portable.zip`（免安装） |
| Linux | `CommBridge_<version>_amd64.AppImage`、`.deb` |
| macOS | `CommBridge_<version>_aarch64.app.zip` / `_x64.app.zip`（含 .app）、`.dmg` |

5. 也可在 Actions 页面手动 `workflow_dispatch`，只构建不上传 Release（便于验证）。

## 6. 压测工具

`tools/stress` 是独立 crate，**不参与**应用构建与 CI。它启动真实的 release 可执行文件，通过 WebView2 DevTools + Tauri IPC 驱动，能测并发、吞吐、长稳、重连与内存/句柄。

```powershell
cd tools/stress
cargo build --release
.\target\release\commbridge-stress.exe soak --exe ..\..\src-tauri\target\release\CommBridge.exe --minutes 32
```

场景与参数见 [stress-test.md](stress-test.md)。

## 7. 调试技巧

- 前端热更新：`npm run tauri dev`，改 `src/` 即时生效。
- 看后端日志：设置环境变量 `RUST_LOG=debug` 后启动，tracing 输出到 stderr。
- 远程调试 release 窗口：设置 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9330`，再访问 `http://127.0.0.1:9330/json`。
- 查看运行数据：exe 同级 `data/`（配置、日志、WebView2 profile）；该目录已在 `.gitignore` 中。
