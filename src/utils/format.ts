// 展示层格式化与状态文案：状态统一“颜色 + 图标 + 文字”三重编码。

import type {
  ChannelState,
  ConnectionState,
  DisplayFormat,
  LineEnding,
} from '../types/ipc';

export function formatByteCount(value: number): string {
  const safe = Number.isFinite(value) && value > 0 ? value : 0;
  if (safe < 1024) {
    return `${Math.round(safe)} B`;
  }
  if (safe < 1024 * 1024) {
    return `${(safe / 1024).toFixed(1)} KiB`;
  }
  if (safe < 1024 * 1024 * 1024) {
    return `${(safe / (1024 * 1024)).toFixed(2)} MiB`;
  }
  return `${(safe / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

/** 收发回显行首时间戳：YYYY-MM-DD HH:mm:ss.SSS。 */
export function formatTimestamp(timestampMs: number): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
    return '---- --:--:--.---';
  }
  const date = new Date(timestampMs);
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  const ss = String(date.getSeconds()).padStart(2, '0');
  const ms = String(date.getMilliseconds()).padStart(3, '0');
  return `${year}-${month}-${day} ${hh}:${mm}:${ss}.${ms}`;
}

export function channelStateLabel(state: ChannelState): string {
  switch (state) {
    case 'open':
      return '已连接';
    case 'opening':
      return '连接中';
    case 'reconnecting':
      return '重连中';
    case 'error':
      return '错误';
    default:
      return '断开';
  }
}

export function channelStateIcon(state: ChannelState): string {
  switch (state) {
    case 'open':
      return '●';
    case 'opening':
      return '◌';
    case 'reconnecting':
      return '◌';
    case 'error':
      return '▲';
    default:
      return '○';
  }
}

export function connectionStateLabel(state: ConnectionState): string {
  return state === 'connected' ? '已连接' : '断开';
}

export function connectionStateIcon(state: ConnectionState): string {
  return state === 'connected' ? '●' : '○';
}

export function formatLabel(format: DisplayFormat): string {
  switch (format) {
    case 'utf8':
      return 'UTF-8';
    case 'hex':
      return 'HEX';
    default:
      return 'ASCII';
  }
}

export function lineEndingLabel(lineEnding: LineEnding): string {
  switch (lineEnding) {
    case 'cr':
      return 'CR';
    case 'lf':
      return 'LF';
    case 'crlf':
      return 'CRLF';
    default:
      return '无';
  }
}

/** 历史/列表摘要：压缩空白并截断，完整内容放 title。 */
export function summariseContent(content: string, maxLength = 72): string {
  const compact = content.replace(/\s+/g, ' ').trim();
  if (compact.length === 0) {
    return '（空内容）';
  }
  return compact.length <= maxLength ? compact : `${compact.slice(0, maxLength)}…`;
}
