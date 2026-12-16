<script setup lang="ts">
import { computed } from 'vue';
import ConnectionList from './ConnectionList.vue';
import type {
  ChannelState,
  ConnectionInfo,
  SendTarget,
} from '../types/ipc';
import {
  channelStateIcon,
  channelStateLabel,
} from '../utils/format';

const props = defineProps<{
  state: ChannelState;
  /** 转发源类型名称：串口 / TCP 客户端。 */
  sourceLabel: string;
  /** 定向转发 / 服务端广播。 */
  modeLabel: string;
  targetSummary: string;
  isServer: boolean;
  /** 转发通道是否已实际打开（activeForward != null）。 */
  active: boolean;
  error: string;
  connections: ConnectionInfo[];
  disconnectingIds: number[];
  /** “自动放行 RX”复选框状态。 */
  autoAllowRx: boolean;
  canDisconnect: boolean;
}>();

const emit = defineEmits<{
  (event: 'disconnect', connectionId: number): void;
  (event: 'tx-change', connectionId: number, enabled: boolean): void;
  (event: 'rx-change', connectionId: number, enabled: boolean): void;
  (event: 'auto-allow-rx-change', enabled: boolean): void;
}>();

/** 转发连接不参与发送目标选择，占位传入 inactive。 */
const NO_TARGET: SendTarget = 'active';

const visibleError = computed(() => (props.state === 'error' ? props.error : ''));
const hasRxOwner = computed(() => props.connections.some((connection) => connection.rxEnabled));

function handleTxChange(connectionId: number, enabled: boolean): void {
  emit('tx-change', connectionId, enabled);
}

function handleRxChange(connectionId: number, enabled: boolean): void {
  emit('rx-change', connectionId, enabled);
}

function handleAutoAllowRxChange(enabled: boolean): void {
  emit('auto-allow-rx-change', enabled);
}
</script>

<template>
  <section class="forward-panel">
    <div class="panel-head">
      <h3>{{ sourceLabel }}转发 <span class="mode-tag">{{ modeLabel }}</span></h3>
      <span class="fwd-state" :data-state="state">
        <span class="state-icon">{{ channelStateIcon(state) }}</span>
        {{ channelStateLabel(state) }}
      </span>
    </div>

    <div class="card summary-card">
      <div class="summary-row">
        <span class="summary-key">{{ isServer ? '监听' : '目标' }}</span>
        <span class="summary-value">{{ targetSummary }}</span>
      </div>
      <div v-if="isServer && active" class="stat-chips">
        <span class="stat-chip">
          <span class="stat-label">设备</span>
          <b>{{ connections.length }} 台</b>
        </span>
        <span class="stat-chip">
          <span class="stat-label">RX</span>
          <b>{{ hasRxOwner ? '1 台回传' : '无来源' }}</b>
        </span>
      </div>
      <p v-if="isServer && active && connections.length > 0 && !hasRxOwner" class="hint rx-hint">
        没有 RX 来源：设备数据只显示，不写入串口。
      </p>
    </div>

    <p v-if="visibleError" class="error">{{ error }}</p>
    <p v-else-if="state === 'opening'" class="hint">启动中…</p>
    <p v-else-if="state === 'reconnecting'" class="hint">转发连接已断开，正在重连…</p>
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
      :direction-controls="true"
      :auto-allow-rx="autoAllowRx"
      empty-text="等待设备接入"
      @disconnect="emit('disconnect', $event)"
      @tx-change="handleTxChange"
      @rx-change="handleRxChange"
      @auto-allow-rx-change="handleAutoAllowRxChange"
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
  border-radius: var(--radius-xs);
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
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

.fwd-state[data-state="opening"],
.fwd-state[data-state="reconnecting"] {
  color: var(--color-warning);
}

.fwd-state[data-state="error"] {
  color: var(--color-danger);
}

.fwd-state[data-state="closed"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: var(--font-size-glyph);
  line-height: 1;
}

.summary-card {
  display: grid;
  gap: 5px;
  padding: var(--space-1) var(--space-2);
}

.summary-row {
  display: flex;
  align-items: baseline;
  gap: var(--space-2);
  min-width: 0;
  font-size: var(--font-size-small);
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
  border-radius: var(--radius-xs);
  background: var(--color-bg);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

.stat-label {
  color: var(--color-text-muted);
  font-family: var(--font-ui);
}

.stat-chip b {
  color: var(--color-text);
  font-weight: 600;
}

.rx-hint {
  margin: 0;
}

.error {
  margin: 2px 0;
}

.hint {
  margin: 2px 0;
}
</style>
