#!/usr/bin/env node
/**
 * 从矢量源文件重新生成 CommBridge 的全套应用图标。
 *
 * 流程：
 *   src-tauri/icons/source/commbridge-icon.svg
 *     -> tauri icon（Tauri CLI 内置的 SVG 光栅化器）
 *     -> src-tauri/icons/ 下的 png / ico / icns / Square* / StoreLogo
 *
 * 说明：
 * - 只覆盖 src-tauri/icons/ 下的产物，不动源文件；
 * - tauri icon 还会生成移动端（android/ios）图标树，CommBridge 是桌面应用，
 *   这里生成后直接删掉，保持仓库干净。
 */
import { spawnSync } from 'node:child_process';
import { existsSync, rmSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const sourceSvg = resolve(projectRoot, 'src-tauri/icons/source/commbridge-icon.svg');
const outputDir = resolve(projectRoot, 'src-tauri/icons');
const tauriCli = resolve(projectRoot, 'node_modules/@tauri-apps/cli/tauri.js');

if (!existsSync(sourceSvg)) {
  console.error(`找不到图标源文件：${relative(projectRoot, sourceSvg)}`);
  process.exit(1);
}
if (!existsSync(tauriCli)) {
  console.error('找不到 @tauri-apps/cli，请先执行 npm ci。');
  process.exit(1);
}

console.log(`源文件：${relative(projectRoot, sourceSvg)}`);
console.log(`输出到：${relative(projectRoot, outputDir)}`);

const result = spawnSync(process.execPath, [tauriCli, 'icon', sourceSvg, '--output', outputDir], {
  cwd: projectRoot,
  stdio: 'inherit',
});

if (result.status !== 0) {
  console.error('tauri icon 执行失败，图标未更新。');
  process.exit(result.status ?? 1);
}

// 桌面端用不到移动端图标树。
for (const dir of ['android', 'ios']) {
  rmSync(join(outputDir, dir), { recursive: true, force: true });
}

console.log('图标已重新生成；可用 npm run icons:check 校验产物。');
console.log('提示：exe / 安装包图标在下次构建时生效（build.rs 已监听 icon.ico，增量构建即可）。');
