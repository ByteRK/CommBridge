<script setup lang="ts">
import { computed } from 'vue';
import type { HistoryEntry, HistoryView } from '../types/ipc';
import {
  formatByteCount,
  formatLabel,
  formatTimeHms,
  summariseContent,
} from '../utils/format';

const props = defineProps<{
  view: HistoryView;
  /** 命令失败的行内提示（固定/删除/清空）。 */
  error: string;
  busy: boolean;
}>();

const emit = defineEmits<{
  (event: 'fill', entry: HistoryEntry): void;
  (event: 'toggle-pin', entry: HistoryEntry): void;
  (event: 'delete', entry: HistoryEntry): void;
  (event: 'clear', includePinned: boolean): void;
}>();

/** 固定项置顶，组内保持后端顺序（新记录在前）。 */
const entries = computed<HistoryEntry[]>(() => {
  const pinned: HistoryEntry[] = [];
  const rest: HistoryEntry[] = [];
  for (const entry of props.view.entries) {
    (entry.isPinned ? pinned : rest).push(entry);
  }
  return [...pinned, ...rest];
});

const pinnedCount = computed(() => props.view.entries.filter((entry) => entry.isPinned).length);
const visibleError = computed(() => props.error || props.view.error || '');

function itemTitle(entry: HistoryEntry): string {
  const meta = `${formatLabel(entry.format)} · ${entry.targetLabel} · ${formatTimeHms(entry.sentAtMs)} · ${formatByteCount(entry.bytesWritten)}`;
  return `${meta}\n\n${entry.content}`;
}

function fill(entry: HistoryEntry): void {
  emit('fill', entry);
}

function togglePin(entry: HistoryEntry): void {
  if (!props.busy) {
    emit('toggle-pin', entry);
  }
}

function remove(entry: HistoryEntry): void {
  if (!props.busy) {
    emit('delete', entry);
  }
}

function clear(includePinned: boolean): void {
  if (!props.busy) {
    emit('clear', includePinned);
  }
}
</script>

<template>
  <section class="history-panel">
    <div class="panel-head">
      <h3>
        发送历史 <span class="count">{{ view.entries.length }}</span>
        <span v-if="pinnedCount > 0" class="pinned-count" title="固定项数量">
          固定 {{ pinnedCount }}
        </span>
      </h3>
      <span class="head-actions">
        <button
          class="ghost small"
          :disabled="busy || view.entries.length === 0"
          title="清空未固定项（固定项保留）"
          @click="clear(false)"
        >
          清空未固定
        </button>
        <button
          class="danger small"
          :disabled="busy || view.entries.length === 0"
          title="清空全部（含固定项）"
          @click="clear(true)"
        >
          全部清空
        </button>
      </span>
    </div>

    <p v-if="entries.length === 0" class="muted empty">暂无发送记录</p>
    <ul v-else class="history-items">
      <li
        v-for="entry in entries"
        :key="entry.id"
        class="history-row"
        :class="{ pinned: entry.isPinned }"
      >
        <button class="history-main" :title="itemTitle(entry)" @click="fill(entry)">
          <span class="history-content">
            <span v-if="entry.isPinned" class="pin-mark" title="已固定">
              <svg class="pin-icon" viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
                <path
                  d="M10 1.5 14.5 6l-1.8.4-2.1 2.1.4 2.9-1.1 1.1-3.4-3.4-2.9.4-1.1-1.1L6.4 5.9 6 4.1z"
                  fill="currentColor"
                />
                <path
                  d="M7.2 8.8 2 14"
                  stroke="currentColor"
                  stroke-width="1.4"
                  stroke-linecap="round"
                />
              </svg>
            </span>
            <span class="history-text">{{ summariseContent(entry.content) }}</span>
          </span>
          <span class="history-meta">
            <span class="format-tag">{{ formatLabel(entry.format) }}</span>
            <span class="history-target">{{ entry.targetLabel }}</span>
            <span class="history-bytes">{{ formatByteCount(entry.bytesWritten) }}</span>
            <span class="history-time">{{ formatTimeHms(entry.sentAtMs) }}</span>
          </span>
        </button>
        <div class="history-actions">
          <button
            class="ghost small"
            :disabled="busy"
            :title="entry.isPinned ? '取消固定' : '固定（持久化）'"
            @click="togglePin(entry)"
          >
            {{ entry.isPinned ? '取消固定' : '固定' }}
          </button>
          <button class="danger small" :disabled="busy" title="删除该记录" @click="remove(entry)">
            删除
          </button>
        </div>
      </li>
    </ul>

    <p v-if="!view.isPersistenceEnabled" class="hint persist-warn">
      固定历史仅内存保存（历史目录不可写）
    </p>
    <p v-if="visibleError" class="error history-error" :title="visibleError">{{ visibleError }}</p>
    <p v-else class="hint footnote">固定项持久化；非固定项仅内存。点击记录回填发送框。</p>
  </section>
</template>

<style scoped>
.history-panel {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.head-actions {
  display: inline-flex;
  gap: var(--space-1);
}

.pinned-count {
  margin-left: 4px;
  color: var(--color-accent-weak);
  font-size: 10px;
  font-weight: 400;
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

.history-row {
  position: relative;
  display: flex;
  min-width: 0;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
}

.history-row:hover {
  border-color: var(--color-border);
  background: var(--color-panel-alt);
}

.history-row.pinned {
  box-shadow: inset 2px 0 0 var(--color-accent-weak);
}

.history-main {
  display: grid;
  flex: 1;
  gap: 2px;
  min-width: 0;
  padding: 3px var(--space-2);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  text-align: left;
}

.history-content {
  display: flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
}

.pin-mark {
  display: inline-flex;
  flex: 0 0 auto;
  color: var(--color-accent-weak);
}

.pin-icon {
  display: block;
}

.history-text {
  overflow: hidden;
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  text-overflow: ellipsis;
  white-space: nowrap;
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

.history-bytes {
  font-family: var(--font-mono);
  white-space: nowrap;
}

.history-time {
  margin-left: auto;
  color: var(--color-timestamp);
  font-family: var(--font-mono);
  white-space: nowrap;
}

.history-actions {
  position: absolute;
  top: 2px;
  right: 2px;
  display: flex;
  gap: 2px;
  padding: 1px;
  border-radius: 3px;
  background: var(--color-panel-alt);
  opacity: 0;
  transition: opacity 0.08s linear;
}

.history-row:hover .history-actions,
.history-row:focus-within .history-actions {
  opacity: 1;
}

.persist-warn,
.footnote,
.history-error {
  margin: 4px 0 0;
  padding-top: 4px;
  border-top: 1px solid var(--color-border);
}
</style>
