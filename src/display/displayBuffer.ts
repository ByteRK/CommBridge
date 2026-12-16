// 高频显示数据不放进 Vue 深层响应式；这个类只做顺序追加、按 seq 丢弃和快照。
// 可选合并：把同一来源、短间隔内的接收块合成一段，避免大段内容被拆成多个前缀行。

import type { DisplayFormat } from '../types/ipc';

export interface DisplayBlock {
  seq: number;
  roleIndex: number;
  directionIndex: number;
  connectionId: number;
  /** 后端帧标志（`FRAME_FLAG_*`）：转发服务端 RX 是否真的写入主通道。 */
  flags: number;
  receivedAtMs: number;
  /** 本块最后一个数据片段的时间，用于判断是否属于同一段接收。 */
  lastReceivedAtMs: number;
  /** 生成该块时使用的显示格式；格式切换后不跨格式合并。 */
  format: DisplayFormat;
  /** 生成该块时 HEX 是否按 16 字节一行（即是否开启偏移）；换行方式不同的块不合并。 */
  hexWrapped: boolean;
  text: string;
}

export interface AppendOptions {
  /** 当前显示格式；HEX 片段合并时补空格。 */
  format?: DisplayFormat;
  /** 仅接收方向合并，避免把独立的发送回显拼在一起。 */
  merge?: boolean;
  /**
   * HEX 文本是否带行结构（开启偏移时是 16 字节一行）。
   * 未开启偏移时是一整段连续文本，合并要继续接在同一行里。
   */
  hexWrapped?: boolean;
}

const MAX_DISPLAY_BLOCKS = 4000;
/** 相邻接收块间隔小于该值视为同一段数据。 */
const MERGE_GAP_MS = 500;
/** 合并后的文本上限，防止长时间连续流把单块撑得过大。 */
const MAX_MERGED_CHARS = 128 * 1024;

function joinText(
  left: string,
  right: string,
  format: DisplayFormat | undefined,
  hexWrapped: boolean,
): string {
  if (right === '') {
    return left;
  }
  if (left === '') {
    return right;
  }
  if (format !== 'hex') {
    return left + right;
  }
  // 开了偏移的 HEX 文本是按 16 字节一行排好的：合并时换行接上，避免出现 32 字节一行。
  // 没开偏移时文本本身就是一整段，合并用空格续写，由渲染层按面板宽度折行。
  return hexWrapped ? `${left}\n${right}` : `${left} ${right}`;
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
        last.hexWrapped === block.hexWrapped &&
        block.receivedAtMs >= last.lastReceivedAtMs &&
        block.receivedAtMs - last.lastReceivedAtMs <= MERGE_GAP_MS &&
        last.text.length + block.text.length <= MAX_MERGED_CHARS
      ) {
        last.text = joinText(last.text, block.text, options.format, options.hexWrapped ?? true);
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
