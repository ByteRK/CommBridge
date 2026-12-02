<script setup lang="ts">
import { computed } from 'vue';
import type { ChannelStats, ChannelState, DisplayFormat } from '../types/ipc';
import {
  channelStateIcon,
  channelStateLabel,
  formatByteCount,
  formatLabel,
} from '../utils/format';

const props = defineProps<{
  stats: ChannelStats;
  format: DisplayFormat;
  state: ChannelState;
  connectionCount: number;
  persistenceEnabled: boolean;
  forwardActive: boolean;
  forwardState: ChannelState;
  forwardStats: ChannelStats;
}>();

const bufferPercent = computed(() => {
  if (props.stats.bufferLimitBytes <= 0) {
    return 0;
  }
  return Math.min(100, Math.round((props.stats.bufferBytes / props.stats.bufferLimitBytes) * 100));
});

const bufferLevel = computed(() => {
  if (bufferPercent.value >= 90) {
    return 'danger';
  }
  if (bufferPercent.value >= 70) {
    return 'warning';
  }
  return 'normal';
});

const bufferText = computed(
  () =>
    `${formatByteCount(props.stats.bufferBytes)} / ${formatByteCount(props.stats.bufferLimitBytes)}`,
);
</script>

<template>
  <footer class="status-bar">
    <span class="status-state" :data-state="state" :title="channelStateLabel(state)">
      <span class="state-icon">{{ channelStateIcon(state) }}</span>
      {{ channelStateLabel(state) }}
    </span>
    <span class="sep" />
    <span>RX <b>{{ formatByteCount(stats.rxBytesTotal) }}</b></span>
    <span>TX <b>{{ formatByteCount(stats.txBytesTotal) }}</b></span>
    <span class="speed">↓ {{ formatByteCount(stats.rxBytesPerSecond) }}/s</span>
    <span class="speed">↑ {{ formatByteCount(stats.txBytesPerSecond) }}/s</span>
    <span class="sep" />
    <span :title="`接收缓冲：${bufferText}`">缓冲 {{ bufferPercent }}%</span>
    <span class="buffer-meter" :data-level="bufferLevel" :title="bufferText">
      <span class="buffer-fill" :style="{ width: `${bufferPercent}%` }" />
    </span>
    <span>格式 {{ formatLabel(format) }}</span>
    <span>连接 {{ connectionCount }}</span>
    <template v-if="forwardActive">
      <span class="sep" />
      <span
        class="fwd-status"
        :data-state="forwardState"
        :title="`转发通道：${channelStateLabel(forwardState)}`"
      >
        <span class="state-icon">{{ channelStateIcon(forwardState) }}</span> FWD
        {{ channelStateLabel(forwardState) }}
      </span>
      <span class="speed">
        FWD ↓ {{ formatByteCount(forwardStats.rxBytesPerSecond) }}/s ↑
        {{ formatByteCount(forwardStats.txBytesPerSecond) }}/s
      </span>
    </template>
    <span class="sep" />
    <span class="log-status" title="日志功能将在阶段 4 提供">
      <span class="state-icon">○</span> 日志 关
    </span>
    <span class="spacer" />
    <span class="muted" :title="persistenceEnabled ? '配置写入 exe 同级 commbridge.config.json' : '配置目录不可写，本次仅内存保存'">
      {{ persistenceEnabled ? '配置：已持久化' : '配置：仅内存' }}
    </span>
  </footer>
</template>

<style scoped>
.status-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px var(--space-3);
  padding: 3px var(--space-3);
  border-top: 1px solid var(--color-border);
  background: var(--color-panel);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 16px;
}

b {
  color: var(--color-text);
  font-weight: 600;
}

.status-state {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-weight: 600;
}

.status-state[data-state="open"] {
  color: var(--color-success);
}

.status-state[data-state="opening"] {
  color: var(--color-warning);
}

.status-state[data-state="error"] {
  color: var(--color-danger);
}

.status-state[data-state="closed"] {
  color: var(--color-text-muted);
}

.fwd-status {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-weight: 600;
}

.fwd-status[data-state="open"] {
  color: var(--color-success);
}

.fwd-status[data-state="opening"] {
  color: var(--color-warning);
}

.fwd-status[data-state="error"] {
  color: var(--color-danger);
}

.fwd-status[data-state="closed"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: 9px;
  line-height: 1;
}

.sep {
  width: 1px;
  height: 12px;
  background: var(--color-border);
}

.speed {
  color: var(--color-text-muted);
}

.buffer-meter {
  display: inline-block;
  width: 54px;
  height: 6px;
  border: 1px solid var(--color-border);
  border-radius: 2px;
  overflow: hidden;
  vertical-align: middle;
}

.buffer-fill {
  display: block;
  height: 100%;
  background: var(--color-accent);
}

.buffer-meter[data-level="warning"] .buffer-fill {
  background: var(--color-warning);
}

.buffer-meter[data-level="danger"] .buffer-fill {
  background: var(--color-danger);
}

.log-status {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}
</style>
