<script setup lang="ts">
import { computed } from 'vue';
import AppSelect from './AppSelect.vue';
import type { SelectOption } from './select';
import type { CommandGroup, CommandItem } from '../types/ipc';
import { summariseContent } from '../utils/format';

const props = defineProps<{
  groups: CommandGroup[];
  activeGroupId: number | null;
  isOpen: boolean;
  /** 配置目录不可写时提示指令仅本次有效。 */
  persistenceEnabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'select-group', id: number): void;
  (event: 'fill', item: CommandItem): void;
  (event: 'send', item: CommandItem): void;
  (event: 'edit'): void;
}>();

const groupOptions = computed<SelectOption<number>[]>(() =>
  props.groups.map((group) => ({
    value: group.id,
    label: `${group.name}（${group.items.length}）`,
  })),
);

const activeGroup = computed<CommandGroup | null>(() => {
  const id = props.activeGroupId;
  return (
    props.groups.find((group) => group.id === id) ??
    props.groups[0] ??
    null
  );
});

const items = computed<CommandItem[]>(() => activeGroup.value?.items ?? []);

function handleGroupChange(id: number): void {
  emit('select-group', id);
}

function fill(item: CommandItem): void {
  emit('fill', item);
}

function sendNow(item: CommandItem, event: MouseEvent): void {
  if (!props.isOpen) {
    return;
  }
  emit('send', item);
  // 鼠标点击后主动失焦，否则按钮和整行会因 focus-within 一直保持高亮。
  // 键盘触发（detail === 0）保留焦点，方便继续操作。
  if (event.detail > 0) {
    (event.currentTarget as HTMLButtonElement | null)?.blur();
  }
}
</script>

<template>
  <section class="command-panel">
    <div class="panel-head">
      <h3>常用指令 <span class="count">{{ groups.length }} 组</span></h3>
      <button class="ghost small has-icon" @click="emit('edit')">
        <span class="icon icon-pen-to-square" aria-hidden="true" />
        编辑
      </button>
    </div>

    <div v-if="groups.length > 0" class="group-row">
      <AppSelect
        class="group-select"
        compact
        :model-value="activeGroup?.id ?? activeGroupId ?? 0"
        :options="groupOptions"
        aria-label="指令分组"
        @update:model-value="handleGroupChange"
      />
      <span class="group-count">{{ items.length }} 条</span>
    </div>

    <p v-if="groups.length === 0" class="muted empty">暂无常用指令</p>
    <p v-else-if="items.length === 0" class="muted empty">暂无指令</p>
    <ul v-else class="command-items">
      <li v-for="item in items" :key="item.id" class="command-row">
        <button type="button" class="command-main" @click="fill(item)">
          <span v-if="item.note" class="command-note">{{ item.note }}</span>
          <span class="command-text" :class="{ 'is-secondary': item.note }">
            {{ summariseContent(item.content) }}
          </span>
        </button>
        <button
          type="button"
          class="primary small quick-send"
          :disabled="!isOpen"
          :aria-label="`发送指令：${item.note || item.content}`"
          @click.stop="sendNow(item, $event)"
        >
          发送
        </button>
      </li>
    </ul>

    <p v-if="!persistenceEnabled" class="hint persist-warn">配置目录不可写，指令仅本次有效。</p>
  </section>
</template>

<style scoped>
.command-panel {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 4px;
  min-height: 0;
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.group-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}

.group-select {
  flex: 1;
  min-width: 0;
}

.group-count {
  flex: none;
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
}

.command-items {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow: auto;
  list-style: none;
}

.command-row {
  display: flex;
  align-items: stretch;
  gap: 2px;
  min-width: 0;
  /* 1~2px 内缩：整行高亮与文字之间留出呼吸空间，行宽不变。 */
  padding: 1px 2px;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
}

.command-row:hover,
.command-row:focus-within {
  border-color: var(--color-border);
  background: var(--color-panel-alt);
}

.command-main {
  display: grid;
  flex: 1;
  gap: 1px;
  min-width: 0;
  padding: 4px var(--space-2);
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  text-align: left;
}

/* 整行高亮只由 .command-row 负责：按钮自身悬停时保持透明，
   否则会吃到全局 button:hover 的底色，出现左半截亮一档的割裂。 */
.command-main:hover:not(:disabled) {
  background: transparent;
}

/* 有备注时：备注为主标题（大），指令内容降为副标题（小）。 */
.command-note {
  overflow: hidden;
  color: var(--color-text);
  font-size: var(--font-size-data);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.command-text {
  overflow: hidden;
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.command-text.is-secondary {
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
}

/* 提高选择器权重，压过全局 button:disabled 的 opacity，未 hover 时保持隐藏。 */
.command-row .quick-send {
  flex: none;
  align-self: center;
  margin-right: var(--space-2);
  opacity: 0;
  transition: opacity 0.08s linear;
}

/* 用 focus-visible 而不是 focus-within：鼠标点击后按钮会保持焦点，
   focus-within 会让它在移开鼠标后仍然显示。键盘聚焦仍能看到按钮。 */
.command-row:hover .quick-send,
.command-row .quick-send:focus-visible {
  opacity: 1;
}

/* 只有可见时才降低禁用态透明度，避免覆盖上面的隐藏规则。 */
.command-row:hover .quick-send:disabled,
.command-row .quick-send:disabled:focus-visible {
  opacity: 0.4;
}

.persist-warn,
.footnote {
  margin: 2px 0 0;
  padding-top: 3px;
  border-top: 1px solid var(--color-border);
}
</style>
