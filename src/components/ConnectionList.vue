<script setup lang="ts">
import { computed } from 'vue';
import type { ConnectionInfo, SendTarget } from '../types/ipc';
import {
  connectionStateIcon,
  connectionStateLabel,
  formatByteCount,
} from '../utils/format';

const props = withDefaults(
  defineProps<{
    connections: ConnectionInfo[];
    target: SendTarget;
    supportsConnections: boolean;
    isOpen: boolean;
    disconnectingIds: number[];
    /** 标题，默认“连接”；转发面板内复用为“转发连接”。 */
    heading?: string;
    /** 是否显示“全部连接”广播按钮（转发连接列表不需要）。 */
    showBroadcast?: boolean;
    /** 是否显示“发送到此处”目标选择按钮（转发连接列表不需要）。 */
    showTargetActions?: boolean;
    /** 串口转发服务端：显示每设备 TX/RX 开关与“自动放行 RX”。 */
    directionControls?: boolean;
    /** “自动放行 RX”复选框状态。 */
    autoAllowRx?: boolean;
    emptyText?: string;
    emptyHint?: string;
  }>(),
  {
    heading: '连接',
    showBroadcast: true,
    showTargetActions: true,
    directionControls: false,
    autoAllowRx: true,
    emptyText: '暂无连接设备',
    emptyHint: '当前传输类型无连接列表（服务端模式适用）',
  },
);

const emit = defineEmits<{
  (event: 'target-change', target: SendTarget): void;
  (event: 'disconnect', connectionId: number): void;
  (event: 'tx-change', connectionId: number, enabled: boolean): void;
  (event: 'rx-change', connectionId: number, enabled: boolean): void;
  (event: 'auto-allow-rx-change', enabled: boolean): void;
}>();

const isBroadcast = computed(() => props.target === 'broadcast');

function isTarget(connectionId: number): boolean {
  return typeof props.target === 'object' && props.target.connection === connectionId;
}

function isDisconnecting(connectionId: number): boolean {
  return props.disconnectingIds.includes(connectionId);
}

function selectTarget(connectionId: number): void {
  emit('target-change', { connection: connectionId });
}

function toggleBroadcast(): void {
  emit('target-change', isBroadcast.value ? 'active' : 'broadcast');
}

function disconnect(connectionId: number): void {
  if (isDisconnecting(connectionId)) {
    return;
  }
  emit('disconnect', connectionId);
}

function toggleTx(connection: ConnectionInfo): void {
  emit('tx-change', connection.id, !connection.txEnabled);
}

function toggleRx(connection: ConnectionInfo): void {
  emit('rx-change', connection.id, !connection.rxEnabled);
}

function handleAutoAllowRxChange(event: Event): void {
  const target = event.target as HTMLInputElement | null;
  emit('auto-allow-rx-change', target?.checked ?? false);
}
</script>

<template>
  <section class="connection-panel">
    <div class="panel-head">
      <h3>{{ heading }} <span class="count">{{ connections.length }}</span></h3>
      <span class="head-actions">
        <label
          v-if="directionControls"
          class="auto-rx"
          v-tip="'新设备接入时自动放行 RX；持有者断开后自动交给最早接入的在线设备'"
        >
          <input
            type="checkbox"
            :checked="autoAllowRx"
            :disabled="!supportsConnections"
            aria-label="自动放行 RX"
            @change="handleAutoAllowRxChange"
          />
          自动放行 RX
        </label>
        <button
          v-if="showBroadcast"
          class="ghost small has-icon"
          :class="{ active: isBroadcast }"
          :disabled="!supportsConnections"
          @click="toggleBroadcast"
        >
          <span class="icon icon-tower-broadcast" aria-hidden="true" />
          全部连接
        </button>
      </span>
    </div>

    <p v-if="!supportsConnections" class="muted empty">
      {{ emptyHint }}
    </p>
    <p v-else-if="connections.length === 0" class="muted empty">
      {{ emptyText }}
    </p>
    <ul v-else class="connection-rows">
      <li
        v-for="connection in connections"
        :key="connection.id"
        class="card connection-row"
        :class="{
          'is-target': showTargetActions && isTarget(connection.id),
          'is-rx-owner': directionControls && connection.rxEnabled,
        }"
      >
        <div class="row-top">
          <span class="conn-label" v-tip="connection.label">{{ connection.label }}</span>
          <span class="conn-state" :data-state="connection.state">
            <span class="state-icon">{{ connectionStateIcon(connection.state) }}</span>
            {{ connectionStateLabel(connection.state) }}
          </span>
        </div>
        <div class="row-meta">
          <span>收 {{ formatByteCount(connection.rxBytes) }}</span>
          <span>发 {{ formatByteCount(connection.txBytes) }}</span>
          <span v-if="showTargetActions && isTarget(connection.id)" class="target-tag">发送目标</span>
        </div>
        <div v-if="directionControls" class="direction-row">
          <span class="direction-label">方向</span>
          <button
            type="button"
            class="dir-toggle"
            :class="{ active: connection.txEnabled }"
            :aria-pressed="connection.txEnabled"
            :disabled="!isOpen"
            v-tip="connection.txEnabled ? '串口数据会广播给该设备，点击关闭' : '串口数据不会发给该设备，点击打开'"
            @click="toggleTx(connection)"
          >
            TX
          </button>
          <button
            type="button"
            class="dir-toggle rx"
            :class="{ active: connection.rxEnabled }"
            :aria-pressed="connection.rxEnabled"
            :disabled="!isOpen"
            v-tip="connection.rxEnabled ? '该设备的数据会写入串口，点击关闭（仅显示）' : '该设备的数据只显示，不写入串口；点击设为 RX 来源'"
            @click="toggleRx(connection)"
          >
            RX
          </button>
          <span v-if="!connection.rxEnabled" class="only-display">仅显示</span>
        </div>
        <div class="row-actions">
          <button
            v-if="showTargetActions"
            class="ghost small"
            :class="{ active: isTarget(connection.id) }"
            :disabled="!isOpen"
            @click="selectTarget(connection.id)"
          >
            发送到此处
          </button>
          <button
            class="danger small"
            :disabled="isDisconnecting(connection.id)"
            @click="disconnect(connection.id)"
          >
            {{ isDisconnecting(connection.id) ? '断开中…' : '断开' }}
          </button>
        </div>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.connection-panel {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
  min-height: 0;
}

.head-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
}

.auto-rx {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  white-space: nowrap;
  cursor: pointer;
}

.connection-rows {
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  overflow: auto;
}

.connection-row {
  display: grid;
  gap: 2px;
  padding: var(--space-1) var(--space-2);
}

.connection-row.is-target {
  border-color: var(--color-accent);
  box-shadow: inset 2px 0 0 var(--color-accent);
}

.connection-row.is-rx-owner {
  border-color: var(--color-success);
  box-shadow: inset 2px 0 0 var(--color-success);
}

.row-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  min-width: 0;
}

.conn-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-size: var(--font-size-caption);
}

.conn-state {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.conn-state[data-state="connected"] {
  color: var(--color-success);
}

.conn-state[data-state="disconnected"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: var(--font-size-glyph);
  line-height: 1;
}

.row-meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-small);
  min-width: 0;
}

.target-tag {
  margin-left: auto;
  padding: 0 4px;
  border: 1px solid var(--color-accent);
  border-radius: var(--radius-xs);
  color: var(--color-accent);
  font-size: var(--font-size-2xs);
  line-height: 14px;
}

.direction-row {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.direction-label {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.dir-toggle {
  min-width: 34px;
  height: 19px;
  padding: 0 6px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  line-height: 17px;
  cursor: pointer;
}

.dir-toggle:hover {
  color: var(--color-text);
  border-color: var(--color-border-strong);
}

.dir-toggle.active {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
  color: var(--color-accent);
}

.dir-toggle.rx.active {
  border-color: var(--color-success);
  background: var(--color-success-soft);
  color: var(--color-success);
}

.dir-toggle:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 1px;
}

.dir-toggle:disabled {
  opacity: 0.5;
  cursor: default;
}

.only-display {
  margin-left: auto;
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
}

.row-actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-1);
  padding-top: 2px;
}
</style>
