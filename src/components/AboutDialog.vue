<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';
import { APP_VERSION } from '../constants';

const emit = defineEmits<{
  (event: 'close'): void;
}>();

const year = new Date().getFullYear();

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
    <div class="about-mask" @click="emit('close')">
      <section class="about-panel" role="dialog" aria-modal="true" aria-label="关于 CommBridge">
        <div class="brand-row">
          <span class="brand-dot" aria-hidden="true" />
          <strong class="brand-name">CommBridge</strong>
          <span class="brand-version">v{{ APP_VERSION }}</span>
        </div>

        <p class="summary">
          多传输通讯调试工具：串口、TCP、UDP、WebSocket 与串口转发，统一收发、日志与常用指令。
        </p>

        <dl class="facts">
          <dt>作者</dt>
          <dd>Ricken</dd>
          <dt>开源协议</dt>
          <dd>MIT License</dd>
          <dt>技术栈</dt>
          <dd>Tauri 2 · Rust · Vue 3 · TypeScript</dd>
        </dl>

        <p class="copyright">Copyright © {{ year }} Ricken. MIT License.</p>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.about-mask {
  position: fixed;
  inset: 0;
  z-index: 1100;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  background: var(--color-mask);
  cursor: pointer;
}

.about-panel {
  display: grid;
  gap: var(--space-3);
  width: min(440px, calc(100vw - 32px));
  padding: var(--space-4);
  border: 1px solid var(--color-border-strong);
  border-radius: var(--radius-sm);
  background: var(--color-panel);
  box-shadow: var(--shadow-popover);
  color: var(--color-text);
  cursor: pointer;
}

.brand-row {
  display: flex;
  align-items: baseline;
  gap: 6px;
}

.brand-dot {
  align-self: center;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--color-accent);
}

.brand-name {
  color: var(--color-accent);
  font-size: 18px;
  letter-spacing: 0.02em;
}

.brand-version {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 11px;
}

.summary {
  margin: 0;
  color: var(--color-text-muted);
  font-size: 12px;
  line-height: 1.6;
}

.facts {
  display: grid;
  grid-template-columns: 72px minmax(0, 1fr);
  gap: 6px var(--space-2);
  margin: 0;
  padding: var(--space-2);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-panel-alt);
  font-size: 12px;
}

.facts dt {
  color: var(--color-text-muted);
}

.facts dd {
  margin: 0;
  color: var(--color-text);
  font-family: var(--font-mono);
}

.copyright {
  margin: 0;
  color: var(--color-text-muted);
  font-size: 11px;
}
</style>
