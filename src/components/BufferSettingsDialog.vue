<script setup lang="ts">
import { computed, ref } from 'vue';
import ModalDialog from './ModalDialog.vue';
import {
  BUFFER_LIMIT_MIB_MAX,
  BUFFER_LIMIT_MIB_MIN,
  BUFFER_LIMIT_MIB_STEP,
} from '../constants';
import { formatByteCount } from '../utils/format';

const props = defineProps<{
  bufferMiB: number;
  usedBytes: number;
  limitBytes: number;
  error: string;
}>();

const emit = defineEmits<{
  (event: 'close'): void;
  (event: 'apply', bufferMiB: number): void;
}>();

const value = ref(props.bufferMiB);

const percent = computed(() => {
  if (props.limitBytes <= 0) {
    return 0;
  }
  return Math.min(100, Math.round((props.usedBytes / props.limitBytes) * 100));
});

function apply(): void {
  emit('apply', Number(value.value));
}
</script>

<template>
  <ModalDialog title="接收缓冲上限" :width="440" @close="emit('close')">
    <div class="buffer-settings">
      <p class="usage">
        当前 <b>{{ formatByteCount(usedBytes) }}</b> /
        <b>{{ formatByteCount(limitBytes) }}</b>（{{ percent }}%）
      </p>

      <div class="slider-block">
        <div class="slider-head">
          <span>上限</span>
          <span class="slider-value">{{ value }} MiB</span>
        </div>
        <input
          v-model.number="value"
          type="range"
          class="limit-slider"
          :min="BUFFER_LIMIT_MIB_MIN"
          :max="BUFFER_LIMIT_MIB_MAX"
          :step="BUFFER_LIMIT_MIB_STEP"
          aria-label="接收缓冲上限（MiB）"
          @keydown.enter.prevent="apply"
        />
        <div class="slider-range">
          <span>{{ BUFFER_LIMIT_MIB_MIN }} MiB</span>
          <span>{{ BUFFER_LIMIT_MIB_MAX }} MiB</span>
        </div>
      </div>

      <p v-if="error" class="error">{{ error }}</p>
    </div>

    <template #footer>
      <span class="spacer" />
      <button type="button" class="ghost" @click="emit('close')">取消</button>
      <button type="button" class="primary" @click="apply">应用</button>
    </template>
  </ModalDialog>
</template>

<style scoped>
.buffer-settings {
  display: grid;
  gap: var(--space-3);
}

.usage {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--font-size-caption);
}

.usage b {
  color: var(--color-text);
  font-family: var(--font-mono);
}

.slider-block {
  display: grid;
  gap: 4px;
}

.slider-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.slider-value {
  color: var(--color-accent);
  font-family: var(--font-mono);
  font-size: var(--font-size-caption);
  font-weight: 600;
}

.limit-slider {
  width: 100%;
  margin: 0;
  padding: 0;
  border: 0;
  background: transparent;
  accent-color: var(--color-accent);
  cursor: pointer;
}

.slider-range {
  display: flex;
  justify-content: space-between;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}
</style>
