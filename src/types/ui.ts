// 低频 UI 状态类型（不包含高频接收数据）。

import type { DisplayFormat, SendTarget } from './ipc';

/** 发送历史项：阶段 2 仅内存，阶段 4 再区分固定项持久化。 */
export interface SendHistoryItem {
  id: number;
  content: string;
  format: DisplayFormat;
  target: SendTarget;
  /** 发送当时的目标描述（通道 + 连接），历史里直接展示。 */
  targetLabel: string;
  sentAtMs: number;
  bytesWritten: number;
}
