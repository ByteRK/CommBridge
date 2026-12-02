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
      <span
        class="fwd-state"
        :data-state="state"
        :title="`转发通道：${channelStateLabel(state)}`"
      >
        <span class="state-icon">{{ channelStateIcon(state) }}</span>
        {{ channelStateLabel(state) }}
      </span>
    </div>

    <p class="target-line" :title="targetSummary">
      <span class="muted">{{ isServer ? '监听' : '目标' }}：</span>{{ targetSummary }}
    </p>
    <p class="fwd-stats">
      收 {{ formatByteCount(stats.rxBytesTotal) }} / 发 {{ formatByteCount(stats.txBytesTotal) }}
      <span class="muted">（转发通道）</span>
    </p>

    <p v-if="visibleError" class="error" :title="error">{{ error }}</p>
    <p v-else-if="state === 'opening'" class="hint">正在启动转发…</p>
    <p v-else-if="!active" class="hint">打开通道后生效。</p>
    <p v-else-if="isServer" class="hint">
      服务端透传：唯一设备连接（{{ connections.length }}/1）。
    </p>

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

    <p class="hint fwd-note">
      双向原始透传，不经过格式解析；手动发送只写入源串口。
    </p>
  </section>
</template>

<style scoped>
.forward-panel {
  display: flex;
  flex: 0 1 auto;
  flex-direction: column;
  gap: 1px;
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

.target-line {
  margin: 0;
  overflow: hidden;
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.fwd-stats {
  margin: 0;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 10px;
}

.error {
  margin: 2px 0;
}

.fwd-note {
  margin: 2px 0 0;
}
</style>
