<script setup lang="ts" generic="T extends string | number">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue';
import type { SelectOption } from './select';

/**
 * 自绘下拉选择器。
 *
 * 原生 <select> 的弹出列表由系统绘制，无法跟随深浅主题；这里用按钮 + 浮层
 * 统一风格。浮层 Teleport 到 body 并用 fixed 定位，避免被左栏滚动容器裁剪。
 * 键盘交互遵循 combobox + listbox 模式，焦点始终留在触发按钮上。
 */
const props = withDefaults(
  defineProps<{
    modelValue: T;
    options: readonly SelectOption<T>[];
    disabled?: boolean;
    /** 当前值不在 options 里时显示的占位文案。 */
    placeholder?: string;
    /** 工具栏等紧凑场景使用 12px 字号与更小内边距。 */
    compact?: boolean;
    ariaLabel?: string;
  }>(),
  {
    disabled: false,
    placeholder: '请选择',
    compact: false,
    ariaLabel: '',
  },
);

const emit = defineEmits<{
  'update:modelValue': [value: T];
}>();

const uid = useId();
const listId = `app-select-${uid}`;
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const open = ref(false);
const activeIndex = ref(-1);
const menuStyle = ref<Record<string, string>>({ left: '-9999px', top: '0px' });
let listening = false;

const selectedOption = computed(
  () => props.options.find((option) => isSelected(option)) ?? null,
);
const displayLabel = computed(() => selectedOption.value?.label ?? props.placeholder);

function isSelected(option: SelectOption<T>): boolean {
  return (
    Object.is(option.value, props.modelValue) ||
    String(option.value) === String(props.modelValue)
  );
}

function selectedIndex(): number {
  return props.options.findIndex((option) => isSelected(option));
}

function firstEnabledIndex(): number {
  for (let index = 0; index < props.options.length; index += 1) {
    if (!props.options[index]?.disabled) {
      return index;
    }
  }
  return -1;
}

function lastEnabledIndex(): number {
  for (let index = props.options.length - 1; index >= 0; index -= 1) {
    if (!props.options[index]?.disabled) {
      return index;
    }
  }
  return -1;
}

function optionId(index: number): string {
  return `${listId}-option-${index}`;
}

function scrollActiveIntoView(): void {
  const index = activeIndex.value;
  if (index < 0) {
    return;
  }
  menuRef.value
    ?.querySelector<HTMLElement>(`[data-index="${index}"]`)
    ?.scrollIntoView({ block: 'nearest' });
}

/** 粗定位：先按触发按钮位置摆在下方，等浮层渲染后再按实际尺寸夹紧。 */
function placeMenuRoughly(): void {
  const trigger = triggerRef.value;
  if (!trigger) {
    return;
  }
  const rect = trigger.getBoundingClientRect();
  menuStyle.value = {
    left: `${Math.round(rect.left)}px`,
    top: `${Math.round(rect.bottom + 4)}px`,
    minWidth: `${Math.round(rect.width)}px`,
  };
}

function positionMenu(): void {
  const trigger = triggerRef.value;
  const menu = menuRef.value;
  if (!trigger || !menu) {
    return;
  }
  const rect = trigger.getBoundingClientRect();
  // 触发按钮滚出视口时直接收起，避免浮层悬在空白处。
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
  const gap = 4;
  const menuWidth = menu.offsetWidth;
  const menuHeight = menu.offsetHeight;

  let left = rect.left;
  if (left + menuWidth > window.innerWidth - margin) {
    left = window.innerWidth - menuWidth - margin;
  }
  left = Math.max(margin, left);

  let top = rect.bottom + gap;
  if (top + menuHeight > window.innerHeight - margin) {
    const above = rect.top - menuHeight - gap;
    top = above >= margin ? above : Math.max(margin, window.innerHeight - menuHeight - margin);
  }

  menuStyle.value = {
    left: `${Math.round(left)}px`,
    top: `${Math.round(top)}px`,
    minWidth: `${Math.round(rect.width)}px`,
  };
}

function isInsideControl(target: Node): boolean {
  if (triggerRef.value?.contains(target) || menuRef.value?.contains(target)) {
    return true;
  }
  if (!(target instanceof Element)) {
    return false;
  }
  const trigger = triggerRef.value;
  const label = target.closest('label');
  if (!label || !trigger || !label.contains(trigger)) {
    return false;
  }
  // 点击 label 文案会由浏览器转发到触发按钮：视为控件内部，交给 click 切换。
  // label 里的其他可交互元素（如“刷新”）仍按外部点击处理。
  return target.closest('button, a, input, select, textarea, [role="button"]') === null;
}

function handleDocumentPointerDown(event: PointerEvent): void {
  if (!open.value) {
    return;
  }
  const target = event.target;
  if (target instanceof Node && isInsideControl(target)) {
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

function handleWindowBlur(): void {
  closeMenu();
}

function startListening(): void {
  if (listening) {
    return;
  }
  listening = true;
  window.addEventListener('resize', positionMenu);
  window.addEventListener('scroll', handleWindowScroll, true);
  window.addEventListener('blur', handleWindowBlur);
  document.addEventListener('pointerdown', handleDocumentPointerDown, true);
}

function stopListening(): void {
  if (!listening) {
    return;
  }
  listening = false;
  window.removeEventListener('resize', positionMenu);
  window.removeEventListener('scroll', handleWindowScroll, true);
  window.removeEventListener('blur', handleWindowBlur);
  document.removeEventListener('pointerdown', handleDocumentPointerDown, true);
}

function closeMenu(): void {
  if (!open.value) {
    return;
  }
  open.value = false;
  activeIndex.value = -1;
  stopListening();
}

function openMenu(): void {
  if (props.disabled || open.value) {
    return;
  }
  open.value = true;
  const selected = selectedIndex();
  const current = selected >= 0 ? props.options[selected] : undefined;
  activeIndex.value = current && !current.disabled ? selected : firstEnabledIndex();
  startListening();
  placeMenuRoughly();
  void nextTick(() => {
    positionMenu();
    scrollActiveIntoView();
  });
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

function selectOption(option: SelectOption<T>): void {
  if (option.disabled) {
    return;
  }
  if (!isSelected(option)) {
    emit('update:modelValue', option.value);
  }
  closeMenu();
  triggerRef.value?.focus();
}

function moveActive(delta: number): void {
  const count = props.options.length;
  if (count === 0) {
    return;
  }
  let index = activeIndex.value;
  for (let step = 0; step < count; step += 1) {
    index = (index + delta + count) % count;
    const option = props.options[index];
    if (option && !option.disabled) {
      activeIndex.value = index;
      scrollActiveIntoView();
      return;
    }
  }
}

function activateIndex(index: number): void {
  if (index < 0) {
    return;
  }
  activeIndex.value = index;
  scrollActiveIntoView();
}

function handleTriggerKeydown(event: KeyboardEvent): void {
  switch (event.key) {
    case 'ArrowDown':
    case 'ArrowUp':
      event.preventDefault();
      if (!open.value) {
        openMenu();
        return;
      }
      moveActive(event.key === 'ArrowDown' ? 1 : -1);
      return;
    case 'Home':
      if (open.value) {
        event.preventDefault();
        activateIndex(firstEnabledIndex());
      }
      return;
    case 'End':
      if (open.value) {
        event.preventDefault();
        activateIndex(lastEnabledIndex());
      }
      return;
    case 'Enter':
    case ' ':
      event.preventDefault();
      if (!open.value) {
        openMenu();
        return;
      }
      if (activeIndex.value >= 0) {
        const option = props.options[activeIndex.value];
        if (option) {
          selectOption(option);
        }
      }
      return;
    case 'Escape':
      if (open.value) {
        event.preventDefault();
        // 避免 App 的全局 Esc 处理把焦点从触发按钮上移走。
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

function handleOptionHover(index: number): void {
  const option = props.options[index];
  if (option && !option.disabled) {
    activeIndex.value = index;
  }
}

watch(
  () => props.disabled,
  (disabled) => {
    if (disabled) {
      closeMenu();
    }
  },
);

watch(
  () => props.options,
  () => {
    if (!open.value) {
      return;
    }
    const selected = selectedIndex();
    activeIndex.value = selected >= 0 ? selected : firstEnabledIndex();
  },
);

onBeforeUnmount(() => {
  stopListening();
});
</script>

<template>
  <div
    class="app-select"
    :class="{ 'is-open': open, 'is-compact': compact }"
  >
    <button
      ref="triggerRef"
      type="button"
      class="select-trigger"
      role="combobox"
      aria-haspopup="listbox"
      :aria-label="ariaLabel || undefined"
      :aria-expanded="open"
      :aria-controls="open ? listId : undefined"
      :aria-activedescendant="open && activeIndex >= 0 ? optionId(activeIndex) : undefined"
      :disabled="disabled"
      @click="toggleMenu"
      @keydown="handleTriggerKeydown"
    >
      <span class="select-value">{{ displayLabel }}</span>
      <svg class="select-chevron" viewBox="0 0 10 6" width="9" height="6" aria-hidden="true">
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
        class="select-menu"
        :class="{ 'is-compact': compact }"
        role="listbox"
        :aria-label="ariaLabel || undefined"
        :style="menuStyle"
      >
        <div v-if="options.length === 0" class="select-empty">暂无可选项</div>
        <div
          v-for="(option, index) in options"
          :id="optionId(index)"
          :key="`${index}-${option.value}`"
          class="select-option"
          :class="{
            'is-active': index === activeIndex,
            'is-selected': isSelected(option),
            'is-disabled': option.disabled,
          }"
          role="option"
          :aria-selected="isSelected(option)"
          :aria-disabled="option.disabled || undefined"
          :data-index="index"
          @mousedown.prevent
          @mouseenter="handleOptionHover(index)"
          @click="selectOption(option)"
        >
          <span class="option-label">{{ option.label }}</span>
          <svg
            v-if="isSelected(option)"
            class="option-check"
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
.app-select {
  display: inline-flex;
  min-width: 0;
  vertical-align: middle;
}

.select-trigger {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  width: 100%;
  min-width: 0;
  padding: 3px 6px;
  border: 1px solid var(--color-field-border);
  border-radius: var(--radius-sm);
  background: var(--color-field-bg);
  color: var(--color-text);
  font: inherit;
  line-height: 1.35;
  text-align: left;
  cursor: pointer;
}

.select-trigger:hover:not(:disabled) {
  border-color: var(--color-text-muted);
}

.select-trigger:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 0;
  border-color: var(--color-accent);
}

.select-trigger:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.app-select.is-open .select-trigger {
  border-color: var(--color-accent);
}

.select-value {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.select-chevron {
  flex: none;
  color: var(--color-text-muted);
  transition: transform 0.12s ease;
}

.app-select.is-open .select-chevron {
  transform: rotate(180deg);
}

.app-select.is-compact .select-trigger {
  gap: 5px;
  padding: 2px 6px;
  font-size: var(--font-size-caption);
}

.select-menu {
  position: fixed;
  z-index: var(--z-popover);
  display: flex;
  flex-direction: column;
  gap: 1px;
  width: max-content;
  max-width: min(480px, calc(100vw - 16px));
  max-height: min(300px, calc(100vh - 16px));
  padding: 3px;
  overflow-x: hidden;
  overflow-y: auto;
  border: 1px solid var(--color-border-strong);
  border-radius: var(--radius-sm);
  background: var(--color-panel);
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--font-size-ui);
  line-height: 1.35;
  user-select: none;
  -webkit-user-select: none;
  animation: select-menu-in 90ms ease-out;
}

.select-menu.is-compact {
  font-size: var(--font-size-caption);
}

.select-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-width: 0;
  min-height: 26px;
  padding: 3px 8px;
  border-radius: var(--radius-xs);
  color: var(--color-text);
  white-space: nowrap;
  cursor: pointer;
}

.select-menu.is-compact .select-option {
  min-height: 24px;
  padding: 2px 7px;
}

.select-option.is-active {
  background: var(--color-accent-soft);
}

.select-option.is-selected {
  color: var(--color-accent);
}

.select-option.is-disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.option-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.option-check {
  flex: none;
  color: var(--color-accent);
}

.select-empty {
  padding: 5px 8px;
  color: var(--color-text-muted);
  font-size: var(--font-size-caption);
  white-space: nowrap;
}

@keyframes select-menu-in {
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
  .select-menu {
    animation: none;
  }

  .select-chevron {
    transition: none;
  }
}
</style>
