<script setup lang="ts">
import { computed } from 'vue';
import ConnectionList from './ConnectionList.vue';
import type {
  ChannelState,
  ChannelStats,
  ConnectionInfo,
  SendTarget,
} from '../types/ipc';
import {
  channelStateIcon,
  channelStateLabel,
  formatByteCount,
} from '../utils/format';

const props = defineProps<{
  state: ChannelState;
  /** 定向转发 / 服务端透传。 */
  modeLabel: string;
  targetSummary: string;
  isServer: boolean;
  /** 转发通道是否已实际打开（activeForward != null）。 */
  active: boolean;
  error: string;
  stats: ChannelStats;
  connections: ConnectionInfo[];
  disconnectingIds: number[];
  canDisconnect: boolean;
}>();

const emit = defineEmits<{
  (event: 'disconnect', connectionId: number): void;
}>();

/** 转发连接不参与发送目标选择，占位传入 inactive。 */
const NO_TARGET: SendTarget = 'active';

const visibleError = computed(() => (props.state === 'error' ? props.error : ''));
</script>

<template>
  <section class="forward-panel">
    <div class="panel-head">
      <h3>串口转发 <span class="mode-tag">{{ modeLabel }}</span></h3>
      <span class="fwd-state" :data-state="state">
        <span class="state-icon">{{ channelStateIcon(state) }}</span>
        {{ channelStateLabel(state) }}
      </span>
    </div>

    <div class="summary-card">
      <div class="summary-row">
        <span class="summary-key">{{ isServer ? '监听' : '目标' }}</span>
        <span class="summary-value">{{ targetSummary }}</span>
      </div>
      <div class="stat-chips">
        <span class="stat-chip">
          <span class="stat-label">收</span>
          <b>{{ formatByteCount(stats.rxBytesTotal) }}</b>
        </span>
        <span class="stat-chip">
          <span class="stat-label">发</span>
          <b>{{ formatByteCount(stats.txBytesTotal) }}</b>
        </span>
        <span v-if="isServer && active" class="stat-chip">
          <span class="stat-label">设备</span>
          <b>{{ connections.length }}/1</b>
        </span>
      </div>
    </div>

    <p v-if="visibleError" class="error" v-tip="error">{{ error }}</p>
    <p v-else-if="state === 'opening'" class="hint">启动中…</p>
    <p v-else-if="!active" class="hint">打开通道后生效</p>

    <ConnectionList
      v-if="isServer && active"
      :connections="connections"
      :target="NO_TARGET"
      :supports-connections="true"
      :is-open="canDisconnect"
      :disconnecting-ids="disconnectingIds"
      heading="转发连接"
      :show-broadcast="false"
      :show-target-actions="false"
      empty-text="等待设备接入"
      @disconnect="emit('disconnect', $event)"
    />
  </section>
</template>

<style scoped>
.forward-panel {
  display: flex;
  flex: 0 1 auto;
  flex-direction: column;
  gap: var(--space-1);
  min-height: 0;
  padding-bottom: var(--space-2);
  overflow: auto;
  border-bottom: 1px solid var(--color-border);
}

.mode-tag {
  margin-left: 4px;
  padding: 0 5px;
  border: 1px solid var(--color-border-strong);
  border-radius: 3px;
  color: var(--color-text-muted);
  font-size: 10px;
  font-weight: 400;
  line-height: 14px;
}

.fwd-state {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--font-size-small);
  font-weight: 600;
  white-space: nowrap;
}

.fwd-state[data-state="open"] {
  color: var(--color-success);
}

.fwd-state[data-state="opening"] {
  color: var(--color-warning);
}

.fwd-state[data-state="error"] {
  color: var(--color-danger);
}

.fwd-state[data-state="closed"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: 9px;
  line-height: 1;
}

.summary-card {
  display: grid;
  gap: 5px;
  padding: var(--space-1) var(--space-2);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-panel-alt);
}

.summary-row {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
  font-size: 11px;
}

.summary-key {
  flex: none;
  color: var(--color-text-muted);
}

.summary-value {
  overflow: hidden;
  color: var(--color-text);
  font-family: var(--font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stat-chips {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}

.stat-chip {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  padding: 1px 6px;
  border: 1px solid var(--color-border);
  border-radius: 3px;
  background: var(--color-bg);
  font-family: var(--font-mono);
  font-size: 10px;
}

.stat-label {
  color: var(--color-text-muted);
  font-family: var(--font-ui);
}

.stat-chip b {
  color: var(--color-text);
  font-weight: 600;
}

.error {
  margin: 2px 0;
}

.hint {
  margin: 2px 0;
}
</style>
