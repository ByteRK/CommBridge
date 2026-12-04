<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { APP_VERSION } from '../constants';
import {
  closeWindow,
  isWindowMaximized,
  minimizeWindow,
  toggleMaximizeWindow,
} from '../services/tauri/windowService';
import type { Theme } from '../types/ipc';

const props = defineProps<{
  theme: Theme;
}>();

const emit = defineEmits<{
  (event: 'window-error', message: string): void;
  (event: 'about'): void;
}>();

const isMaximized = ref(false);
let resizeTimer: number | null = null;

function describeError(error: unknown): string {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === 'string') {
    return error;
  }
  return '窗口操作失败';
}

async function refreshMaximized(): Promise<void> {
  try {
    isMaximized.value = await isWindowMaximized();
  } catch {
    // 窗口命令不可用时保持当前图标，不影响标题栏显示。
  }
}

async function handleMinimize(): Promise<void> {
  try {
    await minimizeWindow();
  } catch (error) {
    emit('window-error', describeError(error));
  }
}

async function handleToggleMaximize(): Promise<void> {
  try {
    isMaximized.value = await toggleMaximizeWindow();
  } catch (error) {
    emit('window-error', describeError(error));
  }
}

async function handleClose(): Promise<void> {
  try {
    await closeWindow();
  } catch (error) {
    emit('window-error', describeError(error));
  }
}

/** 双击拖拽区最大化/还原由 Tauri 处理，这里通过 resize 事件重新查询状态。 */
function handleResize(): void {
  if (resizeTimer !== null) {
    window.clearTimeout(resizeTimer);
  }
  resizeTimer = window.setTimeout(() => {
    resizeTimer = null;
    void refreshMaximized();
  }, 80);
}

onMounted(() => {
  void refreshMaximized();
  window.addEventListener('resize', handleResize);
});

onUnmounted(() => {
  window.removeEventListener('resize', handleResize);
  if (resizeTimer !== null) {
    window.clearTimeout(resizeTimer);
    resizeTimer = null;
  }
});
</script>

<template>
  <header class="titlebar" data-tauri-drag-region="deep">
    <button
      type="button"
      class="titlebar-brand"
      aria-label="关于 CommBridge"
      @click="emit('about')"
    >
      <span class="brand-dot" :data-theme="props.theme" aria-hidden="true" />
      <span class="brand-name">CommBridge</span>
      <span class="brand-version">v{{ APP_VERSION }}</span>
    </button>
    <span class="titlebar-spacer" data-tauri-drag-region="deep" />
    <div class="window-controls">
      <button
        type="button"
        class="window-btn"
        aria-label="最小化窗口"
        @click="handleMinimize"
      >
        <span class="icon icon-window-minimize" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="window-btn"
        :aria-label="isMaximized ? '还原窗口' : '最大化窗口'"
        @click="handleToggleMaximize"
      >
        <span
          class="icon"
          :class="isMaximized ? 'icon-window-restore' : 'icon-window-maximize'"
          aria-hidden="true"
        />
      </button>
      <button
        type="button"
        class="window-btn close"
        aria-label="关闭窗口"
        @click="handleClose"
      >
        <span class="icon icon-xmark" aria-hidden="true" />
      </button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  display: flex;
  flex: 0 0 var(--titlebar-height);
  align-items: center;
  height: var(--titlebar-height);
  padding-left: var(--space-3);
  border-bottom: 1px solid var(--color-border);
  background: var(--color-panel);
  user-select: none;
  -webkit-user-select: none;
}

.titlebar-brand {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  /* 悬停高亮需要内边距；负外边距让文字仍与标题栏左内边距对齐。 */
  padding: 3px 8px;
  margin-left: -8px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.titlebar-brand:hover {
  background: var(--color-hover);
}

.titlebar-brand:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 2px;
}

.brand-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--color-accent);
}

.brand-name {
  color: var(--color-accent);
  font-size: var(--font-size-caption);
  font-weight: 650;
  letter-spacing: 0.02em;
  white-space: nowrap;
}

.brand-version {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  white-space: nowrap;
}

.titlebar-spacer {
  flex: 1;
  min-width: 12px;
}

.window-controls {
  display: flex;
  align-items: center;
  align-self: stretch;
  padding-right: 2px;
}

.window-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 2px;
  background: transparent;
  color: var(--color-text-muted);
}

.window-btn .icon {
  font-size: 12px;
}

.window-btn:hover {
  background: var(--color-panel-alt);
  color: var(--color-text);
}

.window-btn:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: -2px;
}

.window-btn.close:hover {
  background: var(--color-danger);
  color: var(--color-on-danger);
}
</style>
