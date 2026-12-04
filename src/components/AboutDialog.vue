<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue';
import { APP_VERSION } from '../constants';
import { copyToClipboard } from '../services/clipboard';

const emit = defineEmits<{
  (event: 'close'): void;
}>();

const year = new Date().getFullYear();

const REPO_URL = 'https://github.com/ByteRK/CommBridge';

/** 桌面窗口里没有可靠的外部浏览器通道，改为把完整地址复制到剪贴板。 */
type CopyState = 'idle' | 'copied' | 'failed';
const copyState = ref<CopyState>('idle');

async function copyRepoUrl(): Promise<void> {
  const copied = await copyToClipboard(REPO_URL);
  copyState.value = copied ? 'copied' : 'failed';
  if (!copied) {
    console.error('复制仓库地址失败');
  }
}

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
          多传输通讯调试工具：串口、TCP、UDP、WebSocket
        </p>

        <dl class="card facts">
          <dt>作者</dt>
          <dd>Ricken</dd>
          <dt>协议</dt>
          <dd>MIT License</dd>
          <dt>技术栈</dt>
          <dd>Tauri 2 · Rust · Vue 3 · TypeScript</dd>
          <dt>开源地址</dt>
          <dd>
            <a
              class="repo-link"
              :href="REPO_URL"
              rel="noopener noreferrer"
              v-tip="'点击复制地址'"
              @click.prevent.stop="copyRepoUrl"
            >{{ REPO_URL }}</a>
          </dd>
        </dl>

        <p
          v-if="copyState !== 'idle'"
          class="link-status"
          :class="`is-${copyState}`"
          role="status"
        >
          {{ copyState === 'copied' ? '已复制到剪贴板，可直接粘贴到浏览器' : '复制失败，请手动选中上方地址复制' }}
        </p>

        <p class="copyright">Copyright © {{ year }} Ricken. MIT License.</p>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.about-mask {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal);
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
  font-size: var(--font-size-display);
  letter-spacing: 0.02em;
}

.brand-version {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-small);
}

.summary {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--font-size-caption);
  line-height: 1.6;
}

.facts {
  display: grid;
  grid-template-columns: 72px minmax(0, 1fr);
  gap: 6px var(--space-2);
  margin: 0;
  padding: var(--space-2);
  font-size: var(--font-size-caption);
}

.facts dt {
  color: var(--color-text-muted);
}

.facts dd {
  margin: 0;
  color: var(--color-text);
  font-family: var(--font-mono);
}

.repo-link {
  color: var(--color-accent);
  text-decoration: none;
  cursor: copy;
  word-break: break-all;
  /* 全局禁用了文本选中，这里放开，方便手动选中兜底 */
  user-select: text;
  -webkit-user-select: text;
}

.repo-link:hover,
.repo-link:focus-visible {
  text-decoration: underline;
}

.link-status {
  margin: 0;
  font-size: var(--font-size-small);
  line-height: 1.5;
  color: var(--color-text-muted);
}

.link-status.is-copied {
  color: var(--color-accent);
}

.link-status.is-failed {
  color: var(--color-warning);
}

.copyright {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}
</style>
