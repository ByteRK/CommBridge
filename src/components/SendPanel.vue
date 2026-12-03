<script setup lang="ts">
import { computed } from 'vue';
import AppSelect from './AppSelect.vue';
import type { SelectOption } from './select';
import type {
  ConnectionInfo,
  DisplayFormat,
  LineEnding,
  SendTarget,
} from '../types/ipc';
import { formatLabel } from '../utils/format';
import { sendTargetFromKey, sendTargetKey, sendTargetLabel } from '../utils/sendTarget';

const props = defineProps<{
  content: string;
  format: DisplayFormat;
  lineEnding: LineEnding;
  target: SendTarget;
  connections: ConnectionInfo[];
  supportsConnections: boolean;
  isOpen: boolean;
  isSending: boolean;
  error: string;
  info: string;
  /** 串口转发开启时的提示；未开启为空串（不渲染）。 */
  forwardHint: string;
}>();

const emit = defineEmits<{
  (event: 'content-change', value: string): void;
  (event: 'format-change', value: DisplayFormat): void;
  (event: 'line-ending-change', value: LineEnding): void;
  (event: 'target-change', target: SendTarget): void;
  (event: 'send'): void;
}>();

const targetKey = computed(() => sendTargetKey(props.target));
const targetText = computed(() => sendTargetLabel(props.target, props.connections));

const formatOptions: SelectOption<DisplayFormat>[] = [
  { value: 'ascii', label: 'ASCII' },
  { value: 'utf8', label: 'UTF-8' },
  { value: 'hex', label: 'HEX' },
];

const lineEndingOptions: SelectOption<LineEnding>[] = [
  { value: 'none', label: '无' },
  { value: 'cr', label: 'CR' },
  { value: 'lf', label: 'LF' },
  { value: 'crlf', label: 'CRLF' },
];

const targetOptions = computed<SelectOption<string>[]>(() => {
  const options: SelectOption<string>[] = [{ value: 'active', label: '当前连接' }];
  if (props.supportsConnections) {
    options.push({ value: 'broadcast', label: '全部连接（广播）' });
  }
  for (const connection of props.connections) {
    options.push({ value: `connection:${connection.id}`, label: connection.label });
  }
  // 目标连接已断开但状态尚未回收时，保留当前值并标注，避免下拉框显示为空。
  const current = targetKey.value;
  if (!options.some((option) => option.value === current)) {
    options.push({ value: current, label: targetText.value });
  }
  return options;
});

const placeholder = computed(() =>
  props.format === 'hex'
    ? 'HEX：空格分隔十六进制，如 01 02 0A；Ctrl+Enter 发送'
    : '输入发送内容；Ctrl+Enter 发送',
);

function handleInput(event: Event): void {
  emit('content-change', (event.target as HTMLTextAreaElement).value);
}

function handleFormatChange(value: DisplayFormat): void {
  emit('format-change', value);
}

function handleLineEndingChange(value: LineEnding): void {
  emit('line-ending-change', value);
}

function handleTargetChange(value: string): void {
  emit('target-change', sendTargetFromKey(value));
}

function requestSend(): void {
  if (props.isSending || !props.isOpen) {
    return;
  }
  emit('send');
}
</script>

<template>
  <section class="send-panel">
    <div class="panel-head send-head">
      <h3>发送</h3>
      <span class="send-meta">
        <span class="format-tag">{{ formatLabel(format) }}</span>
        <span class="target-label" :title="`发送目标：${targetText}`">目标：{{ targetText }}</span>
      </span>
    </div>

    <textarea
      class="send-input"
      spellcheck="false"
      :value="content"
      :placeholder="placeholder"
      @input="handleInput"
      @keydown.ctrl.enter.prevent="requestSend"
      @keydown.meta.enter.prevent="requestSend"
    />

    <p v-if="forwardHint" class="forward-hint" :title="forwardHint">
      {{ forwardHint }}
    </p>

    <div class="send-footer">
      <div class="send-options">
        <label class="option">
          格式
          <AppSelect
            class="format-select"
            compact
            :model-value="format"
            :options="formatOptions"
            aria-label="发送格式"
            @update:model-value="handleFormatChange"
          />
        </label>
        <label class="option">
          行尾
          <AppSelect
            class="ending-select"
            compact
            :model-value="lineEnding"
            :options="lineEndingOptions"
            aria-label="行尾"
            @update:model-value="handleLineEndingChange"
          />
        </label>
        <label class="option option-target">
          目标
          <AppSelect
            class="target-select"
            compact
            :model-value="targetKey"
            :options="targetOptions"
            aria-label="发送目标"
            @update:model-value="handleTargetChange"
          />
        </label>
      </div>
      <div class="submit-row">
        <span v-if="error" class="error submit-status" :title="error">{{ error }}</span>
        <span v-else-if="info" class="send-info submit-status" :title="info">{{ info }}</span>
        <span v-else-if="!isOpen" class="muted submit-status">通道未打开</span>
        <span v-else class="spacer" />
        <button class="primary" :disabled="isSending || !isOpen" @click="requestSend">
          {{ isSending ? '发送中…' : '发送' }}
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.send-panel {
  display: flex;
  flex: 0 0 210px;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--color-border);
}

.send-head {
  padding: 4px var(--space-2);
  border-bottom: 1px solid var(--color-border);
}

.send-meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}

.target-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.send-input {
  flex: 1;
  min-height: 60px;
  margin: 0;
  padding: var(--space-2);
  border: 0;
  border-radius: 0;
  resize: none;
  background: var(--color-bg);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  line-height: 1.45;
}

.send-footer {
  display: grid;
  gap: 4px;
  padding: 4px var(--space-2) 6px;
  border-top: 1px solid var(--color-border);
}

.forward-hint {
  margin: 0;
  padding: 2px var(--space-2);
  overflow: hidden;
  border-top: 1px solid var(--color-border);
  background: rgba(74, 158, 255, 0.06);
  color: var(--color-accent-weak);
  font-size: 11px;
  line-height: 16px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.send-options {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px var(--space-2);
}

.option {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.format-select {
  width: 76px;
}

.ending-select {
  width: 66px;
}

.option-target {
  flex: 1;
  min-width: 130px;
}

.target-select {
  flex: 1;
  min-width: 0;
}

.submit-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-height: 24px;
}

.submit-status {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.send-info {
  color: var(--color-success);
  font-size: var(--font-size-small);
}
</style>
