<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import ModalDialog from './ModalDialog.vue';
import ScriptEditor from './ScriptEditor.vue';
import ScriptGuide from './ScriptGuide.vue';
import {
  createScript,
  deleteScript,
  moveScript,
  saveScript,
  scriptDetail,
  scriptLibrary,
  setActiveScript,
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
const guideVisible = ref(false);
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

/** 当前选中脚本在列表中的位置，用于上下移按钮的可用状态。 */
const selectedIndex = computed(() =>
  props.library.scripts.findIndex((script) => script.id === selectedId.value),
);
const canMoveUp = computed(() => selectedIndex.value > 0 && !busy.value);
const canMoveDown = computed(
  () => selectedIndex.value >= 0 && selectedIndex.value < props.library.scripts.length - 1 && !busy.value,
);

function describeError(value: unknown): string {
  if (value instanceof Error) {
    return value.message;
  }
  if (typeof value === 'string') {
    return value;
  }
  if (value !== null && typeof value === 'object' && 'message' in value) {
    return String((value as { message?: unknown }).message ?? value);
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

async function handleSave(): Promise<void> {
  guideVisible.value = false;
  await saveCurrent(true);
}

async function selectScript(id: string): Promise<void> {
  if (busy.value || id === selectedId.value) {
    return;
  }
  // 先回到编辑区，自动保存失败时错误才能被看到。
  guideVisible.value = false;
  if (dirty.value && detail.value) {
    const saved = await saveCurrent(false);
    if (!saved) {
      return;
    }
  }
  await loadDetail(id);
}

async function handleCreate(): Promise<void> {
  guideVisible.value = false;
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
    guideVisible.value = false;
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

async function handleMove(delta: number): Promise<void> {
  if (!detail.value || busy.value) {
    return;
  }
  busy.value = true;
  error.value = '';
  info.value = '';
  try {
    emit('library-change', await moveScript(detail.value.id, delta));
  } catch (moveError) {
    error.value = describeError(moveError);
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

function markDirty(): void {
  dirty.value = true;
  error.value = '';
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
    :width="1400"
    :height="900"
    resizable
    :min-width="720"
    :min-height="480"
    @close="handleClose"
  >
    <div class="manager">
      <aside class="script-list">
        <div class="list-head">
          <span class="list-title">脚本库 <span class="count">{{ library.scripts.length }}</span></span>
          <button type="button" class="ghost small has-icon" :disabled="busy" @click="handleCreate">
            <span class="icon icon-plus" aria-hidden="true" />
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
                <span class="row-title">{{ script.name }}</span>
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

        <div class="list-actions">
          <button
            type="button"
            class="ghost small"
            :disabled="!canMoveUp"
            aria-label="脚本上移"
            @click="handleMove(-1)"
          >
            <span class="icon icon-arrow-up" aria-hidden="true" />
          </button>
          <button
            type="button"
            class="ghost small"
            :disabled="!canMoveDown"
            aria-label="脚本下移"
            @click="handleMove(1)"
          >
            <span class="icon icon-arrow-down" aria-hidden="true" />
          </button>
          <button
            type="button"
            class="danger small"
            :disabled="busy || !detail || library.scripts.length <= 1"
            @click="handleDelete"
          >
            删除
          </button>
        </div>
      </aside>

      <ScriptGuide v-if="guideVisible && detail" @close="guideVisible = false" />

      <section v-if="detail" v-show="!guideVisible" class="editor">
        <div class="editor-head">
          <span v-if="state.running" class="running-badge">
            ● 运行中{{ state.name ? `：${state.name}` : '' }}
          </span>
          <span v-else class="muted">未运行 · 当前脚本：{{ activeName }}</span>
          <span class="spacer" />
          <button
            type="button"
            class="ghost small has-icon"
            @click="guideVisible = true"
          >
            <span class="icon icon-book-open" aria-hidden="true" />
            编写指引
          </button>
          <button
            type="button"
            class="ghost small"
            :disabled="busy || activeScript?.id === detail?.id"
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

        <p class="path muted">data/scripts/{{ detail?.id }}.rhai</p>

        <ScriptEditor v-model="draftSource" :disabled="busy" @change="markDirty" />

        <p class="hint">
          钩子：<code>on_open()</code>、<code>on_rx(conn_id, data)</code>、
          <code>on_timer()</code>。函数：<code>send</code>/<code>send_to</code>、
          <code>send_hex</code>/<code>send_text</code>、<code>match_prefix</code>、
          <code>match_exact</code>、<code>contains_hex</code>、<code>state_set</code>、
          <code>state_get</code>、<code>print</code>、<code>now_ms</code>。
        </p>

        <p v-if="error" class="error">{{ error }}</p>
        <p v-else-if="info" class="info">{{ info }}</p>
      </section>

      <p v-if="!detail" class="muted empty">脚本库为空，请新建脚本。</p>
    </div>

    <template #footer>
      <span class="spacer" />
      <button type="button" class="ghost" :disabled="busy" @click="handleClose">取消</button>
      <button type="button" class="primary" :disabled="busy || !detail" @click="handleSave">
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
  /* 跟随弹窗高度：列表与编辑区各自在内部滚动/伸缩。 */
  height: 100%;
  min-height: 0;
}

.script-list {
  display: flex;
  flex-direction: column;
  min-width: 0;
  /* 列表在弹窗内独立滚动：内容再多也不把弹窗撑高、遮住底部“当前”标签。 */
  min-height: 0;
  overflow: hidden;
  border-right: 1px solid var(--color-border);
  padding-right: var(--space-2);
}

/* 列表头：12px / 600 标题 + 右侧 ghost small 操作，与 CommandEditorDialog 同参数。 */
.list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  min-height: 24px;
  margin-bottom: var(--space-1);
  font-size: var(--font-size-caption);
}

.list-title {
  color: var(--color-text);
  font-weight: 600;
}

.script-list ul {
  list-style: none;
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow-y: auto;
}

.script-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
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
  background: var(--color-accent-soft);
}

/* 列表底部操作行：与 CommandEditorDialog 的 .move-row 同参数。 */
.list-actions {
  display: flex;
  flex: none;
  gap: var(--space-1);
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.list-actions button {
  flex: 1;
}

.row-name {
  display: flex;
  flex: 1;
  align-items: center;
  gap: 4px;
  min-width: 0;
  font-size: var(--font-size-caption);
}

.row-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-tag {
  flex: none;
  padding: 0 4px;
  border: 1px solid var(--color-accent);
  border-radius: var(--radius-xs);
  color: var(--color-accent);
  font-size: var(--font-size-2xs);
  line-height: 14px;
}

.row-meta {
  display: flex;
  flex: none;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  white-space: nowrap;
}

.row-running {
  color: var(--color-success);
}

.editor {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
  min-height: 0;
}

/* 编辑区头部与 CommandEditorDialog 的 .column-head 同参数：12px / min-height 24px。 */
.editor-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  min-height: 24px;
  font-size: var(--font-size-caption);
}

.running-badge {
  color: var(--color-success);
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
