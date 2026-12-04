<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue';
import type { SelectOption } from './select';

/**
 * 可输入的数字下拉：点击右侧箭头始终展示完整预置选项，也允许直接输入。
 * 用于串口波特率，避免原生 datalist 按已输入内容过滤、必须清空才能选其它值。
 */
const props = withDefaults(
  defineProps<{
    modelValue: number;
    options: readonly SelectOption<number>[];
    disabled?: boolean;
    ariaLabel?: string;
  }>(),
  {
    disabled: false,
    ariaLabel: '',
  },
);

const emit = defineEmits<{
  'update:modelValue': [value: number];
}>();

const uid = useId();
const listId = `app-combo-${uid}`;
const wrapperRef = ref<HTMLDivElement | null>(null);
const inputRef = ref<HTMLInputElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const open = ref(false);
const activeIndex = ref(-1);
const text = ref(String(props.modelValue));
const menuStyle = ref<Record<string, string>>({ left: '-9999px', top: '0px' });
let listening = false;

const selectedIndex = computed(() =>
  props.options.findIndex((option) => option.value === props.modelValue),
);

function syncText(value: number): void {
  text.value = String(value);
}

function positionMenu(): void {
  const wrapper = wrapperRef.value;
  const menu = menuRef.value;
  if (!wrapper || !menu) {
    return;
  }
  const rect = wrapper.getBoundingClientRect();
  if (
    rect.bottom < 0 ||
    rect.top > window.innerHeight ||
    rect.right < 0 ||
    rect.left > window.innerWidth
  ) {
    closeMenu();
    return;
  }
  const margin = 8;
  const menuWidth = Math.max(menu.offsetWidth, Math.round(rect.width));
  const menuHeight = menu.offsetHeight;
  let left = rect.left;
  if (left + menuWidth > window.innerWidth - margin) {
    left = window.innerWidth - menuWidth - margin;
  }
  left = Math.max(margin, left);
  let top = rect.bottom + 4;
  if (top + menuHeight > window.innerHeight - margin) {
    const above = rect.top - menuHeight - 4;
    top = above >= margin ? above : Math.max(margin, window.innerHeight - menuHeight - margin);
  }
  menuStyle.value = {
    left: `${Math.round(left)}px`,
    top: `${Math.round(top)}px`,
    minWidth: `${Math.round(rect.width)}px`,
  };
}

function startListening(): void {
  if (listening) {
    return;
  }
  listening = true;
  window.addEventListener('resize', positionMenu);
  window.addEventListener('scroll', handleWindowScroll, true);
  window.addEventListener('blur', closeMenu);
  document.addEventListener('pointerdown', handleDocumentPointerDown, true);
}

function stopListening(): void {
  if (!listening) {
    return;
  }
  listening = false;
  window.removeEventListener('resize', positionMenu);
  window.removeEventListener('scroll', handleWindowScroll, true);
  window.removeEventListener('blur', closeMenu);
  document.removeEventListener('pointerdown', handleDocumentPointerDown, true);
}

function isInsideControl(target: Node): boolean {
  return Boolean(wrapperRef.value?.contains(target) || menuRef.value?.contains(target));
}

function handleDocumentPointerDown(event: PointerEvent): void {
  if (!open.value) {
    return;
  }
  if (event.target instanceof Node && isInsideControl(event.target)) {
    return;
  }
  closeMenu();
}

function handleWindowScroll(event: Event): void {
  if (!open.value) {
    return;
  }
  if (event.target instanceof Node && menuRef.value?.contains(event.target)) {
    return;
  }
  positionMenu();
}

function openMenu(): void {
  if (props.disabled || open.value) {
    return;
  }
  open.value = true;
  activeIndex.value = selectedIndex.value >= 0 ? selectedIndex.value : 0;
  startListening();
  void nextTick(() => {
    positionMenu();
    scrollActiveIntoView();
  });
}

function closeMenu(): void {
  if (!open.value) {
    return;
  }
  open.value = false;
  activeIndex.value = -1;
  stopListening();
}

function toggleMenu(): void {
  if (props.disabled) {
    return;
  }
  if (open.value) {
    closeMenu();
  } else {
    openMenu();
  }
}

function scrollActiveIntoView(): void {
  if (activeIndex.value < 0) {
    return;
  }
  menuRef.value
    ?.querySelector<HTMLElement>(`[data-index="${activeIndex.value}"]`)
    ?.scrollIntoView({ block: 'nearest' });
}

function choose(option: SelectOption<number>): void {
  syncText(option.value);
  emit('update:modelValue', option.value);
  closeMenu();
  inputRef.value?.focus();
}

function moveActive(delta: number): void {
  const count = props.options.length;
  if (count === 0) {
    return;
  }
  let index = activeIndex.value;
  for (let step = 0; step < count; step += 1) {
    index = (index + delta + count) % count;
    activeIndex.value = index;
    scrollActiveIntoView();
    return;
  }
}

function handleInput(event: Event): void {
  const value = (event.target as HTMLInputElement).value;
  text.value = value;
  const parsed = Number(value.trim());
  if (Number.isFinite(parsed) && value.trim() !== '') {
    emit('update:modelValue', parsed);
  }
}

function handleBlur(): void {
  if (!open.value) {
    const parsed = Number(text.value.trim());
    if (text.value.trim() === '' || !Number.isFinite(parsed)) {
      syncText(props.modelValue);
    }
  }
}

function handleKeydown(event: KeyboardEvent): void {
  switch (event.key) {
    case 'ArrowDown':
      event.preventDefault();
      if (!open.value) {
        openMenu();
        return;
      }
      moveActive(1);
      return;
    case 'ArrowUp':
      event.preventDefault();
      if (!open.value) {
        openMenu();
        return;
      }
      moveActive(-1);
      return;
    case 'Enter':
      if (open.value) {
        event.preventDefault();
        const option = props.options[activeIndex.value];
        if (option) {
          choose(option);
        }
      }
      return;
    case 'Escape':
      if (open.value) {
        event.preventDefault();
        event.stopPropagation();
        closeMenu();
      }
      return;
    case 'Tab':
      closeMenu();
      return;
    default:
      return;
  }
}

watch(
  () => props.modelValue,
  (value) => {
    // 输入过程中的合法数字会原样回写，避免光标/文本被强制格式化。
    if (Number(text.value) !== value) {
      syncText(value);
    }
  },
);

watch(
  () => props.disabled,
  (disabled) => {
    if (disabled) {
      closeMenu();
    }
  },
);

onBeforeUnmount(stopListening);
</script>

<template>
  <div
    ref="wrapperRef"
    class="app-combo"
    :class="{ 'is-open': open, 'is-disabled': disabled }"
  >
    <input
      ref="inputRef"
      class="combo-input"
      type="text"
      inputmode="numeric"
      spellcheck="false"
      :value="text"
      :disabled="disabled"
      :aria-label="ariaLabel || undefined"
      role="combobox"
      aria-haspopup="listbox"
      :aria-expanded="open"
      :aria-controls="open ? listId : undefined"
      @input="handleInput"
      @blur="handleBlur"
      @keydown="handleKeydown"
    />
    <button
      type="button"
      class="combo-toggle"
      tabindex="-1"
      :disabled="disabled"
      :aria-label="ariaLabel ? `${ariaLabel}预设选项` : '预设选项'"
      @mousedown.prevent
      @click="toggleMenu"
    >
      <svg viewBox="0 0 10 6" width="9" height="6" aria-hidden="true">
        <path
          d="M1 1l4 4 4-4"
          fill="none"
          stroke="currentColor"
          stroke-width="1.4"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </button>

    <Teleport to="body">
      <div
        v-if="open"
        :id="listId"
        ref="menuRef"
        class="combo-menu"
        role="listbox"
        :aria-label="ariaLabel || undefined"
        :style="menuStyle"
      >
        <div
          v-for="(option, index) in options"
          :key="option.value"
          class="combo-option"
          :class="{ 'is-active': index === activeIndex, 'is-selected': option.value === modelValue }"
          role="option"
          :aria-selected="option.value === modelValue"
          :data-index="index"
          @mousedown.prevent
          @mouseenter="activeIndex = index"
          @click="choose(option)"
        >
          <span>{{ option.label }}</span>
          <svg
            v-if="option.value === modelValue"
            viewBox="0 0 12 12"
            width="12"
            height="12"
            aria-hidden="true"
          >
            <path
              d="M2 6.2 4.8 9 10 3.2"
              fill="none"
              stroke="currentColor"
              stroke-width="1.6"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.app-combo {
  display: inline-flex;
  align-items: stretch;
  width: 100%;
  min-width: 0;
}

.combo-input {
  flex: 1;
  min-width: 0;
  padding: 3px 6px;
  border: 1px solid var(--color-field-border);
  border-right: 0;
  border-radius: var(--radius-sm) 0 0 var(--radius-sm);
  background: var(--color-field-bg);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-ui);
  line-height: 1.35;
}

.combo-input:hover:not(:disabled) {
  border-color: var(--color-text-muted);
}

.app-combo.is-open .combo-input,
.combo-input:focus {
  border-color: var(--color-accent);
  outline: none;
}

.combo-toggle {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 26px;
  padding: 0;
  border: 1px solid var(--color-field-border);
  border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
  background: var(--color-field-bg);
  color: var(--color-text-muted);
  cursor: pointer;
}

.combo-toggle:hover:not(:disabled) {
  border-color: var(--color-text-muted);
  color: var(--color-text);
}

.combo-toggle:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 0;
}

.app-combo.is-open .combo-toggle {
  border-color: var(--color-accent);
  color: var(--color-accent);
}

.app-combo.is-disabled {
  opacity: 0.5;
}

.combo-menu {
  position: fixed;
  z-index: var(--z-popover);
  display: flex;
  flex-direction: column;
  gap: 1px;
  width: max-content;
  max-width: min(260px, calc(100vw - 16px));
  max-height: min(280px, calc(100vh - 16px));
  padding: 3px;
  overflow-x: hidden;
  overflow-y: auto;
  border: 1px solid var(--color-border-strong);
  border-radius: var(--radius-sm);
  background: var(--color-panel);
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--font-size-caption);
  line-height: 1.35;
  user-select: none;
  -webkit-user-select: none;
  animation: combo-menu-in 90ms ease-out;
}

.combo-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 24px;
  padding: 3px 8px;
  border-radius: var(--radius-xs);
  color: var(--color-text);
  font-family: var(--font-mono);
  white-space: nowrap;
  cursor: pointer;
}

.combo-option.is-active {
  background: var(--color-accent-soft);
}

.combo-option.is-selected {
  color: var(--color-accent);
}

@keyframes combo-menu-in {
  from {
    opacity: 0;
    transform: translateY(-2px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@media (prefers-reduced-motion: reduce) {
  .combo-menu {
    animation: none;
  }
}
</style>
