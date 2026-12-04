<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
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
import { formatHexDraft, formatHexText, hasNonHexCharacters } from '../utils/hex';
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
  /** HEX 内容非法（奇数字符/非法字符）时禁用发送。 */
  contentInvalid: boolean;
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

/** 输入被拒绝时的短提示（几秒后自动消失），完整说明放在 tooltip 里。 */
const HEX_HINT_TEXT = '仅可输入 0-9 / A-F 与空白';
const HEX_HINT_DETAIL = `${HEX_HINT_TEXT}；含其他字符的整段输入或粘贴会被整体拒绝`;
const HEX_NEWLINE_HINT = 'HEX 模式不支持换行';
const HEX_NEWLINE_DETAIL = '按 Enter 不会插入换行；粘贴进来的多行 HEX 仍保留原有分行';
const hexHint = ref('');
const hexHintDetail = ref('');
let hexHintTimer: number | null = null;

function clearHexHint(): void {
  if (hexHintTimer !== null) {
    window.clearTimeout(hexHintTimer);
    hexHintTimer = null;
  }
  if (hexHint.value !== '') {
    hexHint.value = '';
  }
  if (hexHintDetail.value !== '') {
    hexHintDetail.value = '';
  }
}

function showHexHint(text = HEX_HINT_TEXT, detail = HEX_HINT_DETAIL): void {
  hexHint.value = text;
  hexHintDetail.value = detail;
  if (hexHintTimer !== null) {
    window.clearTimeout(hexHintTimer);
  }
  hexHintTimer = window.setTimeout(() => {
    hexHintTimer = null;
    hexHint.value = '';
    hexHintDetail.value = '';
  }, 2600);
}

interface HexSnapshot {
  text: string;
  start: number;
  end: number;
}

/**
 * HEX 模式自己维护撤销栈：格式化会整段改写 value，浏览器原生历史只保留
 * 一步（实测第二次 Ctrl+Z 已无内容可退），因此按每次输入前的快照回放。
 */
const HEX_HISTORY_LIMIT = 200;
const HEX_HISTORY_CHAR_BUDGET = 1_000_000;
const undoStack: HexSnapshot[] = [];
const redoStack: HexSnapshot[] = [];
let undoChars = 0;
let pendingSnapshot: HexSnapshot | null = null;

function snapshotOf(element: HTMLTextAreaElement): HexSnapshot {
  return {
    text: element.value,
    start: element.selectionStart ?? 0,
    end: element.selectionEnd ?? 0,
  };
}

function resetHexHistory(): void {
  undoStack.length = 0;
  redoStack.length = 0;
  undoChars = 0;
  pendingSnapshot = null;
}

function pushUndo(snapshot: HexSnapshot): void {
  undoStack.push(snapshot);
  undoChars += snapshot.text.length;
  while (
    undoStack.length > HEX_HISTORY_LIMIT ||
    (undoChars > HEX_HISTORY_CHAR_BUDGET && undoStack.length > 1)
  ) {
    const removed = undoStack.shift();
    undoChars -= removed?.text.length ?? 0;
  }
  redoStack.length = 0;
}

function pushRedo(snapshot: HexSnapshot): void {
  redoStack.push(snapshot);
  if (redoStack.length > HEX_HISTORY_LIMIT) {
    redoStack.shift();
  }
}

function applyHexSnapshot(snapshot: HexSnapshot): void {
  const element = textareaRef.value;
  if (!element) {
    return;
  }
  const scrollTop = element.scrollTop;
  element.focus();
  element.value = snapshot.text;
  element.setSelectionRange(snapshot.start, snapshot.end);
  element.scrollTop = scrollTop;
  pendingSnapshot = null;
  clearHexHint();
  if (snapshot.text !== props.content) {
    emit('content-change', snapshot.text);
  }
}

function undoHexEdit(): void {
  const previous = undoStack.pop();
  if (!previous) {
    return;
  }
  undoChars -= previous.text.length;
  const element = textareaRef.value;
  if (element) {
    pushRedo(snapshotOf(element));
  }
  applyHexSnapshot(previous);
}

function redoHexEdit(): void {
  const next = redoStack.pop();
  if (!next) {
    return;
  }
  const element = textareaRef.value;
  if (element) {
    const current = snapshotOf(element);
    undoStack.push(current);
    undoChars += current.text.length;
  }
  applyHexSnapshot(next);
}

/** HEX 模式下接管回车与撤销/重做，避免落到原生行为。 */
function handleKeydown(event: KeyboardEvent): void {
  if (props.format !== 'hex' || composing || event.isComposing) {
    return;
  }
  if (event.key === 'Enter' && !event.ctrlKey && !event.metaKey) {
    event.preventDefault();
    showHexHint(HEX_NEWLINE_HINT, HEX_NEWLINE_DETAIL);
    return;
  }
  if (!(event.ctrlKey || event.metaKey)) {
    return;
  }
  const key = event.key.toLowerCase();
  if (key === 'z' && !event.shiftKey) {
    event.preventDefault();
    undoHexEdit();
    return;
  }
  if (key === 'y' || (key === 'z' && event.shiftKey)) {
    event.preventDefault();
    redoHexEdit();
  }
}

/** 在 DOM 变更前记录快照；只靠 input 事件拿不到编辑前的光标/选区。 */
function handleBeforeInput(event: InputEvent): void {
  if (props.format !== 'hex' || composing) {
    return;
  }
  if (event.inputType === 'historyUndo' || event.inputType === 'historyRedo') {
    return;
  }
  const element = textareaRef.value;
  if (!element) {
    return;
  }
  // 输入/粘贴阶段直接拦截非法字符；整段插入要么全收、要么全拒，
  // 避免把 "0xAA" 过滤成 "0AA" 这类看似合法的错误字节。
  if (
    event.inputType.startsWith('insert') &&
    event.data !== null &&
    hasNonHexCharacters(event.data)
  ) {
    if (event.cancelable) {
      event.preventDefault();
      showHexHint();
      return;
    }
    // 少数不可取消的插入：先留快照，交给 input 阶段整体回退。
    pendingSnapshot = snapshotOf(element);
    return;
  }
  clearHexHint();
  pendingSnapshot = snapshotOf(element);
}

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

/**
 * HEX 模式下实时规范化：大写 + 每字节空格，并映射光标/选区。
 *
 * 这里同步写回 textarea，而不是等 Vue 重新渲染后再定位：格式化结果可能
 * 与模型里的字符串相同（例如刚输入的尾部空格被丢弃），此时 Vue 不会重绘，
 * 延迟定位会把 DOM 留在未规范化状态，后续输入就会与模型错位。
 */
function applyHexDraft(value: string, start: number, end = start): void {
  if (
    pendingSnapshot !== null &&
    hasNonHexCharacters(value) &&
    !hasNonHexCharacters(pendingSnapshot.text)
  ) {
    // 输入法组合提交等无法在 beforeinput 取消的路径：整体回退本次输入。
    applyHexSnapshot(pendingSnapshot);
    showHexHint();
    return;
  }
  const draft = formatHexDraft(value, start, end);
  const element = textareaRef.value;
  if (element) {
    const scrollTop = element.scrollTop;
    const scrollLeft = element.scrollLeft;
    const valueChanged = element.value !== draft.text;
    if (valueChanged) {
      element.value = draft.text;
    }
    if (
      element.selectionStart !== draft.selectionStart ||
      element.selectionEnd !== draft.selectionEnd
    ) {
      element.setSelectionRange(draft.selectionStart, draft.selectionEnd);
    }
    if (valueChanged) {
      // 直接赋值 value 会把滚动位置重置到 0；光标在末尾时跟到末尾，其余保持原状。
      element.scrollTop =
        element.selectionEnd === draft.text.length ? element.scrollHeight : scrollTop;
      element.scrollLeft = scrollLeft;
    }
  }
  if (pendingSnapshot) {
    if (pendingSnapshot.text !== draft.text) {
      pushUndo(pendingSnapshot);
    }
    pendingSnapshot = null;
  }
  clearHexHint();
  if (draft.text !== props.content) {
    emit('content-change', draft.text);
  }
}

function handleInput(event: Event): void {
  const element = event.target as HTMLTextAreaElement;
  if (props.format === 'hex' && !composing) {
    const start = element.selectionStart ?? element.value.length;
    applyHexDraft(element.value, start, element.selectionEnd ?? start);
    return;
  }
  if (props.format !== 'hex') {
    pendingSnapshot = null;
  }
  emit('content-change', element.value);
}

function handleCompositionStart(): void {
  composing = true;
  if (props.format === 'hex') {
    const element = textareaRef.value;
    pendingSnapshot = element ? snapshotOf(element) : null;
  }
}

function handleCompositionEnd(event: CompositionEvent): void {
  composing = false;
  const element = event.target as HTMLTextAreaElement;
  if (props.format === 'hex') {
    const start = element.selectionStart ?? element.value.length;
    applyHexDraft(element.value, start, element.selectionEnd ?? start);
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
  if (props.isSending || !props.isOpen || props.contentInvalid) {
    return;
  }
  emit('send');
}

// 顶栏切到 HEX 时，把已有发送内容也规范成大写+空格视图。
watch(
  () => props.format,
  (next, previous) => {
    clearHexHint();
    resetHexHistory();
    if (next === 'hex' && previous !== 'hex' && props.content.trim() !== '') {
      emit('content-change', formatHexText(props.content));
    }
  },
);

// 外部回填（常用指令等）会整体替换内容，旧的撤销快照不再适用。
watch(
  () => props.content,
  (next) => {
    const element = textareaRef.value;
    if (!element || element.value === next) {
      return;
    }
    clearHexHint();
    resetHexHistory();
  },
);

onBeforeUnmount(() => {
  if (hexHintTimer !== null) {
    window.clearTimeout(hexHintTimer);
    hexHintTimer = null;
  }
});
</script>

<template>
  <section class="send-panel">
    <div class="panel-head send-head">
      <h3>发送</h3>
      <span v-if="hexHint" class="head-status error hex-hint" v-tip="hexHintDetail">{{ hexHint }}</span>
      <span v-else-if="error" class="head-status error" v-tip="error">{{ error }}</span>
      <span v-else-if="info" class="head-status info" v-tip="info">{{ info }}</span>
      <span v-else-if="!isOpen" class="head-status muted">通道未打开</span>
      <span v-else class="head-status" />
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
      @beforeinput="handleBeforeInput"
      @compositionstart="handleCompositionStart"
      @compositionend="handleCompositionEnd"
      @keydown="handleKeydown"
      @keydown.ctrl.enter.prevent="requestSend"
      @keydown.meta.enter.prevent="requestSend"
    />

    <div class="send-footer">
      <span class="script-group">
          <button
            type="button"
            class="ghost small script-button"
            :class="{ active: scriptEnabled }"
            :disabled="!scriptAvailable"
            v-tip="
              scriptAvailable
                ? '管理脚本库'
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
            v-tip="scriptAvailable ? '启用或停止当前脚本' : '转发模式下脚本不启用'"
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
        <button
          class="primary send-button"
          :disabled="isSending || !isOpen || contentInvalid"
          @click="requestSend"
        >
          {{ isSending ? '发送中…' : '发送（Ctrl+Enter）' }}
        </button>
    </div>
  </section>
</template>

<style scoped>
.send-panel {
  display: flex;
  flex: 0 0 200px;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--color-border);
}

.send-head {
  gap: var(--space-2);
  padding: 4px var(--space-2);
  border-bottom: 1px solid var(--color-border);
}

.head-status {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  font-size: var(--font-size-small);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.head-status.error {
  color: var(--color-danger);
}

.head-status.info {
  color: var(--color-success);
}

.head-status.muted {
  color: var(--color-text-muted);
}

.send-meta {
  display: flex;
  flex: none;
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
  align-items: center;
  gap: var(--space-2);
  min-height: 30px;
  padding: 3px var(--space-2) 5px;
  border-top: 1px solid var(--color-border);
}

.footer-sep {
  flex: none;
  width: 1px;
  height: 14px;
  background: var(--color-border);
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

.send-button {
  flex: none;
}
</style>
