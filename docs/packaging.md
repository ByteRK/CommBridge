# CommBridge 打包与分发

> 适用版本：v0.5.0。目标见 `TaskRequirements.md` 第 7 节：优先免安装便携单可执行文件，
> Tauri 2 在 Windows/Linux 上本身是单个可执行文件（WebView 由系统提供）。

## 版本号位置

一次版本升级需要同步四处：

- `package.json` → `version`
- `package-lock.json` → 根 `version` 与 `packages[""].version`
- `src-tauri/Cargo.toml` → `[package] version`
- `src-tauri/tauri.conf.json` → `version`
- 前端展示版本：`src/constants.ts` → `APP_VERSION`

`src-tauri/Cargo.lock` 的 `commbridge` 版本由 cargo 在下次构建时自动更新。

## Windows

环境：Windows 10/11、Rust stable MSVC、Visual Studio C++ Build Tools、Node.js 22+、
WebView2 Runtime（现代 Win10/11 通常已预装；未安装时 Tauri 安装包可引导安装）。

### 便携单 exe（推荐）

```powershell
npm install
npm run tauri build -- --no-bundle
# 产物：src-tauri/target/release/CommBridge.exe（mainBinaryName 指定）
```

- 单文件即用，无需安装；把 exe 放到可写目录（如 `D:\Tools\CommBridge\`）。
- 运行依赖系统 WebView2 Runtime；Windows 10 1803+ / Windows 11 默认自带。
- 首次运行会在 exe 同级创建 `data/`（可写时），运行数据都放在其中：
  - `data/webview-profile/`（WebView2 用户数据，避免 `%LOCALAPPDATA%` 权限问题）
  - `data/commbridge.config.json`（配置与常用指令；目录不可写时仅内存）
  - `data/logs/`（默认日志目录；按实例与启动时间生成日志文件）
- 旧版本放在根目录的配置、`logs/` 与 `webview-profile/` 会自动迁移到 `data/`。
- exe 目录只读（如 `Program Files`）时，配置/日志退化为内存或不可用，
  建议整个目录复制到用户可写路径。
- 体积预期：约 10–25 MB（LTO + opt-level="s" + strip）。

### NSIS 安装包（可选）

```powershell
npm run tauri build
# 产物：src-tauri/target/release/bundle/nsis/CommBridge_<version>_x64-setup.exe
```

- 需要网络下载 NSIS 工具链（首次构建）。
- `tauri.conf.json` 的 `bundle.windows.webviewInstallMode` 默认
  `downloadBootstrapper`：目标机缺少 WebView2 时由安装包联网引导安装。
- 目标机完全离线时，把安装模式改为 `offlineInstaller` 会显著增大安装包。

### 图标

图标为深色圆角磁贴上的悬索桥：钢白色桥面与桥塔、品牌蓝渐变主缆
（`#57D6FF → #4A9EFF → #7C86FF`），对应“在串口与网络之间搭桥”的产品定位，
小尺寸下靠“桥面 + 双塔 + 主缆”的剪影保持可辨认。

唯一源文件是 `src-tauri/icons/source/commbridge-icon.svg`；`src-tauri/icons/` 下的
PNG / ICO / ICNS / Windows Store `Square*Logo.png` 全部由 Tauri CLI 从它栅格化生成，
**不要手改产物**。

```bash
npm run icons        # 重新生成全套图标（并清理桌面端用不到的 android/ios 产物）
npm run icons:check  # 校验 PNG 尺寸 / RGBA / ICO 档位
```

改图细节（磁贴、主缆、吊索图层、桥塔 R24 圆角等）见 `tools/icon/README.md`；
`tools/icon/preview.html` 可在浏览器里按 16–256px 预览。`tauri.conf.json` 引用
32 / 128 / 128@2x / ico 四个文件。

图标资源需要重新构建应用后才会写进 exe / 安装包；`src-tauri/build.rs` 已对
`icons/icon.ico` 等文件声明 `cargo:rerun-if-changed`，增量构建即可重新嵌入，
不必 `cargo clean`。

## Linux

在目标发行版上构建（不支持跨平台交叉编译 WebView 依赖）。

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
npm ci
npm run tauri build
# AppImage：src-tauri/target/release/bundle/appimage/CommBridge_<version>_amd64.AppImage
# deb/rpm 也在 bundle/ 下
```

- AppImage 本身是单文件，可执行：`chmod +x CommBridge_*.AppImage && ./CommBridge_*.AppImage`。
- 依赖系统 WebKitGTK/GTK；AppImage 已打包多数运行时库，仍建议在目标发行版验证。
- 应用写配置/历史到 AppImage 挂载目录通常只读，会退化为纯内存并提示；
  若需要持久化，把 AppImage 解包或使用安装包形式，或后续支持 XDG 配置目录。

## macOS

在 macOS 上构建。

```bash
brew install node rust
npm ci
# icon.icns 已随仓库提供；若改动图标，用上文命令重新生成
npm run tauri build
# .app：src-tauri/target/release/bundle/macos/CommBridge.app
# dmg：src-tauri/target/release/bundle/dmg/CommBridge_<version>_aarch64.dmg
```

- `.app` 是目录形式，严格单文件较难，接受 DMG 分发（需求允许）。
- 未签名应用首次打开需在“系统设置 → 隐私与安全性”中允许。
- 发布外部分发建议配置 Apple Developer 签名与公证（`bundle.macOS.signingIdentity`）。
- 数据文件位于 `.app/Contents/MacOS/` 同级时可能只读，会退化为内存；后续可改为
  `~/Library/Application Support` 方案。

## 测试与 CI 建议

```powershell
# 每次提交
cargo test --manifest-path src-tauri/Cargo.toml
npm run build

# 发布前
npm run tauri build -- --no-bundle
# 冒烟：启动 exe，确认窗口创建、WebView profile、配置/历史文件生成
```

- 打包产物不提交 git（`src-tauri/target/`、`dist/` 已忽略）。
- 三平台分别构建，不能只在一个平台验证；Windows 为当前主验证平台。
- 若构建报 WebView2 profile 错误，见 README「WebView2 数据目录」。
