<script setup lang="ts">
import { computed } from 'vue';
import type { ChannelStats, ChannelState, LogState } from '../types/ipc';
import {
  channelStateIcon,
  channelStateLabel,
  formatByteCount,
} from '../utils/format';

const props = defineProps<{
  stats: ChannelStats;
  state: ChannelState;
  connectionCount: number;
  supportsConnections: boolean;
  persistenceEnabled: boolean;
  /** 配置文件路径，用于“配置：已持久化”的悬浮说明。 */
  configPath: string;
  forwardActive: boolean;
  forwardState: ChannelState;
  scriptRunning: boolean;
  scriptName: string | null;
  logState: LogState;
}>();

const emit = defineEmits<{
  (event: 'open-buffer-settings'): void;
  (event: 'open-log-settings'): void;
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
    `接收缓冲：${formatByteCount(props.stats.bufferBytes)} / ${formatByteCount(props.stats.bufferLimitBytes)}（${bufferPercent.value}%）\n点击设置缓冲上限`,
);

const logText = computed(() => {
  if (props.logState.isActive) {
    return `日志记录中：${props.logState.directory ?? ''}\n点击打开日志设置`;
  }
  if (props.logState.error) {
    return `日志写入失败：${props.logState.error}\n点击打开日志设置并重试`;
  }
  return '日志未开启\n点击打开日志设置';
});

const configText = computed(() =>
  props.persistenceEnabled
    ? `配置已持久化\n${props.configPath || 'commbridge.config.json'}`
    : '配置目录不可写，本次仅内存保存',
);
</script>

<template>
  <footer class="status-bar">
    <span class="status-state" :data-state="state">
      <span class="state-icon">{{ channelStateIcon(state) }}</span>
      {{ channelStateLabel(state) }}
    </span>
    <span class="sep" />
    <span>RX <b class="num">{{ formatByteCount(stats.rxBytesTotal) }}</b></span>
    <span>TX <b class="num">{{ formatByteCount(stats.txBytesTotal) }}</b></span>
    <span class="speed">↓ {{ formatByteCount(stats.rxBytesPerSecond) }}/s</span>
    <span class="speed">↑ {{ formatByteCount(stats.txBytesPerSecond) }}/s</span>
    <span class="sep" />
    <button
      type="button"
      class="status-button buffer-button"
      aria-label="设置接收缓冲上限"
      v-tip="bufferText"
      @click="emit('open-buffer-settings')"
    >
      <span>缓冲 <span class="num">{{ bufferPercent }}%</span></span>
      <span class="buffer-meter" :data-level="bufferLevel" aria-hidden="true">
        <span class="buffer-fill" :style="{ width: `${bufferPercent}%` }" />
      </span>
    </button>
    <span v-if="supportsConnections">连接 <span class="num">{{ connectionCount }}</span></span>
    <span v-if="scriptRunning" class="script-status">
      <span class="state-icon">●</span> 脚本 运行中
    </span>
    <template v-if="forwardActive">
      <span class="sep" />
      <span class="fwd-status" :data-state="forwardState">
        <span class="state-icon">{{ channelStateIcon(forwardState) }}</span> FWD
        {{ channelStateLabel(forwardState) }}
      </span>
    </template>
    <span class="sep" />
    <button
      type="button"
      class="status-button log-status"
      :class="{
        'log-on': logState.isActive,
        'log-error': !logState.isActive && logState.error,
      }"
      aria-label="打开日志设置"
      v-tip="logText"
      @click="emit('open-log-settings')"
    >
      <span class="state-icon">{{ logState.isActive ? '●' : logState.error ? '▲' : '○' }}</span>
      日志
      {{ logState.isActive ? '开' : logState.error ? '错误' : '关' }}
    </button>
    <span class="spacer" />
    <span class="muted config-state" v-tip="configText">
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
  /* 状态栏的文字标签跟随界面字体，只有数值用等宽，避免整条状态栏与其余界面「两种字体」。 */
  font-family: var(--font-ui);
  font-size: var(--font-size-small);
  line-height: 16px;
}

/* 等宽只留给会跳动或需要对齐的数字。 */
.num,
.speed {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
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
  font-size: var(--font-size-glyph);
  line-height: 1;
}

.script-status {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--color-success);
  font-weight: 600;
}

.sep {
  width: 1px;
  height: 12px;
  background: var(--color-border);
}

.speed {
  color: var(--color-text-muted);
}

.status-button {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  /* 状态栏按钮是行内文字控件，不参与全局按钮最小高度（否则状态栏会被撑高）。 */
  min-height: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  line-height: inherit;
  cursor: pointer;
}

.status-button:hover {
  color: var(--color-text);
  /* 覆盖全局 button:hover 的底色，保持状态栏的通栏观感。 */
  background: transparent;
}

.status-button:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 1px;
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

.log-status.log-on {
  color: var(--color-success);
}

.log-status.log-error {
  color: var(--color-danger);
  text-decoration: underline dotted;
}

.log-status.log-error:hover {
  text-decoration: underline;
}

.config-state {
  font-family: var(--font-ui);
  font-size: var(--font-size-small);
}
</style>
