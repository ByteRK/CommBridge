<script setup lang="ts">
import { ref, watch } from 'vue';
import ModalDialog from './ModalDialog.vue';

const props = defineProps<{
  source: string;
  enabled: boolean;
  intervalMs: number;
  path: string;
  error: string;
  info: string;
  busy: boolean;
}>();

const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'save', request: { source: string; enabled: boolean; intervalMs: number }): void;
}>();

const draftSource = ref(props.source);
const draftEnabled = ref(props.enabled);
const draftInterval = ref(props.intervalMs);

watch(
  () => props.source,
  (value) => {
    draftSource.value = value;
  },
);
watch(
  () => props.enabled,
  (value) => {
    draftEnabled.value = value;
  },
);
watch(
  () => props.intervalMs,
  (value) => {
    draftInterval.value = value;
  },
);

function clampInterval(value: number): number {
  if (!Number.isFinite(value)) {
    return 1000;
  }
  return Math.min(600_000, Math.max(0, Math.round(value / 100) * 100));
}

function handleSave(): void {
  emit('save', {
    source: draftSource.value,
    enabled: draftEnabled.value,
    intervalMs: clampInterval(draftInterval.value),
  });
}
</script>

<template>
  <ModalDialog
    title="发送脚本"
    subtitle="Rhai · 仅非转发模式"
    :width="760"
    @close="emit('close')"
  >
    <div class="script-dialog">
      <div class="top-row">
        <label class="check-row">
          <input v-model="draftEnabled" type="checkbox" :disabled="busy" />
          启用脚本
        </label>
        <label class="interval-row">
          定时器间隔 (ms)
          <input
            v-model.number="draftInterval"
            type="number"
            min="0"
            max="600000"
            step="100"
            :disabled="busy"
          />
          <span class="muted">0 = 不触发 on_timer</span>
        </label>
      </div>

      <p class="path muted" v-tip="path">{{ path }}</p>

      <textarea
        v-model="draftSource"
        class="editor"
        rows="20"
        spellcheck="false"
        aria-label="Rhai 脚本源码"
        :disabled="busy"
      />

      <p class="hint">
        钩子：<code>on_open()</code>、<code>on_rx(conn_id, data)</code>、
        <code>on_timer()</code>。函数：<code>send</code>/<code>send_to</code>、
        <code>send_hex</code>/<code>send_text</code>、<code>match_prefix</code>、
        <code>match_exact</code>、<code>contains_hex</code>、<code>state_set</code>、
        <code>state_get</code>、<code>print</code>、<code>now_ms</code>。脚本在独立线程运行，单次发送上限
        64 KiB、50 次/秒。
      </p>

      <p v-if="error" class="error" v-tip="error">{{ error }}</p>
      <p v-else-if="info" class="info">{{ info }}</p>
      <p v-else class="muted hint">
        保存时会先做语法检查；启用后打开非转发通道即生效，转发模式下不会启动。
      </p>
    </div>

    <template #footer>
      <span class="spacer" />
      <button type="button" class="ghost" :disabled="busy" @click="emit('close')">关闭</button>
      <button type="button" class="primary" :disabled="busy" @click="handleSave">
        {{ busy ? '保存中…' : '保存并应用' }}
      </button>
    </template>
  </ModalDialog>
</template>

<style scoped>
.script-dialog {
  display: grid;
  gap: var(--space-2);
}

.top-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}

.check-row {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text);
  font-size: var(--font-size-small);
}

.interval-row {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.interval-row input {
  width: 92px;
  font-family: var(--font-mono);
}

.path {
  margin: 0;
  overflow: hidden;
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.editor {
  width: 100%;
  min-height: 320px;
  padding: var(--space-2);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-bg);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-caption);
  line-height: 1.55;
  resize: vertical;
  tab-size: 4;
}

.editor:focus {
  outline: none;
  border-color: var(--color-accent);
}

.hint {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 1.6;
}

.hint code {
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  color: var(--color-text);
}

.error {
  margin: 0;
  color: var(--color-danger);
  font-size: var(--font-size-small);
  white-space: pre-wrap;
}

.info {
  margin: 0;
  color: var(--color-success);
  font-size: var(--font-size-small);
}
</style>
