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
        v-tip="'最小化'"
        @click="handleMinimize"
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M3 8.5h10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
        </svg>
      </button>
      <button
        type="button"
        class="window-btn"
        :aria-label="isMaximized ? '还原窗口' : '最大化窗口'"
        v-tip="isMaximized ? '还原' : '最大化'"
        @click="handleToggleMaximize"
      >
        <svg v-if="!isMaximized" viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <rect
            x="3.5"
            y="3.5"
            width="9"
            height="9"
            rx="1"
            fill="none"
            stroke="currentColor"
            stroke-width="1.2"
          />
        </svg>
        <svg v-else viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <rect
            x="3.5"
            y="5.5"
            width="7"
            height="7"
            rx="1"
            fill="none"
            stroke="currentColor"
            stroke-width="1.2"
          />
          <path
            d="M5.5 5.5V4.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1"
            fill="none"
            stroke="currentColor"
            stroke-width="1.2"
          />
        </svg>
      </button>
      <button
        type="button"
        class="window-btn close"
        aria-label="关闭窗口"
        v-tip="'关闭'"
        @click="handleClose"
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path
            d="M4.5 4.5l7 7M11.5 4.5l-7 7"
            stroke="currentColor"
            stroke-width="1.2"
            stroke-linecap="round"
          />
        </svg>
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
  padding: 0;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.titlebar-brand:hover .brand-name {
  text-decoration: underline;
  text-underline-offset: 2px;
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
