<script setup lang="ts">
import { computed, nextTick, ref } from 'vue';
import ModalDialog from './ModalDialog.vue';
import type { CommandGroup, CommandItem } from '../types/ipc';

const props = defineProps<{
  groups: CommandGroup[];
  persistenceEnabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'save', groups: CommandGroup[]): void;
}>();

function cloneGroups(groups: CommandGroup[]): CommandGroup[] {
  return groups.map((group) => ({
    id: group.id,
    name: group.name,
    items: group.items.map((item) => ({ ...item })),
  }));
}

function maxId(groups: CommandGroup[]): number {
  let max = 0;
  for (const group of groups) {
    max = Math.max(max, group.id);
    for (const item of group.items) {
      max = Math.max(max, item.id);
    }
  }
  return max;
}

const draft = ref<CommandGroup[]>(cloneGroups(props.groups));
const selectedGroupId = ref<number | null>(draft.value[0]?.id ?? null);
let nextId = maxId(draft.value) + 1;

const selectedGroup = computed<CommandGroup | null>(() => {
  const id = selectedGroupId.value;
  return draft.value.find((group) => group.id === id) ?? draft.value[0] ?? null;
});

const items = computed<CommandItem[]>(() => selectedGroup.value?.items ?? []);

function selectGroup(id: number): void {
  selectedGroupId.value = id;
}

function addGroup(): void {
  const id = nextId;
  nextId += 1;
  draft.value.push({ id, name: `分组 ${draft.value.length + 1}`, items: [] });
  selectedGroupId.value = id;
}

function removeSelectedGroup(): void {
  const group = selectedGroup.value;
  if (!group) {
    return;
  }
  draft.value = draft.value.filter((item) => item.id !== group.id);
  selectedGroupId.value = draft.value[0]?.id ?? null;
}

function moveSelectedGroup(delta: number): void {
  const group = selectedGroup.value;
  if (!group) {
    return;
  }
  const index = draft.value.findIndex((item) => item.id === group.id);
  const target = index + delta;
  if (index < 0 || target < 0 || target >= draft.value.length) {
    return;
  }
  const copy = draft.value.slice();
  const [moved] = copy.splice(index, 1);
  if (moved) {
    copy.splice(target, 0, moved);
  }
  draft.value = copy;
}

function addItem(): void {
  const group = selectedGroup.value;
  if (!group) {
    return;
  }
  const id = nextId;
  nextId += 1;
  group.items.push({ id, content: '', note: '' });
  void nextTick(() => {
    const element = document.querySelector<HTMLTextAreaElement>(
      `textarea[data-item-content="${id}"]`,
    );
    element?.focus();
  });
}

function removeItem(item: CommandItem): void {
  const group = selectedGroup.value;
  if (!group) {
    return;
  }
  group.items = group.items.filter((candidate) => candidate.id !== item.id);
}

function moveItem(item: CommandItem, delta: number): void {
  const group = selectedGroup.value;
  if (!group) {
    return;
  }
  const index = group.items.findIndex((candidate) => candidate.id === item.id);
  const target = index + delta;
  if (index < 0 || target < 0 || target >= group.items.length) {
    return;
  }
  const [moved] = group.items.splice(index, 1);
  if (moved) {
    group.items.splice(target, 0, moved);
  }
}

function normalise(): CommandGroup[] {
  return draft.value.map((group, groupIndex) => ({
    id: group.id,
    name: group.name.trim() || `分组 ${groupIndex + 1}`,
    items: group.items
      .filter((item) => item.content.trim() !== '')
      .map((item) => ({
        id: item.id,
        content: item.content,
        note: item.note.trim(),
      })),
  }));
}

function save(): void {
  emit('save', normalise());
  emit('close');
}
</script>

<template>
  <ModalDialog
    title="编辑常用指令"
    :width="1080"
    :height="680"
    resizable
    :min-width="720"
    :min-height="480"
    @close="emit('close')"
  >
    <div class="dialog-body">
      <div class="editor">
        <aside class="group-column">
          <div class="list-head">
            <span class="list-title">分组 <span class="count">{{ draft.length }}</span></span>
            <button type="button" class="ghost small has-icon" @click="addGroup">
              <span class="icon icon-plus" aria-hidden="true" />
              新增分组
            </button>
          </div>
          <ul v-if="draft.length > 0" class="group-list">
            <li v-for="group in draft" :key="group.id">
              <button
                type="button"
                class="group-item"
                :class="{ active: group.id === selectedGroup?.id }"
                @click="selectGroup(group.id)"
              >
                <span class="group-name">{{ group.name || '未命名分组' }}</span>
                <span class="group-size">{{ group.items.length }}</span>
              </button>
            </li>
          </ul>
          <p v-else class="muted empty">还没有分组</p>

          <div class="move-row">
            <button
              type="button"
              class="ghost small"
              :disabled="!selectedGroup"
              aria-label="分组上移"
              @click="moveSelectedGroup(-1)"
            >
              <span class="icon icon-arrow-up" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="ghost small"
              :disabled="!selectedGroup"
              aria-label="分组下移"
              @click="moveSelectedGroup(1)"
            >
              <span class="icon icon-arrow-down" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="danger small"
              :disabled="!selectedGroup"
              @click="removeSelectedGroup"
            >
              删除
            </button>
          </div>
        </aside>

        <section class="item-column">
          <template v-if="selectedGroup">
            <label class="field">
              <span class="label">分组名称</span>
              <input v-model="selectedGroup.name" type="text" placeholder="例如：初始化 / 查询 / 测试" />
            </label>

            <div class="column-head">
              <span>指令</span>
              <button type="button" class="ghost small has-icon" @click="addItem">
                <span class="icon icon-plus" aria-hidden="true" />
                新增指令
              </button>
            </div>

            <p v-if="items.length === 0" class="muted empty">暂无指令</p>
            <div v-else class="item-list">
              <article v-for="(item, index) in items" :key="item.id" class="card item-card">
                <div class="item-head">
                  <span class="item-index">#{{ index + 1 }}</span>
                  <input
                    v-model="item.note"
                    class="note-input"
                    type="text"
                    placeholder="备注（可选），例如：回显测试"
                    aria-label="指令备注"
                  />
                  <button
                    type="button"
                    class="ghost small"
                    :disabled="index === 0"
                    aria-label="指令上移"
                    @click="moveItem(item, -1)"
                  >
                    <span class="icon icon-arrow-up" aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    class="ghost small"
                    :disabled="index === items.length - 1"
                    aria-label="指令下移"
                    @click="moveItem(item, 1)"
                  >
                    <span class="icon icon-arrow-down" aria-hidden="true" />
                  </button>
                  <button type="button" class="danger small" @click="removeItem(item)">
                    删除
                  </button>
                </div>
                <textarea
                  v-model="item.content"
                  class="content-input"
                  :data-item-content="item.id"
                  rows="2"
                  spellcheck="false"
                  aria-label="指令内容"
                  placeholder="指令内容，例如：AA BB CC 或 AT+RESET"
                />
              </article>
            </div>
          </template>
          <p v-else class="muted empty">先新增一个分组，再添加指令。</p>
        </section>
      </div>

      <p v-if="!persistenceEnabled" class="hint persistence">
        配置目录不可写，本次编辑的指令仅在当前运行期间有效。
      </p>
    </div>

    <template #footer>
      <span class="spacer" />
      <button type="button" class="ghost" @click="emit('close')">取消</button>
      <button type="button" class="primary" @click="save">保存</button>
    </template>
  </ModalDialog>
</template>

<style scoped>
/* 弹窗内容 = 编辑网格 + 可选提示；跟随弹窗高度（resizable）伸缩。 */
.dialog-body {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  height: 100%;
  min-height: 0;
}

/* 与 ScriptManagerDialog 的 .manager 同一套：220px 左列 + 右侧可伸缩编辑区。 */
.editor {
  display: grid;
  flex: 1 1 auto;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: var(--space-3);
  height: 100%;
  min-height: 360px;
}

.group-column {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding-right: var(--space-2);
  border-right: 1px solid var(--color-border);
}

/* 列表头：12px / 600 标题 + 右侧 ghost small 操作，蓝本见 ScriptManagerDialog。 */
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

.group-list {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}

/* 列表行与 .script-row 同参数：5px 6px / radius-xs / hover 单底色 / active 强调边框。 */
.group-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-1);
  width: 100%;
  padding: 5px 6px;
  border: 1px solid transparent;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--color-text);
  text-align: left;
  cursor: pointer;
}

.group-item:hover {
  background: var(--color-hover);
}

.group-item.active {
  border-color: var(--color-accent);
  background: var(--color-accent-soft);
}

.group-name {
  overflow: hidden;
  font-size: var(--font-size-caption);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.group-size {
  flex: none;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

/* 列底只保留分组操作行，新增分组已上移到列表头。 */
.move-row {
  display: flex;
  gap: var(--space-1);
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.move-row button {
  flex: 1;
}

/* 编辑区头部与 ScriptManagerDialog 的 .editor-head 同参数：12px / min-height 24px。 */
.column-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  min-height: 24px;
  color: var(--color-text);
  font-size: var(--font-size-caption);
}

.column-head > span {
  font-weight: 600;
}

.item-column {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
  min-height: 0;
}

.field input,
.field textarea {
  width: 100%;
  min-width: 0;
}

.content-input {
  width: 100%;
  min-width: 0;
  resize: vertical;
  font-family: var(--font-mono);
  font-size: var(--font-size-caption);
  line-height: 1.5;
}

.item-list {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-2);
  min-height: 0;
  padding-right: 2px;
  overflow: auto;
}

.item-card {
  display: grid;
  gap: 6px;
  padding: 6px var(--space-2);
}

.item-head {
  display: flex;
  align-items: center;
  gap: 4px;
}

.item-index {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

/* 备注升为卡片标题行：与列表里的「备注为主、指令为辅」保持一致，并省掉两行标签。 */
.note-input {
  flex: 1;
  min-width: 0;
  padding: 2px 6px;
  font-size: var(--font-size-small);
}

.persistence {
  margin: 0;
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}
</style>
