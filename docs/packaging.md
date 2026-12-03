# 打包与分发

> 适用版本：v1.0.0。目标：Windows 免安装便携包、Linux AppImage、macOS `.app` 压缩包，全部由 GitHub Actions 在打 tag 时产出。

## 1. 版本号位置

一次版本升级要同步五处：

- `package.json` → `version`
- `package-lock.json` → 根 `version` 与 `packages[""].version`
- `src-tauri/Cargo.toml` → `[package] version`
- `src-tauri/tauri.conf.json` → `version`
- `src/constants.ts` → `APP_VERSION`

`src-tauri/Cargo.lock` 的 `commbridge` 版本由 cargo 在下次构建时自动更新。

## 2. 产物矩阵

| 平台 | 产物 | 形态 |
| --- | --- | --- |
| Windows x64 | `CommBridge_<version>_x64-setup.exe` | NSIS 安装包（可选 WebView2 引导） |
| Windows x64 | `CommBridge_<version>_x64-portable.zip` | 免安装：`CommBridge.exe` + 说明 |
| Linux x64 | `CommBridge_<version>_amd64.AppImage` | 单文件，`chmod +x` 即用 |
| Linux x64 | `CommBridge_<version>_amd64.deb` | 发行版包管理器 |
| macOS arm64 / x64 | `CommBridge_<version>_<arch>.app.zip` | `.app` 目录压缩，解压即用 |
| macOS arm64 / x64 | `CommBridge_<version>_<arch>.dmg` | 拖拽安装 |

体积预期：Windows 便携 exe 约 9–12 MB；AppImage 约 70–90 MB（内含 WebKit 运行时）；`.app` 约 10–15 MB。

## 3. Windows

环境：Windows 10/11、Rust stable MSVC、Visual Studio C++ Build Tools、Node.js 22+、WebView2 Runtime。

```powershell
npm install
npm run tauri build            # 安装包 + 便携 exe
npm run tauri build -- --no-bundle   # 只出便携 exe
```

- 便携 exe 位于 `src-tauri/target/release/CommBridge.exe`，单文件即用，**依赖系统 WebView2**。
- 首次运行在 exe 同级创建 `data/`：`webview-profile/`、`commbridge.config.json`、`logs/`；目录不可写时退化为内存。
- 不要把应用放在 `Program Files` 等只读目录。
- NSIS 安装包默认 `downloadBootstrapper`：目标机缺 WebView2 时联网引导安装；完全离线可改 `offlineInstaller`（体积显著增大）。

## 4. Linux

在目标发行版上构建（WebView 依赖不可交叉编译）：

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
npm ci
npm run tauri build
# AppImage / deb 在 src-tauri/target/release/bundle/ 下
```

- AppImage 自带多数运行时库，仍建议在目标发行版验证。
- AppImage 挂载目录只读，配置会退化为内存；需要持久化时用 deb 或解包运行。

## 5. macOS

```bash
brew install node rust
npm ci
npm run tauri build
# .app: src-tauri/target/release/bundle/macos/CommBridge.app
# dmg : src-tauri/target/release/bundle/dmg/
```

- `.app` 是目录，CI 里用 `ditto -c -k --keepParent` 压成 zip 上传。
- arm64 与 x64 分别在 `macos-14` / `macos-13` runner 上构建。

## 6. 签名与公证（当前未做，属于已知风险）

| 平台 | 现状 | 用户影响 | 后续 |
| --- | --- | --- | --- |
| Windows | 未做 Authenticode 签名 | SmartScreen 首次运行提示「未知发布者」 | 购买代码签名证书后配置 `bundle.windows.certificateThumbprint` |
| macOS | 未做 Developer ID 签名与公证 | Gatekeeper 拦截，需右键「打开」或在隐私设置中放行 | 配置 `bundle.macOS.signingIdentity` + `notarytool` |

**风险说明**：未签名的产物在企业环境可能被终端防护直接拦截，也无法做静默安装。v1.0.0 以「可下载、可运行、需手动放行」为交付标准，签名与公证列入后续计划。

## 7. GitHub Actions

`.github/workflows/release.yml`：

- 触发：推送 `v*` tag，或手动 `workflow_dispatch`。
- 矩阵：`windows-latest`（NSIS + portable zip）、`ubuntu-22.04`（AppImage + deb）、`macos-13` ×2（arm64/x64 交叉编译，`.app.zip` + dmg）。
- 手动触发有两个开关：`platforms`（all / windows / linux / macos，只跑需要的平台）；仓库变量 `MACOS_RUNNER`（例如设为 `self-hosted`，macOS 作业就改到自托管机器，**不用改 workflow**）。
- 步骤：安装 Node/Rust 与 Linux 依赖 → `npm ci` → `npm run tauri build` → 收集产物 → `softprops/action-gh-release` 上传。
- Windows 额外打包 portable zip，macOS 额外打包 `.app.zip`。
- 手动触发时若 ref 不是 tag，只保留 Actions artifact，不发布 Release。

**已知限制（已实测）**：本仓库账号无法使用 GitHub 托管的 macOS runner。`macos-14` 直接报 `configuration 'macos-14-arm64-us-default' is not supported`；改用 `macos-13`、`macos-15`、`macos-latest` 后作业均无限期排队，而同一矩阵里的 Windows/Linux 作业在同一分钟内启动并成功。要产出 macOS 产物，需要二选一：① 为账号开通 macOS runner 额度（私有仓库按分钟计费，public 仓库免费但受账号策略限制）；② 添加一台 macOS 自托管 runner，把矩阵里的 `runs-on` 改为 `[self-hosted, macos]`。workflow 本身不需要改，arm64 已用 `--target aarch64-apple-darwin` 交叉编译覆盖，不依赖 Apple 硬件。

## 8. 图标

图标为深色圆角磁贴上的悬索桥：钢白色桥面与桥塔、品牌蓝渐变主缆（`#57D6FF → #4A9EFF → #7C86FF`）。

唯一源文件是 `src-tauri/icons/source/commbridge-icon.svg`；`src-tauri/icons/` 下的 PNG / ICO / ICNS 由 Tauri CLI 栅格化生成，**不要手改产物**。

```bash
npm run icons        # 重新生成全套图标
npm run icons:check  # 校验 PNG 尺寸 / RGBA / ICO 档位
```

细节见 [tools/icon/README.md](../tools/icon/README.md)。
