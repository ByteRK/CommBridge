<script setup lang="ts">
import { computed } from 'vue';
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
const placeholder = computed(() =>
  props.format === 'hex'
    ? 'HEX：空格分隔十六进制，如 01 02 0A；Ctrl+Enter 发送'
    : '输入发送内容；Ctrl+Enter 发送',
);

function handleInput(event: Event): void {
  emit('content-change', (event.target as HTMLTextAreaElement).value);
}

function handleFormatChange(event: Event): void {
  emit('format-change', (event.target as HTMLSelectElement).value as DisplayFormat);
}

function handleLineEndingChange(event: Event): void {
  emit('line-ending-change', (event.target as HTMLSelectElement).value as LineEnding);
}

function handleTargetChange(event: Event): void {
  emit('target-change', sendTargetFromKey((event.target as HTMLSelectElement).value));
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
          <select :value="format" @change="handleFormatChange">
            <option value="ascii">ASCII</option>
            <option value="utf8">UTF-8</option>
            <option value="hex">HEX</option>
          </select>
        </label>
        <label class="option">
          行尾
          <select :value="lineEnding" @change="handleLineEndingChange">
            <option value="none">无</option>
            <option value="cr">CR</option>
            <option value="lf">LF</option>
            <option value="crlf">CRLF</option>
          </select>
        </label>
        <label class="option option-target">
          目标
          <select :value="targetKey" @change="handleTargetChange">
            <option value="active">当前连接</option>
            <option v-if="supportsConnections" value="broadcast">全部连接（广播）</option>
            <option
              v-for="connection in connections"
              :key="connection.id"
              :value="`connection:${connection.id}`"
            >
              {{ connection.label }}
            </option>
          </select>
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

.option select {
  padding: 2px 4px;
  font-size: 12px;
}

.option-target {
  flex: 1;
  min-width: 130px;
}

.option-target select {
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
