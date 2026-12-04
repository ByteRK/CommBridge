<script setup lang="ts">
/**
 * 双向流量带：接收与发送两块面板之间的分隔线。
 *
 * 空闲时是两条安静的发丝线，有数据时分别从左右向中间生长——接收在左、发送在右，
 * 中间正是「桥」的位置。这是全界面唯一一处带色彩与动势的装饰，但长度完全由
 * 真实速率决定，不播无意义的循环动画。
 */
import { computed, onMounted, onUnmounted, ref, watch } from 'vue';
import { formatByteCount } from '../utils/format';

const props = defineProps<{
  rxBytesPerSecond: number;
  txBytesPerSecond: number;
  /** 通道是否处于打开状态；关闭时保持发丝线。 */
  active: boolean;
}>();

/** 速率下限：极慢的链路也要有可见的一档，避免偶尔来一字节时几乎不显示。 */
const FLOOR_BPS = 512;
/** 峰值记忆按 500ms 衰减 12%，约 10 秒回落到基线，速率骤降时轨道不会突然缩到 0。 */
const DECAY_INTERVAL_MS = 500;
const DECAY_RATE = 0.88;

const rxPeak = ref(FLOOR_BPS);
const txPeak = ref(FLOOR_BPS);

watch(
  () => props.rxBytesPerSecond,
  (rate) => {
    if (rate > rxPeak.value) {
      rxPeak.value = rate;
    }
  },
);
watch(
  () => props.txBytesPerSecond,
  (rate) => {
    if (rate > txPeak.value) {
      txPeak.value = rate;
    }
  },
);

let decayTimer: number | null = null;
onMounted(() => {
  decayTimer = window.setInterval(() => {
    rxPeak.value = Math.max(FLOOR_BPS, rxPeak.value * DECAY_RATE);
    txPeak.value = Math.max(FLOOR_BPS, txPeak.value * DECAY_RATE);
  }, DECAY_INTERVAL_MS);
});
onUnmounted(() => {
  if (decayTimer !== null) {
    window.clearInterval(decayTimer);
    decayTimer = null;
  }
});

function ratio(rate: number, peak: number): number {
  if (rate <= 0) {
    return 0;
  }
  return Math.min(1, rate / peak);
}

const rxRatio = computed(() => (props.active ? ratio(props.rxBytesPerSecond, rxPeak.value) : 0));
const txRatio = computed(() => (props.active ? ratio(props.txBytesPerSecond, txPeak.value) : 0));
const rxWidth = computed(() => `${(rxRatio.value * 100).toFixed(1)}%`);
const txWidth = computed(() => `${(txRatio.value * 100).toFixed(1)}%`);

const label = computed(() => {
  if (!props.active) {
    return '数据流向：通道未打开';
  }
  return `数据流向：接收 ${formatByteCount(props.rxBytesPerSecond)}/s，发送 ${formatByteCount(
    props.txBytesPerSecond,
  )}/s`;
});
</script>

<template>
  <div class="flow-rail" :class="{ 'is-active': active }" role="img" :aria-label="label">
    <span class="lane is-rx" :class="{ 'has-flow': rxRatio > 0 }">
      <span class="fill" :style="{ width: rxWidth }" />
    </span>
    <span class="lane is-tx" :class="{ 'has-flow': txRatio > 0 }">
      <span class="fill" :style="{ width: txWidth }" />
    </span>
  </div>
</template>

<style scoped>
.flow-rail {
  display: grid;
  flex: none;
  gap: 2px;
  padding: 2px 0;
  border-top: 1px solid var(--color-border);
  background: var(--color-bg);
}

.lane {
  position: relative;
  height: 2px;
  overflow: hidden;
  /* 空闲时只看出一条极淡的凹槽，提示这里是一条"管道"，不与分割线抢注意力。 */
  background: var(--color-hairline);
}

.fill {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 0;
  transition: width 180ms linear;
}

.is-rx .fill {
  left: 0;
  background: var(--color-text-muted);
  opacity: 0.7;
}

.is-tx .fill {
  right: 0;
  background: var(--color-tx);
}

/* 前缘高光：让"走到哪里"比长度本身更清楚，静止不闪。 */
.lane.has-flow .fill::after {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: currentColor;
  box-shadow: 0 0 5px currentColor;
  opacity: 0.9;
}

.is-rx .fill::after {
  right: 0;
  color: var(--color-text);
}

.is-tx .fill::after {
  left: 0;
  color: var(--color-tx);
}

@media (prefers-reduced-motion: reduce) {
  .fill {
    transition: none;
  }
}
</style>
