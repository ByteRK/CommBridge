<script setup lang="ts">
import { nextTick, ref, watch } from 'vue';
import type { DisplayBlock } from '../display/displayBuffer';
import type { ChannelState } from '../types/ipc';
import { formatTimeHms } from '../utils/format';

const props = defineProps<{
  blocks: DisplayBlock[];
  hasOverflow: boolean;
  state: ChannelState;
}>();

const emit = defineEmits<{
  (event: 'clear'): void;
  (event: 'dismiss-overflow'): void;
}>();

const listRef = ref<HTMLElement | null>(null);
/** 用户手动向上滚动后暂停自动跟随；回到底部时恢复。 */
let stickToBottom = true;

function handleScroll(): void {
  const element = listRef.value;
  if (!element) {
    return;
  }
  stickToBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
}

watch(
  () => props.blocks.length,
  async (length) => {
    if (length === 0) {
      stickToBottom = true;
      return;
    }
    if (!stickToBottom) {
      return;
    }
    await nextTick();
    const element = listRef.value;
    if (element) {
      element.scrollTop = element.scrollHeight;
    }
  },
);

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
      <button class="ghost small" @click="emit('clear')">清空</button>
    </div>

    <div v-if="hasOverflow" class="warning-bar">
      <span>缓冲区已达上限，已丢弃最旧数据</span>
      <button class="ghost small" @click="emit('dismiss-overflow')">关闭</button>
    </div>

    <div ref="listRef" class="receive-list" @scroll="handleScroll">
      <div v-if="blocks.length === 0" class="empty">
        <template v-if="state === 'open'">等待数据…</template>
        <template v-else-if="state === 'opening'">正在连接…</template>
        <template v-else>通道未打开。打开通道后，接收数据与发送回显会显示在这里。</template>
      </div>
      <div v-for="block in blocks" :key="block.seq" class="block" :class="blockClass(block)">
        <div class="block-prefix">
          <span class="timestamp">{{ formatTimeHms(block.receivedAtMs) }}</span>
          <span class="direction">{{ directionLabel(block.directionIndex) }}</span>
          <span class="role">{{ roleLabel(block.roleIndex) }}</span>
          <span v-if="block.connectionId > 0" class="conn">conn #{{ block.connectionId }}</span>
        </div>
        <pre class="block-data">{{ block.text }}</pre>
      </div>
    </div>
  </section>
</template>

<style scoped>
.receive-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

.receive-head {
  padding: 4px var(--space-2);
  border-bottom: 1px solid var(--color-border);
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
}

.empty {
  padding: var(--space-3);
  color: var(--color-text-muted);
}

.block {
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
  overflow-x: auto;
}

.block.dir-tx .block-data {
  color: var(--color-tx);
}
</style>
