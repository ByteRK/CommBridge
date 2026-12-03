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
    emptyText?: string;
    emptyHint?: string;
  }>(),
  {
    heading: '连接',
    showBroadcast: true,
    showTargetActions: true,
    emptyText: '暂无连接设备',
    emptyHint: '当前传输类型无连接列表（服务端模式适用）',
  },
);

const emit = defineEmits<{
  (event: 'target-change', target: SendTarget): void;
  (event: 'disconnect', connectionId: number): void;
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
</script>

<template>
  <section class="connection-panel">
    <div class="panel-head">
      <h3>{{ heading }} <span class="count">{{ connections.length }}</span></h3>
      <button
        v-if="showBroadcast"
        class="ghost small"
        :class="{ active: isBroadcast }"
        :disabled="!supportsConnections"
        v-tip="'把发送目标切换为“全部连接”'"
        @click="toggleBroadcast"
      >
        全部连接
      </button>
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
        class="connection-row"
        :class="{ 'is-target': showTargetActions && isTarget(connection.id) }"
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
        <div class="row-actions">
          <button
            v-if="showTargetActions"
            class="ghost small"
            :class="{ active: isTarget(connection.id) }"
            :disabled="!isOpen"
            v-tip="'把发送目标设为该连接'"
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

.empty {
  margin: 0;
  padding: var(--space-2) 0;
  font-size: var(--font-size-small);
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
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-panel-alt);
}

.connection-row.is-target {
  border-color: var(--color-accent);
  box-shadow: inset 2px 0 0 var(--color-accent);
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
  font-size: 12px;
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
  font-size: 9px;
  line-height: 1;
}

.row-meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  min-width: 0;
}

.target-tag {
  margin-left: auto;
  padding: 0 4px;
  border: 1px solid var(--color-accent);
  border-radius: 3px;
  color: var(--color-accent);
  font-size: 10px;
  line-height: 14px;
}

.row-actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-1);
  padding-top: 2px;
}
</style>
