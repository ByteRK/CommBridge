<script setup lang="ts">
import { computed } from 'vue';
import type { LogState } from '../types/ipc';

const props = defineProps<{
  state: LogState;
  /** 目标根目录（未开启日志时展示；开启后展示后端实例目录）。 */
  directory: string;
  isTimestampEnabled: boolean;
  timestampFormat: string;
  /** 启动/停止/格式校验失败的行内提示。 */
  error: string;
  busy: boolean;
  persistenceEnabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'toggle'): void;
  (event: 'pick-directory'): void;
  (event: 'timestamp-toggle', enabled: boolean): void;
  (event: 'format-change', value: string): void;
}>();

const statusKey = computed(() => {
  if (props.state.isActive) {
    return 'open';
  }
  return props.state.error || props.error ? 'error' : 'closed';
});

const statusLabel = computed(() =>
  props.state.isActive ? '记录中' : statusKey.value === 'error' ? '错误' : '关闭',
);

const statusIcon = computed(() =>
  props.state.isActive ? '●' : statusKey.value === 'error' ? '▲' : '○',
);

const displayDirectory = computed(() => props.state.directory ?? props.directory);
const visibleError = computed(() => props.error || props.state.error || '');

function handleTimestampToggle(event: Event): void {
  emit('timestamp-toggle', (event.target as HTMLInputElement).checked);
}

function handleFormatInput(event: Event): void {
  emit('format-change', (event.target as HTMLInputElement).value);
}
</script>

<template>
  <section class="log-panel">
    <div class="panel-head">
      <h3>日志</h3>
      <span class="log-state" :data-state="statusKey">
        <span class="state-icon">{{ statusIcon }}</span>
        {{ statusLabel }}
      </span>
    </div>

    <label class="check-row">
      <input type="checkbox" :checked="state.isActive" :disabled="busy" @change="emit('toggle')" />
      自动保存收发日志
    </label>

    <div class="dir-row">
      <span class="dir" :title="displayDirectory || '未选择目录'">
        {{ displayDirectory || '未选择目录' }}
      </span>
      <button class="ghost small" :disabled="busy" @click="emit('pick-directory')">
        选择目录…
      </button>
    </div>

    <label class="check-row">
      <input type="checkbox" :checked="isTimestampEnabled" @change="handleTimestampToggle" />
      时间戳
    </label>

    <label class="field">
      <span class="label">时间戳格式（strftime）</span>
      <input
        :value="timestampFormat"
        :disabled="!isTimestampEnabled"
        placeholder="%H:%M:%S%.3f"
        spellcheck="false"
        class="format-input"
        @input="handleFormatInput"
      />
    </label>

    <p v-if="visibleError" class="error log-error" :title="visibleError">{{ visibleError }}</p>
    <p v-else-if="!persistenceEnabled" class="hint">配置目录不可写，日志选项仅本次有效。</p>
    <p v-else class="hint">目录下按实例生成 traffic-YYYYMMDD.log；写失败可在状态栏重试。</p>
  </section>
</template>

<style scoped>
.log-panel {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.log-state {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--font-size-small);
  font-weight: 600;
}

.log-state[data-state="open"] {
  color: var(--color-success);
}

.log-state[data-state="error"] {
  color: var(--color-danger);
}

.log-state[data-state="closed"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: 9px;
  line-height: 1;
}

.check-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.dir-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  min-width: 0;
}

.dir {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.field {
  display: grid;
  gap: 3px;
}

.field > .label {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.format-input {
  font-family: var(--font-mono);
  font-size: 12px;
}

.log-error {
  margin: 0;
}
</style>
