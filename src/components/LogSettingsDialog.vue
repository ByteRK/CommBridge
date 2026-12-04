<script setup lang="ts">
import { computed } from 'vue';
import ModalDialog from './ModalDialog.vue';
import type { LogState } from '../types/ipc';

const props = defineProps<{
  state: LogState;
  /** 目标根目录（未开启时使用；开启后展示后端实例目录）。 */
  directory: string;
  isTimestampEnabled: boolean;
  timestampFormat: string;
  error: string;
  busy: boolean;
  persistenceEnabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'toggle'): void;
  (event: 'pick-directory'): void;
  (event: 'timestamp-toggle', enabled: boolean): void;
  (event: 'format-change', value: string): void;
}>();

const displayDirectory = computed(() => props.state.directory ?? props.directory);
const visibleError = computed(() => props.error || props.state.error || '');
const statusLabel = computed(() => (props.state.isActive ? '记录中' : visibleError.value ? '错误' : '关闭'));

function handleTimestampToggle(event: Event): void {
  emit('timestamp-toggle', (event.target as HTMLInputElement).checked);
}

function handleFormatInput(event: Event): void {
  emit('format-change', (event.target as HTMLInputElement).value);
}
</script>

<template>
  <ModalDialog title="日志设置" subtitle="保存目录与时间戳" :width="520" @close="emit('close')">
    <div class="log-settings">
      <div class="status-row">
        <span class="status" :data-state="state.isActive ? 'open' : visibleError ? 'error' : 'closed'">
          <span class="status-icon">{{ state.isActive ? '●' : visibleError ? '▲' : '○' }}</span>
          {{ statusLabel }}
        </span>

      </div>

      <label class="field">
        <span class="label">保存文件夹</span>
        <span class="dir-row">
          <input
            class="dir-input"
            type="text"
            :value="displayDirectory"
            readonly
            :placeholder="state.isActive ? '未开启' : '尚未选择目录'"
          />
          <button type="button" class="ghost small has-icon" :disabled="busy" @click="emit('pick-directory')">
            <span class="icon icon-folder-open" aria-hidden="true" />
            选择目录…
          </button>
        </span>
      </label>
      <label class="check-row">
        <input
          type="checkbox"
          :checked="isTimestampEnabled"
          :disabled="busy"
          @change="handleTimestampToggle"
        />
        行首时间戳
      </label>

      <label class="field">
        <span class="label">时间戳格式</span>
        <input
          class="format-input"
          type="text"
          :value="timestampFormat"
          :disabled="busy || !isTimestampEnabled"
          placeholder="%Y-%m-%d %H:%M:%S%.3f"
          spellcheck="false"
          @input="handleFormatInput"
        />
      </label>

      <p v-if="visibleError" class="error">{{ visibleError }}</p>
      <p v-else-if="!persistenceEnabled" class="hint">配置目录不可写，日志选项仅本次有效。</p>
    </div>

    <template #footer>
      <span class="spacer" />
      <button type="button" class="ghost" @click="emit('close')">关闭</button>
      <button
        v-if="state.isActive"
        type="button"
        class="danger has-icon"
        :disabled="busy"
        @click="emit('toggle')"
      >
        <span class="icon icon-stop" aria-hidden="true" />
        停止记录
      </button>
      <button v-else type="button" class="primary has-icon" :disabled="busy" @click="emit('toggle')">
        <span class="icon icon-record" aria-hidden="true" />
        开始记录
      </button>
    </template>
  </ModalDialog>
</template>

<style scoped>
.log-settings {
  display: grid;
  gap: var(--space-2);
}

.status-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}

.status {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--font-size-caption);
  font-weight: 600;
}

.status[data-state="open"] {
  color: var(--color-success);
}

.status[data-state="error"] {
  color: var(--color-danger);
}

.status[data-state="closed"] {
  color: var(--color-text-muted);
}

.status-icon {
  font-size: var(--font-size-glyph);
}

.state-hint {
  font-size: var(--font-size-small);
}

.dir-row {
  display: flex;
  align-items: stretch;
  gap: var(--space-1);
  min-width: 0;
}

.dir-input {
  flex: 1;
  min-width: 0;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-small);
}

.check-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.format-input {
  font-family: var(--font-mono);
  font-size: var(--font-size-caption);
}

code {
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}
</style>
