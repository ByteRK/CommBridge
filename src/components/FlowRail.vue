<script setup lang="ts">
/**
 * 双向流量带：接收与发送两块面板之间的分隔线。
 *
 * 没有数据时只是两条极淡的轨道；某一方向有数据时，该轨道上会有一道流光通过——
 * 接收自左向右，发送自右向左，速度随实时速率变化（越快越急）。数据停下时流光
 * 淡出而不是瞬间消失；改速度只在一次循环结束时生效，避免跑一半"跳走"。
 */
import { computed, ref, watch } from 'vue';
import { formatByteCount } from '../utils/format';

const props = defineProps<{
  rxBytesPerSecond: number;
  txBytesPerSecond: number;
  /** 通道是否处于打开状态；关闭时两条轨道保持静止。 */
  active: boolean;
}>();

/**
 * 周期分档：1 KB/s 时一圈约 2.6s，速率每提高约 5 倍周期减半，极快时收敛到 260ms。
 * 取最近的档位，小波动不换档。
 */
const BASE_RATE_BPS = 1024;
const SLOWEST_MS = 2600;
const FASTEST_MS = 260;
const SPEED_STEPS_MS = [260, 360, 480, 640, 840, 1100, 1400, 1800, 2200, 2600];

function cycleMs(rate: number): number {
  if (rate <= 0) {
    return 0;
  }
  const factor = Math.pow(Math.max(rate, 1) / BASE_RATE_BPS, 0.45);
  const raw = Math.min(SLOWEST_MS, Math.max(FASTEST_MS, SLOWEST_MS / Math.max(factor, 1)));
  return SPEED_STEPS_MS.find((value) => value >= raw) ?? SLOWEST_MS;
}

const rxOn = computed(() => props.active && props.rxBytesPerSecond > 0);
const txOn = computed(() => props.active && props.txBytesPerSecond > 0);

/** 已生效的周期（写进 CSS 变量）与待切换周期：只在循环交界处换档。 */
const rxMs = ref(0);
const txMs = ref(0);
let rxPending = 0;
let txPending = 0;

function handleRateChange(rate: number, target: 'rx' | 'tx'): void {
  const next = props.active ? cycleMs(rate) : 0;
  const applied = target === 'rx' ? rxMs : txMs;
  if (target === 'rx') {
    rxPending = next;
  } else {
    txPending = next;
  }
  // 从静止开始有数据时没有"下一次循环"，立即生效；停流时保留当前周期，让流光淡出。
  if (next > 0 && applied.value === 0) {
    applied.value = next;
  }
}

watch(() => props.rxBytesPerSecond, (rate) => handleRateChange(rate, 'rx'), { immediate: true });
watch(() => props.txBytesPerSecond, (rate) => handleRateChange(rate, 'tx'), { immediate: true });
watch(
  () => props.active,
  (isActive) => {
    if (!isActive) {
      return;
    }
    handleRateChange(props.rxBytesPerSecond, 'rx');
    handleRateChange(props.txBytesPerSecond, 'tx');
  },
);

function nextCycle(target: 'rx' | 'tx'): void {
  const pending = target === 'rx' ? rxPending : txPending;
  const applied = target === 'rx' ? rxMs : txMs;
  if (pending !== 0 && pending !== applied.value) {
    applied.value = pending;
  }
}

const rxStyle = computed(() => ({ '--flow-duration': `${rxMs.value || SLOWEST_MS}ms` }));
const txStyle = computed(() => ({ '--flow-duration': `${txMs.value || SLOWEST_MS}ms` }));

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
    <span class="lane is-rx" :class="{ 'has-flow': rxOn }" :style="rxStyle">
      <span class="comet" @animationiteration="nextCycle('rx')" />
    </span>
    <span class="lane is-tx" :class="{ 'has-flow': txOn }" :style="txStyle">
      <span class="comet" @animationiteration="nextCycle('tx')" />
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
  /* 轨道本身只是一条极淡的凹槽，亮点全部交给流光。 */
  background: var(--color-hairline);
}

.is-rx .comet {
  color: var(--color-text-muted);
}

.is-tx .comet {
  color: var(--color-tx);
}

/* 流光：水平方向头亮尾淡，垂直方向中轴最亮；停流时靠透明度淡出，不突然消失。 */
.comet {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 32%;
  background-image:
    linear-gradient(180deg, transparent, currentColor 50%, transparent),
    linear-gradient(90deg, transparent, currentColor 55%, transparent);
  opacity: 0;
  transition: opacity 420ms ease-out;
  animation-duration: var(--flow-duration, 2.6s);
  animation-timing-function: linear;
  animation-iteration-count: infinite;
  animation-play-state: paused;
  will-change: opacity, transform;
}

.is-rx .comet {
  animation-name: flow-rx;
}

.is-tx .comet {
  animation-name: flow-tx;
}

.lane.has-flow .comet {
  opacity: 0.55;
  animation-play-state: running;
}

.is-tx.has-flow .comet {
  opacity: 0.7;
}

@keyframes flow-rx {
  from {
    transform: translateX(-105%);
  }
  to {
    transform: translateX(255%);
  }
}

@keyframes flow-tx {
  from {
    transform: translateX(255%);
  }
  to {
    transform: translateX(-105%);
  }
}

/* 减少动态：不播循环动画，改为整条轨道均匀点亮，仍然表示"这个方向在走数据"。 */
@media (prefers-reduced-motion: reduce) {
  .comet {
    width: 100%;
    animation: none;
  }

  .lane.has-flow .comet {
    opacity: 0.4;
  }
}
</style>
