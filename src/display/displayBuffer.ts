// 高频显示数据不放进 Vue 深层响应式；这个类只做顺序追加、按 seq 丢弃和快照。

export interface DisplayBlock {
  seq: number;
  roleIndex: number;
  directionIndex: number;
  connectionId: number;
  receivedAtMs: number;
  text: string;
}

const MAX_DISPLAY_BLOCKS = 4000;

export class DisplayBuffer {
  private blocks: DisplayBlock[] = [];

  append(block: DisplayBlock): void {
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
