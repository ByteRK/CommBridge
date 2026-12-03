<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { DisplayBlock } from '../display/displayBuffer';
import type { ChannelState } from '../types/ipc';
import { formatTimeHms } from '../utils/format';

const props = defineProps<{
  blocks: DisplayBlock[];
  hasOverflow: boolean;
  state: ChannelState;
  /** 数据区字号（px），用于行高估算与虚拟滚动范围计算。 */
  fontSizePx: number;
}>();

const emit = defineEmits<{
  (event: 'clear'): void;
  (event: 'dismiss-overflow'): void;
}>();

// 行高估算必须与样式一致：数据区 line-height 1.45，行前缀 11px/1.4。
const DATA_LINE_HEIGHT_FACTOR = 1.45;
const PREFIX_LINE_HEIGHT_PX = 11 * 1.4;
/** data margin-top(1) + block padding(2+3) + border-bottom(1)。 */
const BLOCK_EXTRA_HEIGHT_PX = 1 + 2 + 3 + 1;
const OVERSCAN_LINES = 10;

interface VirtualRow {
  block: DisplayBlock;
  top: number;
  height: number;
}

const listRef = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewportHeight = ref(0);
const following = ref(true);
let lastFirstSeq: number | undefined;
let resizeObserver: ResizeObserver | null = null;

/** 累计前缀和：每块高度 = 前缀行 + N 行数据 × 行高 + 固定内边距。 */
const layout = computed(() => {
  const textLineHeight = props.fontSizePx * DATA_LINE_HEIGHT_FACTOR;
  const rows: VirtualRow[] = [];
  let top = 0;
  for (const block of props.blocks) {
    const lineCount = Math.max(1, block.text.split('\n').length);
    const height = PREFIX_LINE_HEIGHT_PX + BLOCK_EXTRA_HEIGHT_PX + lineCount * textLineHeight;
    rows.push({ block, top, height });
    top += height;
  }
  return { rows, totalHeight: top, textLineHeight };
});

const visibleRows = computed<VirtualRow[]>(() => {
  const { rows, textLineHeight } = layout.value;
  if (rows.length === 0) {
    return [];
  }
  const overscan = textLineHeight * OVERSCAN_LINES;
  const viewTop = scrollTop.value - overscan;
  const viewBottom = scrollTop.value + viewportHeight.value + overscan;
  // 列表头部在滚动容器外，因此首块偏移为 0，直接按累计偏移二分/线性定位。
  let start = 0;
  while (start < rows.length) {
    const row = rows[start];
    if (!row || row.top + row.height >= viewTop) {
      break;
    }
    start += 1;
  }
  const visible: VirtualRow[] = [];
  for (let index = start; index < rows.length; index += 1) {
    const row = rows[index];
    if (!row || row.top > viewBottom) {
      break;
    }
    visible.push(row);
  }
  return visible;
});

const followPaused = computed(() => !following.value && props.blocks.length > 0);

function scrollToBottom(): void {
  const element = listRef.value;
  if (!element) {
    return;
  }
  element.scrollTop = element.scrollHeight;
  scrollTop.value = element.scrollTop;
  following.value = true;
}

function handleScroll(): void {
  const element = listRef.value;
  if (!element) {
    return;
  }
  scrollTop.value = element.scrollTop;
  following.value = element.scrollHeight - element.scrollTop - element.clientHeight < 32;
}

function resumeFollow(): void {
  following.value = true;
  void nextTick(() => scrollToBottom());
}

// 数据更新：普通追加时沿用跟随状态；清空/丢弃最旧块/重置后强制回到底部。
watch(
  () => props.blocks,
  async (list) => {
    const firstSeq = list[0]?.seq;
    const frontChanged = list.length > 0 && lastFirstSeq !== undefined && firstSeq !== lastFirstSeq;
    if (list.length === 0) {
      lastFirstSeq = undefined;
      following.value = true;
      scrollTop.value = 0;
      const element = listRef.value;
      if (element) {
        element.scrollTop = 0;
      }
      return;
    }
    lastFirstSeq = firstSeq;
    if (frontChanged) {
      following.value = true;
    }
    if (!following.value) {
      return;
    }
    await nextTick();
    scrollToBottom();
  },
  { flush: 'post' },
);

// 字号切换：行高与累计偏移重算；跟随状态下保持贴底。
watch(
  () => props.fontSizePx,
  async () => {
    if (!following.value) {
      return;
    }
    await nextTick();
    scrollToBottom();
  },
);

onMounted(() => {
  const element = listRef.value;
  if (!element) {
    return;
  }
  viewportHeight.value = element.clientHeight;
  scrollTop.value = element.scrollTop;
  resizeObserver = new ResizeObserver(() => {
    const target = listRef.value;
    if (!target) {
      return;
    }
    viewportHeight.value = target.clientHeight;
    if (following.value) {
      scrollToBottom();
    }
  });
  resizeObserver.observe(element);
});

onUnmounted(() => {
  resizeObserver?.disconnect();
  resizeObserver = null;
});

function directionLabel(index: number): string {
  if (index === 1) {
    return 'TX';
  }
  if (index === 2) {
    return 'SYS';
  }
  return 'RX';
}

function roleLabel(index: number): string {
  return index === 1 ? 'FORWARD' : 'PRIMARY';
}

function blockClass(block: DisplayBlock): Record<string, boolean> {
  return {
    'dir-tx': block.directionIndex === 1,
    'dir-sys': block.directionIndex === 2,
    'role-forward': block.roleIndex === 1,
  };
}
</script>

<template>
  <section class="receive-panel">
    <div class="panel-head receive-head">
      <h3>接收 / 发送回显 <span class="count">{{ blocks.length }} 段</span></h3>
      <span class="head-actions">
        <button
          v-if="followPaused"
          class="ghost small follow-btn"
          title="回到底部并恢复自动跟随"
          aria-label="回到底部并恢复自动跟随"
          @click="resumeFollow"
        >
          回到底部 ↓
        </button>
        <button class="ghost small" aria-label="清空接收窗口" @click="emit('clear')">清空</button>
      </span>
    </div>

    <div v-if="hasOverflow" class="warning-bar">
      <span>缓冲区已达上限，已丢弃最旧数据</span>
      <button class="ghost small" aria-label="关闭缓冲区警告" @click="emit('dismiss-overflow')">
        关闭
      </button>
    </div>

    <div ref="listRef" class="receive-list" @scroll="handleScroll">
      <div v-if="blocks.length === 0" class="empty">
        <template v-if="state === 'open'">等待数据…</template>
        <template v-else-if="state === 'opening'">正在连接…</template>
        <template v-else>通道未打开。打开通道后，接收数据与发送回显会显示在这里。</template>
      </div>
      <div v-else class="virtual-body" :style="{ height: `${layout.totalHeight}px` }">
        <div
          v-for="row in visibleRows"
          :key="row.block.seq"
          class="block"
          :class="blockClass(row.block)"
          :style="{ top: `${row.top}px` }"
        >
          <div class="block-prefix">
            <span class="timestamp">{{ formatTimeHms(row.block.receivedAtMs) }}</span>
            <span class="direction">{{ directionLabel(row.block.directionIndex) }}</span>
            <span class="role">{{ roleLabel(row.block.roleIndex) }}</span>
            <span v-if="row.block.connectionId > 0" class="conn">
              conn #{{ row.block.connectionId }}
            </span>
          </div>
          <pre class="block-data">{{ row.block.text }}</pre>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.receive-panel {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.receive-head {
  padding: 4px var(--space-2);
  border-bottom: 1px solid var(--color-border);
}

.head-actions {
  display: inline-flex;
  gap: var(--space-1);
}

.follow-btn {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.warning-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: 2px var(--space-2);
  border-bottom: 1px solid var(--color-border);
  background: rgba(255, 183, 77, 0.08);
  color: var(--color-warning);
  font-size: 12px;
}

.receive-list {
  flex: 1;
  min-height: 0;
  overflow: auto;
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  line-height: 1.45;
  /* 界面其余文字不可选中，但收发数据区需要支持框选与复制。 */
  cursor: text;
  user-select: text;
  -webkit-user-select: text;
}

.empty {
  padding: var(--space-3);
  color: var(--color-text-muted);
}

/* 虚拟滚动：总高度由 spacer 撑起，仅渲染可视区 + overscan 的行。 */
.virtual-body {
  position: relative;
  min-width: 100%;
}

.block {
  position: absolute;
  left: 0;
  width: max-content;
  min-width: 100%;
  padding: 2px var(--space-2) 3px;
  border-bottom: 1px solid rgba(140, 140, 140, 0.16);
  box-shadow: inset 2px 0 0 transparent;
}

.block.dir-tx {
  background: var(--color-tx-row);
  box-shadow: inset 2px 0 0 var(--color-accent-weak);
}

.block.dir-sys {
  background: rgba(255, 183, 77, 0.05);
  box-shadow: inset 2px 0 0 var(--color-warning);
}

.block-prefix {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-size: 11px;
  line-height: 1.4;
}

.timestamp {
  color: var(--color-timestamp);
}

.direction {
  color: var(--color-text-muted);
}

.block.dir-tx .direction {
  color: var(--color-tx);
  font-weight: 600;
}

.block.dir-sys .direction {
  color: var(--color-warning);
  font-weight: 600;
}

.role {
  padding: 0 4px;
  border: 1px solid var(--color-border);
  border-radius: 3px;
  color: var(--color-text-muted);
  font-size: 10px;
  line-height: 13px;
}

.block.role-forward .role {
  border-color: var(--color-warning);
  color: var(--color-warning);
}

.conn {
  color: var(--color-text-muted);
}

.block-data {
  margin: 1px 0 0;
  color: var(--color-text);
  white-space: pre;
  overflow: visible;
}

.block.dir-tx .block-data {
  color: var(--color-tx);
}
</style>
