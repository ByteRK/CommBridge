<script setup lang="ts">
/**
 * 双向流量带：接收与发送两块面板之间的分隔线。
 *
 * 没有数据时只是两条极淡的轨道；某一方向有数据时，该轨道上会有一道流光通过——
 * 接收自左向右，发送自右向左，速度随实时速率变化（越快越急）。这是全界面唯一
 * 一处“会动”的装饰，但它只在真的有数据时出现，且动得快慢由链路本身决定。
 */
import { computed } from 'vue';
import { formatByteCount } from '../utils/format';

const props = defineProps<{
  rxBytesPerSecond: number;
  txBytesPerSecond: number;
  /** 通道是否处于打开状态；关闭时两条轨道保持静止。 */
  active: boolean;
}>();

/** 1 KB/s 时一圈约 2.6s；速率每提高约 5 倍，周期减半；极快时收敛到 260ms。 */
const BASE_RATE_BPS = 1024;
const SLOWEST_MS = 2600;
const FASTEST_MS = 260;
/**
 * 周期分档：速率每几百毫秒刷新一次，若时长连续变化，CSS 动画会在中途被改 duration
 * 而"跳帧"。取最近的档位，小波动不会换档，换档时也只是快慢变化。
 */
const SPEED_STEPS_MS = [260, 360, 480, 640, 840, 1100, 1400, 1800, 2200, 2600];

function cycleMs(rate: number): string {
  if (rate <= 0) {
    return '';
  }
  const factor = Math.pow(Math.max(rate, 1) / BASE_RATE_BPS, 0.45);
  const raw = Math.min(SLOWEST_MS, Math.max(FASTEST_MS, SLOWEST_MS / Math.max(factor, 1)));
  const step = SPEED_STEPS_MS.find((value) => value >= raw) ?? SLOWEST_MS;
  return `${step}ms`;
}

const rxActive = computed(() => props.active && props.rxBytesPerSecond > 0);
const txActive = computed(() => props.active && props.txBytesPerSecond > 0);
/** 把周期塞进 CSS 变量，动画由样式表声明，切换时不必重建元素。 */
const rxStyle = computed(() => ({ '--flow-duration': cycleMs(props.rxBytesPerSecond) }));
const txStyle = computed(() => ({ '--flow-duration': cycleMs(props.txBytesPerSecond) }));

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
    <span class="lane is-rx" :class="{ 'has-flow': rxActive }" :style="rxStyle">
      <span v-if="rxActive" class="comet" />
    </span>
    <span class="lane is-tx" :class="{ 'has-flow': txActive }" :style="txStyle">
      <span v-if="txActive" class="comet" />
    </span>
  </div>
</template>

<style scoped>
.flow-rail {
  display: grid;
  flex: none;
  gap: 2px;
  padding: 3px 0;
  border-top: 1px solid var(--color-border);
  background: var(--color-bg);
}

.lane {
  position: relative;
  height: 3px;
  overflow: hidden;
  /* 轨道本身只是一条极淡的凹槽，亮点全部交给流光。 */
  background: var(--color-hairline);
}

.is-rx .comet {
  color: var(--color-text);
  animation: flow-rx var(--flow-duration, 1.2s) linear infinite;
}

.is-tx .comet {
  color: var(--color-tx);
  animation: flow-tx var(--flow-duration, 1.2s) linear infinite;
}

/* 流光：水平方向是头亮尾淡的彗尾，垂直方向中间最亮，像一道光穿过细管。 */
.comet {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 32%;
  background-image:
    linear-gradient(180deg, transparent, currentColor 50%, transparent),
    linear-gradient(90deg, transparent, currentColor 55%, transparent);
  opacity: 0.9;
  will-change: transform;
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

/* 减少动态：不播循环动画，改为整条轨道均匀点亮，仍然表示“这个方向在走数据”。 */
@media (prefers-reduced-motion: reduce) {
  .comet {
    left: 0;
    width: 100%;
    animation: none;
    opacity: 0.5;
  }
}
</style>
