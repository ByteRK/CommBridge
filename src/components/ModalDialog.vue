<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';

/**
 * 通用模态弹窗：遮罩 + 居中面板，Esc/点击遮罩关闭。
 * 通过 Teleport 挂到 body，避免被左栏滚动容器裁剪。
 */
withDefaults(
  defineProps<{
    title: string;
    subtitle?: string;
    width?: number;
  }>(),
  {
    subtitle: '',
    width: 520,
  },
);

const emit = defineEmits<{
  (event: 'close'): void;
}>();

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.preventDefault();
    event.stopPropagation();
    emit('close');
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown, true));
onUnmounted(() => window.removeEventListener('keydown', handleKeydown, true));
</script>

<template>
  <Teleport to="body">
    <div class="modal-mask" @pointerdown.self="emit('close')">
      <section
        class="modal"
        role="dialog"
        aria-modal="true"
        :aria-label="title"
        :style="{ width: `min(${width}px, calc(100vw - 32px))` }"
        @pointerdown.stop
      >
        <header class="modal-head">
          <h2>{{ title }}</h2>
          <span v-if="subtitle" class="modal-subtitle">{{ subtitle }}</span>
          <span class="spacer" />
          <button type="button" class="ghost small close" aria-label="关闭弹窗" @click="emit('close')">
            ✕
          </button>
        </header>

        <div class="modal-body">
          <slot />
        </div>

        <footer v-if="$slots.footer" class="modal-foot">
          <slot name="footer" />
        </footer>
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

.modal {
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

.modal-head {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 8px var(--space-3);
  border-bottom: 1px solid var(--color-border);
}

.modal-head h2 {
  margin: 0;
  font-size: 13px;
  font-weight: 650;
}

.modal-subtitle {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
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
</style>
