<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import AppSelect from './AppSelect.vue';
import type { SelectOption } from './select';
import type {
  ConnectionInfo,
  DisplayFormat,
  LineEnding,
  ScriptMeta,
  SendTarget,
} from '../types/ipc';
import { formatLabel } from '../utils/format';
import { countSignificantCharsBefore, formatHexText, caretAfterSignificantChars } from '../utils/hex';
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
  autoSendEnabled: boolean;
  autoSendIntervalMs: number;
  scripts: ScriptMeta[];
  activeScriptId: string;
  scriptEnabled: boolean;
  scriptRunning: boolean;
  scriptName: string | null;
  /** 转发模式下脚本不可用。 */
  scriptAvailable: boolean;
}>();

const emit = defineEmits<{
  (event: 'content-change', value: string): void;
  (event: 'line-ending-change', value: LineEnding): void;
  (event: 'target-change', target: SendTarget): void;
  (event: 'send'): void;
  (event: 'auto-send-toggle', enabled: boolean): void;
  (event: 'auto-send-interval-change', intervalMs: number): void;
  (event: 'script-manage'): void;
  (event: 'script-change', id: string): void;
  (event: 'script-enabled-change', enabled: boolean): void;
}>();

const textareaRef = ref<HTMLTextAreaElement | null>(null);
let composing = false;

const targetKey = computed(() => sendTargetKey(props.target));
const targetText = computed(() => sendTargetLabel(props.target, props.connections));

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

const placeholder = '输入发送内容';

const scriptOptions = computed<SelectOption<string>[]>(() => {
  const options = props.scripts.map((script) => ({
    value: script.id,
    label: script.name,
  }));
  const current = props.activeScriptId;
  if (current !== '' && !options.some((option) => option.value === current)) {
    options.push({ value: current, label: current });
  }
  return options;
});

/** HEX 模式下实时规范化：大写 + 每字节空格，并尽量保持光标位置。 */
function applyHexDraft(value: string, caret: number): void {
  const significant = countSignificantCharsBefore(value, caret);
  const formatted = formatHexText(value);
  emit('content-change', formatted);
  void nextTick(() => {
    const element = textareaRef.value;
    if (!element || element.value !== formatted) {
      return;
    }
    const position = caretAfterSignificantChars(formatted, significant);
    element.setSelectionRange(position, position);
  });
}

function handleInput(event: Event): void {
  const element = event.target as HTMLTextAreaElement;
  if (props.format === 'hex' && !composing) {
    applyHexDraft(element.value, element.selectionStart ?? element.value.length);
    return;
  }
  emit('content-change', element.value);
}

function handleCompositionStart(): void {
  composing = true;
}

function handleCompositionEnd(event: CompositionEvent): void {
  composing = false;
  const element = event.target as HTMLTextAreaElement;
  if (props.format === 'hex') {
    applyHexDraft(element.value, element.selectionStart ?? element.value.length);
  } else {
    emit('content-change', element.value);
  }
}

function handleLineEndingChange(value: LineEnding): void {
  emit('line-ending-change', value);
}

function handleTargetChange(value: string): void {
  emit('target-change', sendTargetFromKey(value));
}

function handleAutoSendToggle(event: Event): void {
  emit('auto-send-toggle', (event.target as HTMLInputElement).checked);
}

function handleAutoSendInterval(event: Event): void {
  const parsed = Number((event.target as HTMLInputElement).value);
  if (Number.isFinite(parsed)) {
    emit('auto-send-interval-change', parsed);
  }
}

function handleScriptChange(value: string): void {
  if (value !== '') {
    emit('script-change', value);
  }
}

function handleScriptEnabledToggle(event: Event): void {
  emit('script-enabled-change', (event.target as HTMLInputElement).checked);
}

function requestSend(): void {
  if (props.isSending || !props.isOpen) {
    return;
  }
  emit('send');
}

// 顶栏切到 HEX 时，把已有发送内容也规范成大写+空格视图。
watch(
  () => props.format,
  (next, previous) => {
    if (next === 'hex' && previous !== 'hex' && props.content.trim() !== '') {
      emit('content-change', formatHexText(props.content));
    }
  },
);
</script>

<template>
  <section class="send-panel">
    <div class="panel-head send-head">
      <h3>发送</h3>
      <span class="send-meta">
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
        <label class="option option-target" v-tip="`发送目标：${targetText}`">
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
        <span class="format-tag" v-tip="`当前格式：${formatLabel(format)}`">
          {{ formatLabel(format) }}
        </span>
      </span>
    </div>

    <textarea
      ref="textareaRef"
      class="send-input"
      spellcheck="false"
      :value="content"
      :placeholder="placeholder"
      @input="handleInput"
      @compositionstart="handleCompositionStart"
      @compositionend="handleCompositionEnd"
      @keydown.ctrl.enter.prevent="requestSend"
      @keydown.meta.enter.prevent="requestSend"
    />

    <div class="send-footer">
      <div class="footer-row script-row">
        <span class="script-group">
          <button
            type="button"
            class="ghost small script-button"
            :class="{ active: scriptEnabled }"
            :disabled="!scriptAvailable"
            v-tip="
              scriptAvailable
                ? '管理脚本库：新建、编辑、删除、启用与切换当前脚本'
                : '转发模式下脚本不启用，请先关闭串口转发'
            "
            @click="emit('script-manage')"
          >
            脚本
          </button>
          <AppSelect
            class="script-select"
            compact
            :model-value="activeScriptId"
            :options="scriptOptions"
            :disabled="!scriptAvailable || scripts.length === 0"
            aria-label="当前脚本"
            @update:model-value="handleScriptChange"
          />
          <label
            class="script-enable"
            v-tip="scriptAvailable ? '启用或停止当前脚本（主界面直接启停）' : '转发模式下脚本不启用'"
          >
            <input
              type="checkbox"
              :checked="scriptEnabled"
              :disabled="!scriptAvailable || scripts.length === 0"
              aria-label="启用脚本"
              @change="handleScriptEnabledToggle"
            />
            启用
          </label>
          <span
            v-if="scriptRunning"
            class="script-running"
            v-tip="`脚本正在运行${scriptName ? `：${scriptName}` : ''}`"
          >
            ● 运行中
          </span>
        </span>

        <span class="footer-sep" aria-hidden="true" />

        <label class="auto-send" v-tip="'按固定间隔自动发送当前内容，关闭通道时自动停止'">
          <input
            type="checkbox"
            :checked="autoSendEnabled"
            aria-label="自动定时发送"
            @change="handleAutoSendToggle"
          />
          定时
        </label>
        <input
          class="interval-input"
          type="number"
          min="100"
          step="100"
          :value="autoSendIntervalMs"
          :disabled="!autoSendEnabled"
          aria-label="定时发送间隔（毫秒）"
          @change="handleAutoSendInterval"
        />
        <span class="interval-unit">ms</span>
        <span class="spacer" />
      </div>

      <div class="footer-row submit-row">
        <span v-if="error" class="error submit-status" v-tip="error">{{ error }}</span>
        <span v-else-if="info" class="send-info submit-status" v-tip="info">{{ info }}</span>
        <span v-else-if="!isOpen" class="muted submit-status">通道未打开</span>
        <span v-else class="spacer" />
        <button class="primary send-button" :disabled="isSending || !isOpen" @click="requestSend">
          {{ isSending ? '发送中…' : '发送（Ctrl+Enter）' }}
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.send-panel {
  display: flex;
  flex: 0 0 214px;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--color-border);
}

.send-head {
  gap: var(--space-2);
  padding: 4px var(--space-2);
  border-bottom: 1px solid var(--color-border);
}

.send-meta {
  display: flex;
  flex: 1;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2);
  min-width: 0;
}

.send-input {
  flex: 1;
  min-height: 56px;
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
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 4px var(--space-2) 6px;
  border-top: 1px solid var(--color-border);
}

.footer-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}

.footer-sep {
  flex: none;
  width: 1px;
  height: 14px;
  background: var(--color-border);
}

.submit-row {
  min-height: 24px;
}

.format-tag {
  flex: none;
}

.option {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.ending-select {
  width: 64px;
}

.option-target {
  flex: 1;
  min-width: 120px;
  max-width: 260px;
}

.target-select {
  flex: 1;
  min-width: 0;
}

.script-group {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 4px;
}

.script-select {
  width: 92px;
}

.script-running {
  color: var(--color-success);
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.script-enable {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 3px;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.auto-send {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 4px;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  white-space: nowrap;
}

.interval-input {
  flex: none;
  width: 72px;
  padding: 2px 4px;
  font-family: var(--font-mono);
  font-size: var(--font-size-small);
}

.interval-unit {
  flex: none;
  margin-left: -2px;
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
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

.send-button {
  flex: none;
}
</style>
