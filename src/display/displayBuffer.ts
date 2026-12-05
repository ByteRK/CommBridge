// 高频显示数据不放进 Vue 深层响应式；这个类只做顺序追加、按 seq 丢弃和快照。
// 可选合并：把同一来源、短间隔内的接收块合成一段，避免大段内容被拆成多个前缀行。

import type { DisplayFormat } from '../types/ipc';

export interface DisplayBlock {
  seq: number;
  roleIndex: number;
  directionIndex: number;
  connectionId: number;
  /** 后端帧标志（`FRAME_FLAG_*`）：转发服务端 RX 是否真的写入串口。 */
  flags: number;
  receivedAtMs: number;
  /** 本块最后一个数据片段的时间，用于判断是否属于同一段接收。 */
  lastReceivedAtMs: number;
  /** 生成该块时使用的显示格式；格式切换后不跨格式合并。 */
  format: DisplayFormat;
  text: string;
}

export interface AppendOptions {
  /** 当前显示格式；HEX 片段合并时补空格。 */
  format?: DisplayFormat;
  /** 仅接收方向合并，避免把独立的发送回显拼在一起。 */
  merge?: boolean;
}

const MAX_DISPLAY_BLOCKS = 4000;
/** 相邻接收块间隔小于该值视为同一段数据。 */
const MERGE_GAP_MS = 500;
/** 合并后的文本上限，防止长时间连续流把单块撑得过大。 */
const MAX_MERGED_CHARS = 128 * 1024;

function joinText(left: string, right: string, format: DisplayFormat | undefined): string {
  if (right === '') {
    return left;
  }
  if (left === '') {
    return right;
  }
  // HEX 文本本身是按 16 字节一行排好的。合并时用换行接上，而不是用空格把
  // 两段拼到同一行——否则会在分块边界上出现一行 32 字节。
  return format === 'hex' ? `${left}\n${right}` : left + right;
}

export class DisplayBuffer {
  private blocks: DisplayBlock[] = [];

  append(block: DisplayBlock, options: AppendOptions = {}): void {
    if (options.merge) {
      const last = this.blocks[this.blocks.length - 1];
      if (
        last &&
        last.roleIndex === block.roleIndex &&
        last.directionIndex === block.directionIndex &&
        last.connectionId === block.connectionId &&
        last.flags === block.flags &&
        last.format === block.format &&
        block.receivedAtMs >= last.lastReceivedAtMs &&
        block.receivedAtMs - last.lastReceivedAtMs <= MERGE_GAP_MS &&
        last.text.length + block.text.length <= MAX_MERGED_CHARS
      ) {
        last.text = joinText(last.text, block.text, options.format);
        last.lastReceivedAtMs = block.receivedAtMs;
        return;
      }
    }
    this.blocks.push(block);
    if (this.blocks.length > MAX_DISPLAY_BLOCKS) {
      this.blocks.splice(0, this.blocks.length - MAX_DISPLAY_BLOCKS);
    }
  }

  dropBefore(seq: number): void {
    this.blocks = this.blocks.filter((block) => block.seq >= seq);
  }

  reset(): void {
    this.blocks = [];
  }

  snapshot(): DisplayBlock[] {
    return this.blocks.slice();
  }
}
