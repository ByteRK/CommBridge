<script setup lang="ts">
import type { SendHistoryItem } from '../types/ui';
import { formatLabel, formatTimeHms, summariseContent } from '../utils/format';

defineProps<{
  items: SendHistoryItem[];
}>();

const emit = defineEmits<{
  (event: 'fill', item: SendHistoryItem): void;
}>();

function fill(item: SendHistoryItem): void {
  emit('fill', item);
}

function itemTitle(item: SendHistoryItem): string {
  const meta = `${formatLabel(item.format)} · ${item.targetLabel} · ${formatTimeHms(item.sentAtMs)}`;
  return `${meta}\n\n${item.content}`;
}
</script>

<template>
  <section class="history-panel">
    <div class="panel-head">
      <h3>发送历史 <span class="count">{{ items.length }}</span></h3>
      <span class="hint">点击回填</span>
    </div>

    <p v-if="items.length === 0" class="muted empty">暂无发送记录</p>
    <ul v-else class="history-items">
      <li v-for="item in items" :key="item.id">
        <button class="history-item" :title="itemTitle(item)" @click="fill(item)">
          <span class="history-content">{{ summariseContent(item.content) }}</span>
          <span class="history-meta">
            <span class="format-tag">{{ formatLabel(item.format) }}</span>
            <span class="history-target">{{ item.targetLabel }}</span>
            <span class="history-time">{{ formatTimeHms(item.sentAtMs) }}</span>
          </span>
        </button>
      </li>
    </ul>

    <p class="hint footnote">固定与持久化将在阶段 4 提供（当前仅内存）</p>
  </section>
</template>

<style scoped>
.history-panel {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--color-border);
  padding-top: var(--space-2);
}

.empty {
  margin: 0;
  padding: var(--space-2) 0;
  font-size: var(--font-size-small);
}

.history-items {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow: auto;
  list-style: none;
}

.history-item {
  display: grid;
  gap: 2px;
  width: 100%;
  padding: 3px var(--space-2);
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  text-align: left;
}

.history-item:hover {
  border-color: var(--color-border);
  background: var(--color-panel-alt);
}

.history-content {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: 12px;
}

.history-meta {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  min-width: 0;
  color: var(--color-text-muted);
  font-size: 10px;
}

.history-target {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.history-time {
  margin-left: auto;
  color: var(--color-timestamp);
  font-family: var(--font-mono);
  white-space: nowrap;
}

.footnote {
  margin: 4px 0 0;
  padding-top: 4px;
  border-top: 1px solid var(--color-border);
}
</style>
