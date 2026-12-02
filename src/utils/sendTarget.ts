// 发送目标（SendTarget）与 select 选项字符串之间的转换及展示文案。

import type { ConnectionInfo, SendTarget } from '../types/ipc';

const CONNECTION_PREFIX = 'connection:';

export function sendTargetKey(target: SendTarget): string {
  if (target === 'active') {
    return 'active';
  }
  if (target === 'broadcast') {
    return 'broadcast';
  }
  return `${CONNECTION_PREFIX}${target.connection}`;
}

export function sendTargetFromKey(key: string): SendTarget {
  if (key === 'active' || key === 'broadcast') {
    return key;
  }
  if (key.startsWith(CONNECTION_PREFIX)) {
    const id = Number(key.slice(CONNECTION_PREFIX.length));
    if (Number.isInteger(id) && id >= 0) {
      return { connection: id };
    }
  }
  return 'active';
}

/** 发送目标文案：当前连接 / 指定连接 label / 全部连接。 */
export function sendTargetLabel(target: SendTarget, connections: ConnectionInfo[]): string {
  if (target === 'active') {
    return '当前连接';
  }
  if (target === 'broadcast') {
    return '全部连接';
  }
  const found = connections.find((connection) => connection.id === target.connection);
  return found ? `指定连接 ${found.label}` : `指定连接 #${target.connection}`;
}
