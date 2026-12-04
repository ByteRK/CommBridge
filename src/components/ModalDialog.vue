<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue';

/**
 * 通用模态弹窗：遮罩 + 居中面板，Esc/点击遮罩关闭。
 * 通过 Teleport 挂到 body，避免被左栏滚动容器裁剪。
 * `resizable` 时支持右下角拖拽调整大小，并提供“放大/还原”按钮。
 */
const props = withDefaults(
  defineProps<{
    title: string;
    subtitle?: string;
    width?: number;
    /** 固定初始高度；不传则由内容决定。 */
    height?: number;
    /** 允许拖拽右下角调整尺寸，并显示放大/还原按钮。 */
    resizable?: boolean;
    minWidth?: number;
    minHeight?: number;
  }>(),
  {
    subtitle: '',
    width: 520,
    height: 0,
    resizable: false,
    minWidth: 360,
    minHeight: 240,
  },
);

const emit = defineEmits<{
  (event: 'close'): void;
}>();

const VIEWPORT_WIDTH_MARGIN = 32;
const VIEWPORT_HEIGHT_MARGIN = 48;
const RESIZE_EDGE_MARGIN = 16;

const modalRef = ref<HTMLElement | null>(null);
const maximized = ref(false);
const resizing = ref(false);
/** 手动拖拽后的尺寸；null 表示仍使用 props 的初始尺寸。 */
const manualSize = reactive<{ width: number | null; height: number | null }>({
  width: null,
  height: null,
});
/** 居中布局下的位移补偿：拖右下角时让左上角保持不动。 */
const resizeShift = reactive({ x: 0, y: 0 });
let dragStart:
  | {
      pointerX: number;
      pointerY: number;
      left: number;
      top: number;
      width: number;
      height: number;
      shiftX: number;
      shiftY: number;
    }
  | null = null;

const modalStyle = computed<Record<string, string>>(() => {
  if (maximized.value) {
    return {
      width: 'calc(100vw - 32px)',
      height: 'calc(100vh - 32px)',
      maxHeight: 'calc(100vh - 32px)',
    };
  }
  const width = manualSize.width ?? props.width;
  const height = manualSize.height ?? (props.height > 0 ? props.height : null);
  const style: Record<string, string> = {
    width: `min(${width}px, calc(100vw - 32px))`,
  };
  if (height !== null && height > 0) {
    style.height = `min(${height}px, calc(100vh - 48px))`;
  }
  if (resizeShift.x !== 0 || resizeShift.y !== 0) {
    style.transform = `translate(${resizeShift.x}px, ${resizeShift.y}px)`;
  }
  return style;
});

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

function resetShift(): void {
  resizeShift.x = 0;
  resizeShift.y = 0;
}

function startResize(event: PointerEvent): void {
  if (!props.resizable || maximized.value || !modalRef.value) {
    return;
  }
  event.preventDefault();
  const rect = modalRef.value.getBoundingClientRect();
  manualSize.width = Math.round(rect.width);
  manualSize.height = Math.round(rect.height);
  dragStart = {
    pointerX: event.clientX,
    pointerY: event.clientY,
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
    shiftX: resizeShift.x,
    shiftY: resizeShift.y,
  };
  resizing.value = true;
  window.addEventListener('pointermove', handleResizeMove);
  window.addEventListener('pointerup', stopResize);
  window.addEventListener('pointercancel', stopResize);
}

function handleResizeMove(event: PointerEvent): void {
  if (!dragStart) {
    return;
  }
  // 左上角保持不动，因此最大尺寸受当前左上角位置约束，避免右侧/底部拖出视口。
  const maxWidth = Math.max(
    props.minWidth,
    window.innerWidth - dragStart.left - RESIZE_EDGE_MARGIN,
  );
  const maxHeight = Math.max(
    props.minHeight,
    window.innerHeight - dragStart.top - RESIZE_EDGE_MARGIN,
  );
  const width = clamp(
    dragStart.width + (event.clientX - dragStart.pointerX),
    props.minWidth,
    maxWidth,
  );
  const height = clamp(
    dragStart.height + (event.clientY - dragStart.pointerY),
    props.minHeight,
    maxHeight,
  );
  manualSize.width = Math.round(width);
  manualSize.height = Math.round(height);
  resizeShift.x = dragStart.shiftX + (width - dragStart.width) / 2;
  resizeShift.y = dragStart.shiftY + (height - dragStart.height) / 2;
}

function stopResize(): void {
  if (!resizing.value) {
    return;
  }
  resizing.value = false;
  dragStart = null;
  window.removeEventListener('pointermove', handleResizeMove);
  window.removeEventListener('pointerup', stopResize);
  window.removeEventListener('pointercancel', stopResize);
}

function toggleMaximize(): void {
  resetShift();
  maximized.value = !maximized.value;
}

function handleWindowResize(): void {
  // 窗口尺寸变化后重新居中，并把手动尺寸收敛到可视区。
  resetShift();
  if (manualSize.width !== null) {
    manualSize.width = Math.min(
      manualSize.width,
      Math.max(props.minWidth, window.innerWidth - VIEWPORT_WIDTH_MARGIN),
    );
  }
  if (manualSize.height !== null) {
    manualSize.height = Math.min(
      manualSize.height,
      Math.max(props.minHeight, window.innerHeight - VIEWPORT_HEIGHT_MARGIN),
    );
  }
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    emit('close');
  }
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown, true);
  window.addEventListener('resize', handleWindowResize);
});
onUnmounted(() => {
  stopResize();
  window.removeEventListener('keydown', handleKeydown, true);
  window.removeEventListener('resize', handleWindowResize);
});
</script>

<template>
  <Teleport to="body">
    <div
      class="modal-mask"
      :class="{ 'is-resizing': resizing }"
      @pointerdown.self="emit('close')"
    >
      <section
        ref="modalRef"
        class="modal"
        :class="{ 'is-resizable': resizable, 'is-maximized': maximized, 'is-resizing': resizing }"
        role="dialog"
        aria-modal="true"
        :aria-label="title"
        :style="modalStyle"
        @pointerdown.stop
      >
        <header class="modal-head">
          <h2>{{ title }}</h2>
          <span v-if="subtitle" class="modal-subtitle">{{ subtitle }}</span>
          <span class="spacer" />
          <button
            v-if="resizable"
            type="button"
            class="ghost small maximize has-icon"
            :aria-label="maximized ? '还原弹窗' : '放大弹窗'"
            @click="toggleMaximize"
          >
            <span class="icon" :class="maximized ? 'icon-compress' : 'icon-expand'" aria-hidden="true" />
            {{ maximized ? '还原' : '放大' }}
          </button>
          <button type="button" class="ghost small close" aria-label="关闭弹窗" @click="emit('close')">
            <span class="icon icon-xmark" aria-hidden="true" />
          </button>
        </header>

        <div class="modal-body">
          <slot />
        </div>

        <footer v-if="$slots.footer" class="modal-foot">
          <slot name="footer" />
        </footer>

        <span
          v-if="resizable && !maximized"
          class="resize-handle"
          aria-hidden="true"
          v-tip="'拖拽调整弹窗大小'"
          @pointerdown.stop="startResize"
        />
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.modal-mask {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  background: var(--color-mask);
  backdrop-filter: blur(1px);
}

.modal-mask.is-resizing {
  cursor: nwse-resize;
  user-select: none;
  -webkit-user-select: none;
}

.modal {
  position: relative;
  display: flex;
  flex-direction: column;
  max-height: calc(100vh - 48px);
  overflow: hidden;
  border: 1px solid var(--color-border-strong);
  border-radius: var(--radius-sm);
  background: var(--color-panel);
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
}

.modal.is-resizable .modal-foot {
  /* 给右下角的缩放手柄留出空间，避免盖住主按钮。 */
  padding-right: 24px;
}

.modal.is-resizing {
  user-select: none;
  -webkit-user-select: none;
}

.modal-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 8px var(--space-3);
  border-bottom: 1px solid var(--color-border);
}

.modal-head h2 {
  margin: 0;
  font-size: var(--font-size-ui);
  font-weight: 650;
}

.modal-subtitle {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.modal-head .maximize {
  padding: 1px 6px;
  color: var(--color-text-muted);
}

.modal-head .close {
  padding: 1px 6px;
  color: var(--color-text-muted);
}

.modal-body {
  flex: 1;
  min-height: 0;
  padding: var(--space-3);
  overflow: auto;
}

.modal-foot {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: var(--space-2);
  padding: 8px var(--space-3);
  border-top: 1px solid var(--color-border);
  background: var(--color-panel-alt);
}

.resize-handle {
  position: absolute;
  right: 0;
  bottom: 0;
  width: 16px;
  height: 16px;
  cursor: nwse-resize;
  touch-action: none;
}

.resize-handle::before,
.resize-handle::after {
  content: "";
  position: absolute;
  right: 3px;
  bottom: 3px;
  border-right: 1px solid var(--color-border-strong);
  border-bottom: 1px solid var(--color-border-strong);
}

.resize-handle::before {
  width: 9px;
  height: 9px;
}

.resize-handle::after {
  width: 4px;
  height: 4px;
}
</style>
