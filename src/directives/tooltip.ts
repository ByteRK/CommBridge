// 统一的自绘悬浮提示指令：替换原生 title，避免系统样式浮窗。
//
// 用法：v-tip="'提示文字'"（支持换行），会在元素上方/下方自动定位并夹紧到
// 视口内，不改变原有布局（不额外包裹 DOM）。

import type { Directive } from 'vue';

type TooltipValue = string | null | undefined;

const SHOW_DELAY_MS = 90;
const GAP_PX = 8;
const MARGIN_PX = 8;

const texts = new WeakMap<HTMLElement, string>();
let tooltip: HTMLDivElement | null = null;
let currentTarget: HTMLElement | null = null;
let currentAnchor: { x: number; y: number } | null = null;
let showTimer: number | null = null;

function ensureTooltip(): HTMLDivElement {
  if (tooltip) {
    return tooltip;
  }
  const element = document.createElement('div');
  element.className = 'app-tooltip';
  element.setAttribute('role', 'tooltip');
  element.style.visibility = 'hidden';
  document.body.appendChild(element);
  tooltip = element;
  return element;
}

function resolveText(value: TooltipValue): string {
  return typeof value === 'string' ? value.trim() : '';
}

function hideTooltip(): void {
  if (showTimer !== null) {
    window.clearTimeout(showTimer);
    showTimer = null;
  }
  if (tooltip) {
    tooltip.classList.remove('is-visible');
    tooltip.style.visibility = 'hidden';
    tooltip.textContent = '';
  }
  currentTarget = null;
  currentAnchor = null;
}

function positionTooltip(target: HTMLElement, anchor: { x: number; y: number } | null): void {
  const element = ensureTooltip();
  const rect = target.getBoundingClientRect();
  element.style.left = '0px';
  element.style.top = '0px';
  element.dataset.placement = 'top';
  const width = element.offsetWidth;
  const height = element.offsetHeight;
  const maxWidth = Math.max(0, window.innerWidth - MARGIN_PX * 2);
  const clampedWidth = Math.min(width, maxWidth);

  // 宽/高较大的元素（例如拖拽分隔条）以鼠标位置为锚点，否则用元素中心。
  const anchorX = anchor ? anchor.x : rect.left + rect.width / 2;
  const anchorY = anchor
    ? Math.min(Math.max(anchor.y, rect.top + 6), rect.bottom - 6)
    : rect.top + rect.height / 2;

  let left = anchorX - clampedWidth / 2;
  left = Math.min(Math.max(MARGIN_PX, left), window.innerWidth - clampedWidth - MARGIN_PX);

  let placement: 'top' | 'bottom' = 'top';
  let top = anchorY - height - GAP_PX;
  if (top < MARGIN_PX) {
    placement = 'bottom';
    top = anchorY + GAP_PX;
  }
  if (top + height > window.innerHeight - MARGIN_PX) {
    top = Math.max(MARGIN_PX, window.innerHeight - height - MARGIN_PX);
  }

  const arrowLeft = Math.min(
    Math.max(anchorX - left, 10),
    Math.max(10, clampedWidth - 10),
  );

  element.style.left = `${Math.round(left)}px`;
  element.style.top = `${Math.round(top)}px`;
  element.style.setProperty('--tip-arrow-left', `${Math.round(arrowLeft)}px`);
  element.dataset.placement = placement;
}

function showTooltip(target: HTMLElement, anchor: { x: number; y: number } | null): void {
  const text = texts.get(target) ?? '';
  if (text === '') {
    return;
  }
  const element = ensureTooltip();
  element.textContent = text;
  element.style.visibility = 'hidden';
  element.classList.remove('is-visible');
  positionTooltip(target, anchor);
  element.style.visibility = 'visible';
  currentTarget = target;
  currentAnchor = anchor;
  // 下一帧再淡入，避免出现在旧的测量位置。
  window.requestAnimationFrame(() => {
    if (currentTarget === target) {
      element.classList.add('is-visible');
    }
  });
}

function scheduleShow(target: HTMLElement, anchor: { x: number; y: number } | null): void {
  if (currentTarget === target) {
    return;
  }
  hideTooltip();
  showTimer = window.setTimeout(() => {
    showTimer = null;
    showTooltip(target, anchor);
  }, SHOW_DELAY_MS);
}

function cancelScheduledShow(): void {
  if (showTimer !== null) {
    window.clearTimeout(showTimer);
    showTimer = null;
  }
}

interface TooltipListeners {
  onEnter: (event: MouseEvent) => void;
  onLeave: () => void;
  onFocus: () => void;
  onBlur: () => void;
  onPointerDown: () => void;
}

const listeners = new WeakMap<HTMLElement, TooltipListeners>();

function bindEvents(element: HTMLElement, text: string): void {
  texts.set(element, text);
  if (listeners.has(element)) {
    return;
  }
  const handlers: TooltipListeners = {
    onEnter: (event) => scheduleShow(element, { x: event.clientX, y: event.clientY }),
    onLeave: () => {
      cancelScheduledShow();
      if (currentTarget === element) {
        hideTooltip();
      }
    },
    onFocus: () => {
      // 仅键盘聚焦时显示，避免点击后浮窗停留在按钮旁。
      if (element.matches(':focus-visible')) {
        scheduleShow(element, null);
      }
    },
    onBlur: () => {
      cancelScheduledShow();
      if (currentTarget === element) {
        hideTooltip();
      }
    },
    onPointerDown: () => {
      cancelScheduledShow();
      hideTooltip();
    },
  };
  listeners.set(element, handlers);
  element.addEventListener('mouseenter', handlers.onEnter);
  element.addEventListener('mouseleave', handlers.onLeave);
  element.addEventListener('focus', handlers.onFocus);
  element.addEventListener('blur', handlers.onBlur);
  element.addEventListener('pointerdown', handlers.onPointerDown);
}

function unbindEvents(element: HTMLElement): void {
  const handlers = listeners.get(element);
  if (!handlers) {
    return;
  }
  element.removeEventListener('mouseenter', handlers.onEnter);
  element.removeEventListener('mouseleave', handlers.onLeave);
  element.removeEventListener('focus', handlers.onFocus);
  element.removeEventListener('blur', handlers.onBlur);
  element.removeEventListener('pointerdown', handlers.onPointerDown);
  listeners.delete(element);
  texts.delete(element);
  if (currentTarget === element) {
    hideTooltip();
  }
}

function handleGlobalDismiss(): void {
  cancelScheduledShow();
  hideTooltip();
}

let globalDismissBound = false;
function bindGlobalDismiss(): void {
  if (globalDismissBound || typeof window === 'undefined') {
    return;
  }
  globalDismissBound = true;
  window.addEventListener('scroll', handleGlobalDismiss, true);
  window.addEventListener('resize', handleGlobalDismiss);
  window.addEventListener('blur', handleGlobalDismiss);
}

bindGlobalDismiss();

/** 全局注册为 v-tip。 */
export const tooltipDirective: Directive<HTMLElement, TooltipValue> = {
  mounted(element, binding) {
    bindEvents(element, resolveText(binding.value));
  },
  updated(element, binding) {
    const text = resolveText(binding.value);
    texts.set(element, text);
    if (currentTarget === element && text !== '') {
      const elementTooltip = ensureTooltip();
      elementTooltip.textContent = text;
      positionTooltip(element, currentAnchor);
    }
    if (text === '' && currentTarget === element) {
      hideTooltip();
    }
  },
  beforeUnmount(element) {
    unbindEvents(element);
  },
};

declare module '@vue/runtime-core' {
  interface GlobalDirectives {
    VTip: typeof tooltipDirective;
  }
}
