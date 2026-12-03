#!/usr/bin/env node
/**
 * 校验 src-tauri/icons/ 下由 `npm run icons` 生成的图标是否齐全、尺寸正确。
 *
 * 只读文件头，不依赖第三方库：
 * - PNG：签名 + IHDR 宽高 + 颜色类型（要求 RGBA）
 * - ICO：ICONDIR + 每个 ICONDIRENTRY 的宽高
 * - ICNS：仅检查存在且非空（格式较复杂，交给打包时验证）
 */
import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const iconsDir = resolve(projectRoot, 'src-tauri/icons');

const expectedPngs = [
  ['32x32.png', 32],
  ['64x64.png', 64],
  ['128x128.png', 128],
  ['128x128@2x.png', 256],
  ['icon.png', 512],
  ['StoreLogo.png', 50],
  ['Square30x30Logo.png', 30],
  ['Square44x44Logo.png', 44],
  ['Square71x71Logo.png', 71],
  ['Square89x89Logo.png', 89],
  ['Square107x107Logo.png', 107],
  ['Square142x142Logo.png', 142],
  ['Square150x150Logo.png', 150],
  ['Square284x284Logo.png', 284],
  ['Square310x310Logo.png', 310],
];

const expectedIcoSizes = [16, 24, 32, 48, 64, 256];

let failures = 0;
const fail = (message) => {
  failures += 1;
  console.error(`✗ ${message}`);
};

function readPng(file) {
  const buf = readFileSync(file);
  const signatureOk =
    buf.length >= 33 &&
    buf.readUInt32BE(0) === 0x89504e47 &&
    buf.readUInt32BE(4) === 0x0d0a1a0a;
  if (!signatureOk) return null;
  return {
    width: buf.readUInt32BE(16),
    height: buf.readUInt32BE(20),
    colorType: buf[25], // 6 = RGBA
  };
}

function readIcoSizes(file) {
  const buf = readFileSync(file);
  if (buf.length < 6 || buf.readUInt16LE(0) !== 0 || buf.readUInt16LE(2) !== 1) return null;
  const count = buf.readUInt16LE(4);
  const sizes = [];
  for (let i = 0; i < count; i += 1) {
    const offset = 6 + i * 16;
    if (offset + 16 > buf.length) return null;
    const width = buf[offset] === 0 ? 256 : buf[offset];
    const height = buf[offset + 1] === 0 ? 256 : buf[offset + 1];
    sizes.push(width === height ? width : `${width}x${height}`);
  }
  return sizes;
}

console.log(`校验目录：${relative(projectRoot, iconsDir)}\n`);

for (const [name, edge] of expectedPngs) {
  const file = join(iconsDir, name);
  if (!existsSync(file)) {
    fail(`${name} 缺失`);
    continue;
  }
  const png = readPng(file);
  if (!png) {
    fail(`${name} 不是有效 PNG`);
    continue;
  }
  if (png.width !== png.height) {
    fail(`${name} 不是正方形（${png.width}x${png.height}）`);
    continue;
  }
  if (png.colorType !== 6) {
    fail(`${name} 不是 RGBA（colorType=${png.colorType}），透明角会丢失`);
    continue;
  }
  const ok = png.width === edge;
  console.log(`${ok ? '✓' : '!'} ${name.padEnd(22)} ${png.width}x${png.height} RGBA`);
  if (!ok) failures += 1;
}

const icoPath = join(iconsDir, 'icon.ico');
if (!existsSync(icoPath)) {
  fail('icon.ico 缺失');
} else {
  const sizes = readIcoSizes(icoPath);
  if (!sizes) {
    fail('icon.ico 格式无效');
  } else {
    const sorted = [...sizes].sort((a, b) => a - b);
    const matches =
      sorted.length === expectedIcoSizes.length &&
      sorted.every((size, index) => size === expectedIcoSizes[index]);
    console.log(`${matches ? '✓' : '!'} ${'icon.ico'.padEnd(22)} 档位 ${sorted.join(' / ')}`);
    if (!matches) {
      fail(`icon.ico 档位应为 ${expectedIcoSizes.join(' / ')}`);
    }
  }
}

const icnsPath = join(iconsDir, 'icon.icns');
if (!existsSync(icnsPath) || statSync(icnsPath).size === 0) {
  fail('icon.icns 缺失或为空');
} else {
  console.log(`✓ ${'icon.icns'.padEnd(22)} ${Math.round(statSync(icnsPath).size / 1024)} KB`);
}

console.log('');
if (failures > 0) {
  console.error(`共 ${failures} 项异常，请重新执行 npm run icons。`);
  process.exit(1);
}
console.log('图标产物完整。');
