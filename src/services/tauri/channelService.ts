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
  LocalAddress,
  LogOptions,
  LogState,
  ScriptDetail,
  ScriptDiagnostic,
  ScriptLibrary,
  ScriptState,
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

export async function listLocalAddresses(): Promise<LocalAddress[]> {
  return invoke<LocalAddress[]>('list_local_addresses');
}

export async function setForwardDirection(
  connectionId: number,
  txEnabled?: boolean,
  rxEnabled?: boolean,
): Promise<void> {
  await invoke('set_forward_direction', {
    connectionId,
    txEnabled: txEnabled ?? null,
    rxEnabled: rxEnabled ?? null,
  });
}

export async function setAutoAllowForwardRx(enabled: boolean): Promise<void> {
  await invoke('set_auto_allow_forward_rx', { enabled });
}

export async function scriptLibrary(): Promise<ScriptLibrary> {
  return invoke<ScriptLibrary>('script_library');
}

export async function scriptDetail(id: string): Promise<ScriptDetail> {
  return invoke<ScriptDetail>('script_detail', { id });
}

/** 编译检查脚本源码；返回 null 表示语法正确。 */
export async function validateScript(source: string): Promise<ScriptDiagnostic | null> {
  return invoke<ScriptDiagnostic | null>('validate_script', { source });
}

export async function saveScript(request: {
  id: string;
  name: string;
  source: string;
  intervalMs: number;
}): Promise<ScriptDetail> {
  return invoke<ScriptDetail>('save_script', { request });
}

export async function createScript(request: {
  name: string;
  source: string;
  intervalMs: number;
}): Promise<ScriptDetail> {
  return invoke<ScriptDetail>('create_script', { request });
}

export async function deleteScript(id: string): Promise<ScriptLibrary> {
  return invoke<ScriptLibrary>('delete_script', { id });
}

export async function setActiveScript(id: string): Promise<ScriptLibrary> {
  return invoke<ScriptLibrary>('set_active_script', { id });
}

/** 调整脚本在库中的顺序（-1 上移 / +1 下移），返回新的库快照。 */
export async function moveScript(id: string, delta: number): Promise<ScriptLibrary> {
  return invoke<ScriptLibrary>('move_script', { id, delta });
}

export async function setScriptEnabled(enabled: boolean): Promise<ScriptLibrary> {
  return invoke<ScriptLibrary>('set_script_enabled', { enabled });
}

export async function scriptState(): Promise<ScriptState> {
  return invoke<ScriptState>('script_state');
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

export function onScriptStateChanged(
  handler: (payload: ScriptState) => void,
): Promise<UnlistenFn> {
  return listen<ScriptState>('script_state_changed', (event) => handler(event.payload));
}
