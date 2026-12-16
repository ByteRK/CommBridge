<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import type { DisplayBlock } from '../display/displayBuffer';
import {
  FRAME_FLAG_RX_FORWARDED,
  FRAME_FLAG_RX_FORWARD_SERVER,
} from '../display/binaryFrame';
import type { ChannelState, ConnectionInfo } from '../types/ipc';
import { formatTimestamp } from '../utils/format';

const props = defineProps<{
  blocks: DisplayBlock[];
  hasOverflow: boolean;
  state: ChannelState;
  /** 数据区字号（px），用于行高估算与虚拟滚动范围计算。 */
  fontSizePx: number;
  /** 主通道的一对多连接列表，用于把 conn #N 翻译成对端地址。 */
  connections: ConnectionInfo[];
  /** 转发通道的连接列表；转发块同样按 roleIndex 取对应标签。 */
  forwardConnections: ConnectionInfo[];
  /** 转发源（主通道）名称：串口 / TCP 客户端。 */
  forwardSourceLabel: string;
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
/** 数据块左右内边距合计（var(--space-2) × 2）。 */
const BLOCK_HORIZONTAL_PADDING_PX = 16;
const OVERSCAN_LINES = 10;

interface VirtualRow {
  block: DisplayBlock;
  top: number;
  height: number;
}

const listRef = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewportHeight = ref(0);
const viewportWidth = ref(0);
/** 等宽字体一个字符的宽度（px），用于估算自动换行后的行数。 */
const charWidth = ref(8);
/** 中日韩宽字符相对半个 ASCII 字符的列数（通常约 1.7）。 */
const wideCharColumns = ref(1.7);
const following = ref(true);
let resizeObserver: ResizeObserver | null = null;
/** 最近一次用户滚动类交互的时间，用于让位给浏览器随后派发的 scroll 事件。 */
let lastUserInteractionAt = 0;

function noteUserInteraction(): void {
  lastUserInteractionAt = performance.now();
}

interface LineMeasure {
  textLength: number;
  maxColumns: number;
  fontSize: number;
  wideColumns: number;
  lines: number;
}
const lineMeasureCache = new WeakMap<DisplayBlock, LineMeasure>();

function isWideCodePoint(codePoint: number): boolean {
  return (
    (codePoint >= 0x1100 && codePoint <= 0x115f) ||
    (codePoint >= 0x2e80 && codePoint <= 0xa4cf) ||
    (codePoint >= 0xac00 && codePoint <= 0xd7a3) ||
    (codePoint >= 0xf900 && codePoint <= 0xfaff) ||
    (codePoint >= 0xfe30 && codePoint <= 0xfe4f) ||
    (codePoint >= 0xff00 && codePoint <= 0xff60) ||
    (codePoint >= 0xffe0 && codePoint <= 0xffe6) ||
    (codePoint >= 0x1f300 && codePoint <= 0x1faff) ||
    (codePoint >= 0x20000 && codePoint <= 0x3fffd)
  );
}

/** 自动换行后的视觉行数估算（与 word-break: break-all 的换行一致）。 */
function wrappedLineCount(block: DisplayBlock, maxColumns: number): number {
  const cached = lineMeasureCache.get(block);
  if (
    cached &&
    cached.textLength === block.text.length &&
    cached.maxColumns === maxColumns &&
    cached.fontSize === props.fontSizePx &&
    cached.wideColumns === wideCharColumns.value
  ) {
    return cached.lines;
  }
  let lines = 0;
  for (const line of block.text.split('\n')) {
    let columns = 0;
    for (const character of line) {
      const codePoint = character.codePointAt(0) ?? 0;
      columns += isWideCodePoint(codePoint) ? wideCharColumns.value : 1;
    }
    lines += Math.max(1, Math.ceil(columns / maxColumns));
  }
  const measured = Math.max(1, lines);
  lineMeasureCache.set(block, {
    textLength: block.text.length,
    maxColumns,
    fontSize: props.fontSizePx,
    wideColumns: wideCharColumns.value,
    lines: measured,
  });
  return measured;
}

/** 当前宽度下一行可容纳的列数；用于换行行数与块高估算。 */
function maxColumnsForViewport(): number {
  const contentWidth = Math.max(1, viewportWidth.value - BLOCK_HORIZONTAL_PADDING_PX);
  return Math.max(1, Math.floor(contentWidth / Math.max(1, charWidth.value)));
}

/** 单块高度 = 前缀行 + 换行后的行数 × 行高 + 固定内边距。 */
function blockHeight(block: DisplayBlock, maxColumns: number, textLineHeight: number): number {
  return (
    PREFIX_LINE_HEIGHT_PX +
    BLOCK_EXTRA_HEIGHT_PX +
    wrappedLineCount(block, maxColumns) * textLineHeight
  );
}

/** 累计前缀和：每块高度由 blockHeight 计算。 */
const layout = computed(() => {
  const textLineHeight = props.fontSizePx * DATA_LINE_HEIGHT_FACTOR;
  const maxColumns = maxColumnsForViewport();
  const rows: VirtualRow[] = [];
  let top = 0;
  for (const block of props.blocks) {
    const height = blockHeight(block, maxColumns, textLineHeight);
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

/** 上一帧列表中被丢弃的前缀总高度：丢弃最旧块时据此平移滚动位置，避免视口跳动。 */
function droppedPrefixHeight(previous: DisplayBlock[], firstSeq: number | undefined): number {
  if (firstSeq === undefined) {
    return 0;
  }
  const index = previous.findIndex((block) => block.seq === firstSeq);
  const removedCount = index < 0 ? previous.length : index;
  if (removedCount === 0) {
    return 0;
  }
  const textLineHeight = props.fontSizePx * DATA_LINE_HEIGHT_FACTOR;
  const maxColumns = maxColumnsForViewport();
  let height = 0;
  for (let i = 0; i < removedCount; i += 1) {
    const block = previous[i];
    if (block) {
      height += blockHeight(block, maxColumns, textLineHeight);
    }
  }
  return height;
}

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

/** 滚轮向上：先于下一次数据刷新暂停跟随，避免 30ms 自动滚动把用户刚滚出的位置抢回底部。 */
function handleWheel(event: WheelEvent): void {
  noteUserInteraction();
  const element = listRef.value;
  // 内容不足一屏时滚轮不会改变位置，不应因此关闭自动跟随。
  if (!element || event.deltaY >= 0 || element.scrollHeight - element.clientHeight < 8) {
    return;
  }
  following.value = false;
}

/** 点按/拖动滚动条（内容宽度之外的区域）同样视为手动查看历史。 */
function handlePointerDown(event: PointerEvent): void {
  noteUserInteraction();
  const element = listRef.value;
  if (!element || element.scrollHeight - element.clientHeight < 8) {
    return;
  }
  if (event.clientX - element.getBoundingClientRect().left >= element.clientWidth) {
    following.value = false;
  }
}

/** 键盘滚动（PageUp/Home/方向键等）也属于用户查看历史。 */
function handleKeydown(event: KeyboardEvent): void {
  if (
    event.key === 'PageUp' ||
    event.key === 'PageDown' ||
    event.key === 'Home' ||
    event.key === 'End' ||
    event.key.startsWith('Arrow')
  ) {
    noteUserInteraction();
  }
}

/** 选区是否落在接收数据区内。 */
function hasSelectionInsideList(): boolean {
  const element = listRef.value;
  const selection = document.getSelection();
  if (!element || !selection || selection.isCollapsed || selection.rangeCount === 0) {
    return false;
  }
  return element.contains(selection.getRangeAt(0).commonAncestorContainer);
}

// 选中文本准备复制时同样暂停自动滚动，否则新数据会把选区挤走。
function handleSelectionChange(): void {
  if (following.value && hasSelectionInsideList()) {
    following.value = false;
  }
}

function resumeFollow(): void {
  following.value = true;
  void nextTick(() => scrollToBottom());
}

// 数据更新：跟随状态下始终贴底；用户已暂停时保持当前视口。
// 缓冲区丢弃最旧块会改变首块 seq，此时按被移除内容的高度平移滚动位置，
// 既不强行回到底部，也不让正在查看的内容向上移动。
watch(
  () => props.blocks,
  (list, previous) => {
    const element = listRef.value;
    if (list.length === 0) {
      following.value = true;
      scrollTop.value = 0;
      if (element) {
        element.scrollTop = 0;
      }
      return;
    }
    const frontChanged = previous.length > 0 && previous[0]?.seq !== list[0]?.seq;
    if (!following.value) {
      if (!frontChanged || !element) {
        return;
      }
      const droppedHeight = droppedPrefixHeight(previous, list[0]?.seq);
      if (droppedHeight <= 0) {
        return;
      }
      const target = Math.max(0, scrollTop.value - droppedHeight);
      element.scrollTop = target;
      scrollTop.value = element.scrollTop;
      return;
    }
    // 用户刚操作滚动（触摸拖动/滚动条拖动/键盘）时，先让浏览器派发 scroll 事件，
    // 由 handleScroll 决定是否继续跟随；避免 30ms 刷新抢在 scroll 事件前拉回底部。
    if (performance.now() - lastUserInteractionAt < 120) {
      return;
    }
    scrollToBottom();
  },
  { flush: 'post' },
);

/** 量取容器宽度与等宽字符宽度，供自动换行后的虚拟高度估算使用。 */
function measureMetrics(): void {
  const element = listRef.value;
  if (!element) {
    return;
  }
  viewportWidth.value = element.clientWidth;
  const styles = getComputedStyle(element);
  const canvas = document.createElement('canvas');
  const context = canvas.getContext('2d');
  if (!context) {
    return;
  }
  context.font = `${styles.fontSize} ${styles.fontFamily}`;
  const width = context.measureText('0000000000').width / 10;
  if (Number.isFinite(width) && width > 0) {
    charWidth.value = width;
    const wideWidth = context.measureText('中'.repeat(10)).width / 10;
    if (Number.isFinite(wideWidth) && wideWidth > width) {
      wideCharColumns.value = wideWidth / width;
    }
  }
}

// 字号切换：行高与累计偏移重算；跟随状态下保持贴底。
watch(
  () => props.fontSizePx,
  async () => {
    await nextTick();
    measureMetrics();
    if (!following.value) {
      return;
    }
    scrollToBottom();
  },
);

onMounted(() => {
  document.addEventListener('selectionchange', handleSelectionChange);
  const element = listRef.value;
  if (!element) {
    return;
  }
  measureMetrics();
  viewportHeight.value = element.clientHeight;
  scrollTop.value = element.scrollTop;
  resizeObserver = new ResizeObserver(() => {
    const target = listRef.value;
    if (!target) {
      return;
    }
    measureMetrics();
    viewportHeight.value = target.clientHeight;
    if (following.value) {
      scrollToBottom();
    }
  });
  resizeObserver.observe(element);
});

onUnmounted(() => {
  document.removeEventListener('selectionchange', handleSelectionChange);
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

/** roleIndex + connectionId → 对端标识（如 127.0.0.1:14387），一对多模式下才有。 */
const peerLabels = computed(() => {
  const labels = new Map<string, string>();
  for (const connection of props.connections) {
    labels.set(`0:${connection.id}`, connection.label);
  }
  for (const connection of props.forwardConnections) {
    labels.set(`1:${connection.id}`, connection.label);
  }
  return labels;
});

function peerLabel(block: DisplayBlock): string {
  return peerLabels.value.get(`${block.roleIndex}:${block.connectionId}`) ?? '';
}

/** 转发服务端每客户端 RX 的去向：写入转发源 / 仅显示；其他数据不标注。 */
function forwardState(block: DisplayBlock): 'forwarded' | 'only-display' | null {
  if (block.directionIndex !== 0) {
    return null;
  }
  if ((block.flags & FRAME_FLAG_RX_FORWARD_SERVER) === 0) {
    return null;
  }
  return (block.flags & FRAME_FLAG_RX_FORWARDED) !== 0 ? 'forwarded' : 'only-display';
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
          class="ghost small follow-btn has-icon"
          aria-label="回到底部并恢复自动跟随"
          @click="resumeFollow"
        >
          <span class="icon icon-down-to-line" aria-hidden="true" />
          回到底部
        </button>
        <button class="ghost small has-icon" aria-label="清空接收窗口" @click="emit('clear')">
          <span class="icon icon-eraser" aria-hidden="true" />
          清空
        </button>
      </span>
    </div>

    <div v-if="hasOverflow" class="warning-bar">
      <span>缓冲区已达上限，已丢弃最旧数据</span>
      <button class="ghost small" aria-label="关闭缓冲区警告" @click="emit('dismiss-overflow')">
        关闭
      </button>
    </div>

    <div
      ref="listRef"
      class="receive-list"
      @scroll="handleScroll"
      @wheel.passive="handleWheel"
      @pointerdown="handlePointerDown"
      @touchstart.passive="noteUserInteraction"
      @keydown="handleKeydown"
    >
      <div v-if="blocks.length === 0" class="empty">
        <template v-if="state === 'open'">等待数据…</template>
        <template v-else-if="state === 'opening'">正在连接…</template>
        <template v-else-if="state === 'reconnecting'">连接已断开，正在重连…</template>
        <template v-else>通道未打开</template>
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
            <span class="timestamp">{{ formatTimestamp(row.block.receivedAtMs) }}</span>
            <span class="direction">{{ directionLabel(row.block.directionIndex) }}</span>
            <span class="role">{{ roleLabel(row.block.roleIndex) }}</span>
            <span v-if="row.block.connectionId > 0" class="conn">
              conn #{{ row.block.connectionId }}
              <span v-if="peerLabel(row.block)" class="conn-peer">{{ peerLabel(row.block) }}</span>
            </span>
            <span
              v-if="forwardState(row.block) === 'forwarded'"
              class="forward-state is-forwarded"
              :v-tip="`该设备的数据已写入${forwardSourceLabel}`"
            >
              → {{ forwardSourceLabel }}
            </span>
            <span
              v-else-if="forwardState(row.block) === 'only-display'"
              class="forward-state is-only-display"
              :v-tip="`该设备未开启 RX：数据只显示，未写入${forwardSourceLabel}`"
            >
              仅显示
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
  background: var(--color-warning-soft);
  color: var(--color-warning);
  font-size: var(--font-size-caption);
}

.receive-list {
  flex: 1;
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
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
  width: 100%;
}

.block {
  position: absolute;
  right: 0;
  left: 0;
  width: auto;
  min-width: 0;
  padding: 2px var(--space-2) 3px;
  border-bottom: 1px solid var(--color-hairline);
  box-shadow: inset 2px 0 0 transparent;
}

.block.dir-tx {
  background: var(--color-tx-row);
  box-shadow: inset 2px 0 0 var(--color-accent-weak);
}

.block.dir-sys {
  background: var(--color-warning-faint);
  box-shadow: inset 2px 0 0 var(--color-warning);
}

.block-prefix {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: var(--space-2);
  overflow: hidden;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 1.4;
  white-space: nowrap;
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
  border-radius: var(--radius-xs);
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
  line-height: 13px;
}

.block.role-forward .role {
  border-color: var(--color-warning);
  color: var(--color-warning);
}

.conn {
  color: var(--color-text-muted);
}

/* 一对多模式下的对端地址：等宽字体，紧跟在 conn #N 之后。 */
.conn-peer {
  margin-left: 6px;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  opacity: 0.85;
}

/* 转发服务端 RX 标注：默认态弱化“已写入”，异常态强调“仅显示”。 */
.forward-state {
  padding: 0 4px;
  border: 1px solid currentColor;
  border-radius: var(--radius-xs);
  font-size: var(--font-size-2xs);
  line-height: 13px;
  font-weight: 400;
  white-space: nowrap;
}

.forward-state.is-forwarded {
  color: var(--color-text-muted);
}

.forward-state.is-only-display {
  color: var(--color-warning);
  font-weight: 600;
}

.block-data {
  margin: 1px 0 0;
  color: var(--color-text);
  /* 与容器保持同一等宽字体，虚拟滚动的高度估算才能和实际换行一致。 */
  font-family: inherit;
  font-size: inherit;
  line-height: inherit;
  /* 禁止横向滚动：过长内容按字符自动换行，虚拟高度按行数估算。 */
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  word-break: break-all;
}

.block.dir-tx .block-data {
  color: var(--color-tx);
}
</style>
