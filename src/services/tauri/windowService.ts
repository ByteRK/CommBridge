// 无边框标题栏的窗口控制；只暴露最小/最大化/关闭/装饰开关四个能力。

import { invoke } from '@tauri-apps/api/core';

export async function setSystemTitleBar(enabled: boolean): Promise<void> {
  await invoke('set_system_title_bar', { enabled });
}

export async function minimizeWindow(): Promise<void> {
  await invoke('window_minimize');
}

/** 切换最大化/还原，返回切换后的最大化状态。 */
export async function toggleMaximizeWindow(): Promise<boolean> {
  return invoke<boolean>('window_toggle_maximize');
}

export async function isWindowMaximized(): Promise<boolean> {
  return invoke<boolean>('window_is_maximized');
}

export async function closeWindow(): Promise<void> {
  await invoke('window_close');
}
