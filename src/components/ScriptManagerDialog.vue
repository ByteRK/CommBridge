<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import ModalDialog from './ModalDialog.vue';
import {
  createScript,
  deleteScript,
  saveScript,
  scriptDetail,
  scriptLibrary,
  setActiveScript,
  setScriptEnabled,
} from '../services/tauri/channelService';
import type { ScriptDetail, ScriptLibrary, ScriptState } from '../types/ipc';

const props = defineProps<{
  library: ScriptLibrary;
  state: ScriptState;
}>();

const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'library-change', library: ScriptLibrary): void;
}>();

const selectedId = ref('');
const detail = ref<ScriptDetail | null>(null);
const draftName = ref('');
const draftSource = ref('');
const draftInterval = ref(1000);
const dirty = ref(false);
const busy = ref(false);
const error = ref('');
const info = ref('');

const activeName = computed(
  () =>
    props.library.scripts.find((script) => script.id === props.library.activeId)?.name ?? '未选择',
);

const activeScript = computed(() =>
  props.library.scripts.find((script) => script.id === props.library.activeId),
);

function describeError(value: unknown): string {
  if (value instanceof Error) {
    return value.message;
  }
  if (typeof value === 'string') {
    return value;
  }
  return '未知错误';
}

function clampInterval(value: number): number {
  if (!Number.isFinite(value)) {
    return 1000;
  }
  return Math.min(600_000, Math.max(0, Math.round(value / 100) * 100));
}

function applyDetail(view: ScriptDetail): void {
  detail.value = view;
  selectedId.value = view.id;
  draftName.value = view.name;
  draftSource.value = view.source;
  draftInterval.value = view.intervalMs;
  dirty.value = false;
}

async function loadDetail(id: string): Promise<void> {
  busy.value = true;
  error.value = '';
  info.value = '';
  try {
    applyDetail(await scriptDetail(id));
  } catch (loadError) {
    error.value = describeError(loadError);
  } finally {
    busy.value = false;
  }
}

async function refreshLibrary(): Promise<void> {
  try {
    emit('library-change', await scriptLibrary());
  } catch (refreshError) {
    error.value = describeError(refreshError);
  }
}

async function saveCurrent(showInfo = true): Promise<boolean> {
  if (!detail.value) {
    return false;
  }
  if (draftName.value.trim() === '') {
    error.value = '请输入脚本名称';
    return false;
  }
  busy.value = true;
  error.value = '';
  info.value = '';
  try {
    const updated = await saveScript({
      id: detail.value.id,
      name: draftName.value.trim(),
      source: draftSource.value,
      intervalMs: clampInterval(draftInterval.value),
    });
    applyDetail(updated);
    await refreshLibrary();
    if (showInfo) {
      info.value = '已保存并应用';
    }
    return true;
  } catch (saveError) {
    error.value = describeError(saveError);
    return false;
  } finally {
    busy.value = false;
  }
}

async function selectScript(id: string): Promise<void> {
  if (busy.value || id === selectedId.value) {
    return;
  }
  if (dirty.value && detail.value) {
    const saved = await saveCurrent(false);
    if (!saved) {
      return;
    }
  }
  await loadDetail(id);
}

async function handleCreate(): Promise<void> {
  if (dirty.value && detail.value) {
    const saved = await saveCurrent(false);
    if (!saved) {
      return;
    }
  }
  busy.value = true;
  error.value = '';
  info.value = '';
  try {
    const created = await createScript({ name: '新脚本', source: '', intervalMs: 1000 });
    await refreshLibrary();
    applyDetail(created);
    info.value = '已新建，编辑后点“保存并应用”';
  } catch (createError) {
    error.value = describeError(createError);
  } finally {
    busy.value = false;
  }
}

async function handleDelete(): Promise<void> {
  if (!detail.value || props.library.scripts.length <= 1) {
    return;
  }
  if (!window.confirm(`删除脚本「${detail.value.name}」？`)) {
    return;
  }
  busy.value = true;
  error.value = '';
  try {
    const library = await deleteScript(detail.value.id);
    emit('library-change', library);
    const next = library.activeId || library.scripts[0]?.id || '';
    if (next !== '') {
      await loadDetail(next);
    } else {
      detail.value = null;
      selectedId.value = '';
    }
  } catch (deleteError) {
    error.value = describeError(deleteError);
  } finally {
    busy.value = false;
  }
}

async function handleSetActive(): Promise<void> {
  if (!detail.value) {
    return;
  }
  if (dirty.value) {
    const saved = await saveCurrent(false);
    if (!saved) {
      return;
    }
  }
  busy.value = true;
  error.value = '';
  try {
    emit('library-change', await setActiveScript(detail.value.id));
    info.value = '已设为当前脚本';
  } catch (activeError) {
    error.value = describeError(activeError);
  } finally {
    busy.value = false;
  }
}

async function handleEnabledChange(event: Event): Promise<void> {
  const target = event.target as HTMLInputElement | null;
  const enabled = target?.checked ?? false;
  if (enabled && dirty.value) {
    const saved = await saveCurrent(false);
    if (!saved) {
      if (target) {
        target.checked = false;
      }
      return;
    }
  }
  busy.value = true;
  error.value = '';
  try {
    emit('library-change', await setScriptEnabled(enabled));
    info.value = enabled ? '已启用脚本' : '已停止脚本';
  } catch (enabledError) {
    error.value = describeError(enabledError);
    if (target) {
      target.checked = props.library.enabled;
    }
  } finally {
    busy.value = false;
  }
}

function markDirty(): void {
  dirty.value = true;
  info.value = '';
}

function handleClose(): void {
  if (dirty.value && !window.confirm('有未保存的修改，确定关闭？')) {
    return;
  }
  emit('close');
}

onMounted(() => {
  const initial = props.library.activeId || props.library.scripts[0]?.id || '';
  if (initial !== '') {
    void loadDetail(initial);
  }
});
</script>

<template>
  <ModalDialog
    title="脚本管理"
    subtitle="Rhai · 仅非转发模式"
    :width="900"
    @close="handleClose"
  >
    <div class="manager">
      <aside class="script-list">
        <div class="list-head">
          <span>脚本库</span>
          <button type="button" class="ghost small" :disabled="busy" @click="handleCreate">
            新建
          </button>
        </div>
        <ul>
          <li v-for="script in library.scripts" :key="script.id">
            <button
              type="button"
              class="script-row"
              :class="{ active: script.id === selectedId }"
              :disabled="busy"
              @click="selectScript(script.id)"
            >
              <span class="row-name">
                {{ script.name }}
                <span v-if="script.id === library.activeId" class="row-tag">当前</span>
              </span>
              <span class="row-meta">
                {{ script.intervalMs }} ms
                <span v-if="state.running && script.id === library.activeId" class="row-running">
                  ● 运行中
                </span>
              </span>
            </button>
          </li>
        </ul>
      </aside>

      <section v-if="detail" class="editor">
        <div class="editor-head">
          <label class="check-row">
            <input
              type="checkbox"
              :checked="library.enabled"
              :disabled="busy"
              @change="handleEnabledChange"
            />
            启用脚本
          </label>
          <span v-if="state.running" class="running-badge">
            ● 运行中{{ state.name ? `：${state.name}` : '' }}
          </span>
          <span v-else class="muted">未运行 · 当前脚本：{{ activeName }}</span>
          <span class="spacer" />
          <button
            type="button"
            class="ghost small"
            :disabled="busy || activeScript?.id === detail.id"
            @click="handleSetActive"
          >
            设为当前脚本
          </button>
        </div>

        <div class="fields">
          <label class="field">
            <span class="label">名称</span>
            <input v-model="draftName" type="text" maxlength="80" :disabled="busy" @input="markDirty" />
          </label>
          <label class="field interval-field">
            <span class="label">定时间隔 (ms)</span>
            <input
              v-model.number="draftInterval"
              type="number"
              min="0"
              max="600000"
              step="100"
              :disabled="busy"
              @input="markDirty"
            />
          </label>
        </div>

        <p class="path muted">data/scripts/{{ detail.id }}.rhai</p>

        <textarea
          v-model="draftSource"
          class="editor-area"
          rows="18"
          spellcheck="false"
          aria-label="Rhai 脚本源码"
          :disabled="busy"
          @input="markDirty"
        />

        <p class="hint">
          钩子：<code>on_open()</code>、<code>on_rx(conn_id, data)</code>、
          <code>on_timer()</code>。函数：<code>send</code>/<code>send_to</code>、
          <code>send_hex</code>/<code>send_text</code>、<code>match_prefix</code>、
          <code>match_exact</code>、<code>contains_hex</code>、<code>state_set</code>、
          <code>state_get</code>、<code>print</code>、<code>now_ms</code>。
        </p>

        <p v-if="error" class="error" v-tip="error">{{ error }}</p>
        <p v-else-if="info" class="info">{{ info }}</p>
      </section>

      <p v-else class="muted empty">脚本库为空，请新建脚本。</p>
    </div>

    <template #footer>
      <button
        type="button"
        class="danger small"
        :disabled="busy || !detail || library.scripts.length <= 1"
        @click="handleDelete"
      >
        删除
      </button>
      <span class="spacer" />
      <button type="button" class="ghost" :disabled="busy" @click="handleClose">关闭</button>
      <button type="button" class="primary" :disabled="busy || !detail" @click="saveCurrent(true)">
        {{ busy ? '处理中…' : '保存并应用' }}
      </button>
    </template>
  </ModalDialog>
</template>

<style scoped>
.manager {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: var(--space-3);
  min-height: 420px;
}

.script-list {
  display: flex;
  flex-direction: column;
  min-width: 0;
  border-right: 1px solid var(--color-border);
  padding-right: var(--space-2);
}

.list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.script-list ul {
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  overflow: auto;
}

.script-row {
  display: grid;
  gap: 2px;
  width: 100%;
  padding: 5px 6px;
  border: 1px solid transparent;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text);
  text-align: left;
  cursor: pointer;
}

.script-row:hover {
  background: var(--color-hover);
}

.script-row.active {
  border-color: var(--color-accent);
  background: rgba(74, 158, 255, 0.1);
}

.row-name {
  overflow: hidden;
  font-size: var(--font-size-caption);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-tag {
  margin-left: 4px;
  padding: 0 4px;
  border: 1px solid var(--color-accent);
  border-radius: var(--radius-xs);
  color: var(--color-accent);
  font-size: var(--font-size-2xs);
}

.row-meta {
  display: flex;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

.row-running {
  color: var(--color-success);
}

.editor {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
}

.editor-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}

.check-row {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text);
  font-size: var(--font-size-small);
}

.running-badge {
  color: var(--color-success);
  font-size: var(--font-size-small);
  font-weight: 600;
}

.fields {
  display: flex;
  gap: var(--space-2);
}

.fields .field {
  flex: 1;
}

.interval-field {
  flex: 0 0 150px;
}

.path {
  margin: 0;
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

.editor-area {
  width: 100%;
  min-height: 300px;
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

.editor-area:focus {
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
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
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

.empty {
  align-self: center;
  justify-self: center;
}
</style>
