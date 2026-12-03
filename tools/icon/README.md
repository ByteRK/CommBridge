# 图标生成

CommBridge 的应用图标只有一个矢量源文件：

```
src-tauri/icons/source/commbridge-icon.svg
```

`src-tauri/icons/` 下的 PNG / ICO / ICNS / Windows Store `Square*Logo.png` 全部由 Tauri CLI
从这份 SVG 栅格化生成，**不要手改产物**——下次执行生成命令会被覆盖。

## 修改流程

```bash
# 1. 编辑 src-tauri/icons/source/commbridge-icon.svg
# 2. 重新生成全套图标（会清掉桌面端用不到的 android/ios 图标树）
npm run icons

# 3. 校验产物：PNG 尺寸、RGBA、ICO 档位
npm run icons:check

# 4. 浏览器打开预览页，按 16–256px 检查小尺寸观感
#    tools/icon/preview.html
```

图标会被 Tauri 打进 exe 资源与安装包，**改完需要重新构建**（`npm run tauri build` 或重新
`dev`）才能在任务栏 / 开始菜单看到新图标。

`src-tauri/build.rs` 里对 `icons/icon.ico` 等文件声明了 `cargo:rerun-if-changed`，
所以改完图标后普通的增量构建就会重新嵌入资源，不必 `cargo clean`。如果资源管理器仍显示
旧图标，那是 Windows 的图标缓存，改名 / 复制一份或重启资源管理器即可刷新。

## 生成内容

| 文件 | 用途 |
| --- | --- |
| `32x32.png`、`64x64.png`、`128x128.png`、`128x128@2x.png`（256）、`icon.png`（512） | 通用 PNG，`tauri.conf.json` 引用前三档 |
| `icon.ico`（16/24/32/48/64/256） | Windows 可执行文件 / 安装包 |
| `icon.icns` | macOS 打包 |
| `Square*Logo.png`、`StoreLogo.png` | Windows Store / MSIX 预留 |

`tauri.conf.json` 的 `bundle.icon` 只列了 32 / 128 / 128@2x / ico 四个文件，其余
（icns、Square*）是跨平台打包时的标准产物，保留即可。

## 设计参数

改图时保持这些数值，整体风格才不会跑偏（坐标均基于 1024×1024 画布）：

- **磁贴**：`x=40, y=40, 944×944, rx=212`；深蓝渐变 `#2E3E52 → #1A2430 → #0B1015`，
  叠顶部高光与中心蓝色光晕（`#3F8BFF`，18% → 0）。
- **钢白部件**（桥面、桥塔）：`#FBFDFF → #DCE7F3 → #B4C6DA → #92A7BE`。
- **主缆**：36px 圆头描边，渐变 `#57D6FF → #4A9EFF → #7C86FF`，带 13px 蓝色投影；
  两端锚在桥面内（被桥面盖住），塔顶处是尖峰（saddle）。
- **吊索**：4 条，10px，`#DCECFF` @ 0.5，顶端伸进主缆中线以上；**必须画在主缆之前**，
  让主缆盖住接头。
- **桥塔**：上宽 68 / 下宽 80，顶部 **R24** 圆角，塔顶 `y=348`（高于主缆顶点，避免主缆
  尖角露在塔顶上方），塔底压进桥面。
- **桥面**：`x=164, y=688, 696×58, rx=29`，顶边有一道 4px 白色高光。
- **图层顺序**：吊索 → 主缆 → 桥塔 → 桥面。

## 为什么不用中间 PNG

早先的流程是「SVG → 无头浏览器截图 1024 PNG → `tauri icon` PNG」，多一步中间产物，
既容易和 SVG 不同步，也依赖本机浏览器。现在直接把 SVG 交给 `tauri icon`（Tauri CLI 内置
resvg 光栅化），一条命令可复现，Windows / macOS / Linux 行为一致。

`tauri icon` 默认还会生成 `android/`、`ios/` 图标树；CommBridge 目前只做桌面端，
`build-icons.mjs` 生成后会删掉这两个目录。
