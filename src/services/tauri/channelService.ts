// 所有 Tauri 调用集中在这里；组件不直接 invoke。

import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AppConfig,
  AppNoticeEvent,
  ChannelRole,
  ChannelSnapshot,
  ChannelStateEvent,
  ConfigView,
  ConnectionListEvent,
  DisplayFormat,
  ForwardConfig,
  HistoryView,
  LogOptions,
  LogState,
  ParserInfo,
  SendDataRequest,
  SendResult,
  SerialPortInfo,
  StatsEvent,
  TransportConfig,
} from '../../types/ipc';

export function createDataChannel(onFrame: (buffer: ArrayBuffer) => void): Channel<ArrayBuffer> {
  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = onFrame;
  return channel;
}

export async function attachDataChannel(channel: Channel<ArrayBuffer>): Promise<void> {
  await invoke('attach_data_channel', { channel });
}

export async function openChannel(
  config: TransportConfig,
  forward: ForwardConfig | null = null,
): Promise<ChannelSnapshot> {
  return invoke<ChannelSnapshot>('open_channel', { config, forward });
}

export async function closeChannel(role: ChannelRole = 'primary'): Promise<void> {
  await invoke('close_channel', { role });
}

export async function sendData(request: SendDataRequest): Promise<SendResult> {
  return invoke<SendResult>('send_data', { request });
}

export async function setDisplayFormat(
  role: ChannelRole,
  format: DisplayFormat,
  showHexOffset: boolean,
): Promise<void> {
  await invoke('set_display_format', { request: { role, format, showHexOffset } });
}

export async function clearBuffer(role: ChannelRole = 'primary'): Promise<void> {
  await invoke('clear_buffer', { role });
}

export async function disconnectConnection(
  role: ChannelRole,
  connectionId: number,
): Promise<void> {
  await invoke('disconnect_connection', { role, connectionId });
}

export async function listSerialPorts(): Promise<SerialPortInfo[]> {
  return invoke<SerialPortInfo[]>('list_serial_ports');
}

export async function getStats(): Promise<StatsEvent> {
  return invoke<StatsEvent>('get_stats');
}

export async function setBufferLimit(limitBytes: number): Promise<void> {
  await invoke('set_buffer_limit', { limitBytes });
}

export async function startLog(directory: string): Promise<LogState> {
  return invoke<LogState>('start_log', { directory });
}

export async function stopLog(): Promise<LogState> {
  return invoke<LogState>('stop_log');
}

export async function setLogOptions(request: LogOptions): Promise<LogState> {
  return invoke<LogState>('set_log_options', { request });
}

export async function pickLogDirectory(): Promise<string | null> {
  return invoke<string | null>('pick_log_directory');
}

export async function listHistory(): Promise<HistoryView> {
  return invoke<HistoryView>('list_history');
}

export async function setHistoryPinned(id: number, isPinned: boolean): Promise<HistoryView> {
  return invoke<HistoryView>('set_history_pinned', { id, isPinned });
}

export async function deleteHistory(id: number): Promise<HistoryView> {
  return invoke<HistoryView>('delete_history', { id });
}

export async function clearHistory(includePinned: boolean): Promise<HistoryView> {
  return invoke<HistoryView>('clear_history', { includePinned });
}

export async function listParsers(): Promise<ParserInfo[]> {
  return invoke<ParserInfo[]>('list_parsers');
}

export async function setParser(name: string): Promise<void> {
  await invoke('set_parser', { name });
}

export async function loadConfig(): Promise<ConfigView> {
  return invoke<ConfigView>('load_config');
}

export async function saveConfig(config: AppConfig): Promise<void> {
  await invoke('save_config', { config });
}

export function onChannelStateChanged(handler: (payload: ChannelStateEvent) => void): Promise<UnlistenFn> {
  return listen<ChannelStateEvent>('channel_state_changed', (event) => handler(event.payload));
}

export function onStatsUpdated(handler: (payload: StatsEvent) => void): Promise<UnlistenFn> {
  return listen<StatsEvent>('stats_updated', (event) => handler(event.payload));
}

export function onConnectionListChanged(
  handler: (payload: ConnectionListEvent) => void,
): Promise<UnlistenFn> {
  return listen<ConnectionListEvent>('connection_list_changed', (event) => handler(event.payload));
}

export function onAppNotice(handler: (payload: AppNoticeEvent) => void): Promise<UnlistenFn> {
  return listen<AppNoticeEvent>('app_notice', (event) => handler(event.payload));
}

export function onLogStateChanged(handler: (payload: LogState) => void): Promise<UnlistenFn> {
  return listen<LogState>('log_state_changed', (event) => handler(event.payload));
}

export function onHistoryChanged(handler: (payload: HistoryView) => void): Promise<UnlistenFn> {
  return listen<HistoryView>('history_changed', (event) => handler(event.payload));
}
