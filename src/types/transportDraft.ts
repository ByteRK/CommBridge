// 左栏“当前通道配置”的表单草稿模型。
//
// 单通道产品只保留一份草稿：切换传输类型时整体替换参数表单，但各类型的
// 已填值仍保留在草稿里，切回来不会丢。草稿是扁平结构，便于在 Vue 模板里
// 直接用 v-model 绑定，最后由 draftToTransportConfig 转成 IPC 契约类型。

import type {
  ReconnectConfig,
  TransportConfig,
  TransportKind,
} from './ipc';

export interface TransportDraft {
  // serial
  serialPortName: string;
  serialBaudRate: number;
  serialDataBits: number;
  serialStopBits: 'one' | 'two';
  serialParity: 'none' | 'odd' | 'even';
  serialFlowControl: 'none' | 'software' | 'hardware';

  // tcpClient
  tcpRemoteHost: string;
  tcpRemotePort: number;
  tcpReconnectEnabled: boolean;
  tcpReconnectInitialMs: number;
  tcpReconnectMaxMs: number;

  // tcpServer
  tcpBindAddress: string;
  tcpListenPort: number;

  // udp
  udpBindAddress: string;
  udpBindPort: number;
  udpRemoteHost: string;
  udpRemotePort: number;

  // udpBroadcast
  broadcastBindAddress: string;
  broadcastBindPort: number;
  broadcastAddress: string;
  broadcastPort: number;

  // wsClient
  wsUrl: string;
  wsSubprotocol: string;
  wsPingIntervalMs: number;
  wsPongTimeoutMs: number;
  wsReconnectEnabled: boolean;
  wsReconnectInitialMs: number;
  wsReconnectMaxMs: number;

  // wsServer
  wsServerBindAddress: string;
  wsServerListenPort: number;
  wsServerSubprotocol: string;
}

export const TRANSPORT_KINDS: readonly TransportKind[] = [
  'serial',
  'tcpClient',
  'tcpServer',
  'udp',
  'udpBroadcast',
  'wsClient',
  'wsServer',
];

export const TRANSPORT_LABELS: Record<TransportKind, string> = {
  serial: '串口',
  tcpClient: 'TCP 客户端',
  tcpServer: 'TCP 服务端',
  udp: 'UDP',
  udpBroadcast: 'UDP 广播',
  wsClient: 'WebSocket 客户端',
  wsServer: 'WebSocket 服务端',
};

export function createDefaultDraft(): TransportDraft {
  return {
    serialPortName: 'COM4',
    serialBaudRate: 115200,
    serialDataBits: 8,
    serialStopBits: 'one',
    serialParity: 'none',
    serialFlowControl: 'none',

    tcpRemoteHost: '127.0.0.1',
    tcpRemotePort: 9000,
    tcpReconnectEnabled: true,
    tcpReconnectInitialMs: 1000,
    tcpReconnectMaxMs: 10000,

    tcpBindAddress: '0.0.0.0',
    tcpListenPort: 9001,

    udpBindAddress: '0.0.0.0',
    udpBindPort: 8000,
    udpRemoteHost: '127.0.0.1',
    udpRemotePort: 9000,

    broadcastBindAddress: '0.0.0.0',
    broadcastBindPort: 8001,
    broadcastAddress: '255.255.255.255',
    broadcastPort: 9000,

    wsUrl: 'ws://127.0.0.1:9000',
    wsSubprotocol: '',
    wsPingIntervalMs: 15000,
    wsPongTimeoutMs: 5000,
    wsReconnectEnabled: true,
    wsReconnectInitialMs: 1000,
    wsReconnectMaxMs: 10000,

    wsServerBindAddress: '0.0.0.0',
    wsServerListenPort: 9002,
    wsServerSubprotocol: '',
  };
}

/** 服务端模式（TCP/WS，阶段 3 再加入串口转发服务端）才需要连接列表。 */
export function supportsConnectionList(kind: TransportKind): boolean {
  return kind === 'tcpServer' || kind === 'wsServer';
}

function clampInt(value: unknown, min: number, max: number, fallback: number): number {
  const parsed = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(parsed)) {
    return fallback;
  }
  return Math.min(max, Math.max(min, Math.round(parsed)));
}

function makeReconnect(enabled: boolean, initialMs: number, maxMs: number): ReconnectConfig {
  const initialDelayMs = clampInt(initialMs, 100, 600_000, 1000);
  return {
    enabled,
    initialDelayMs,
    maxDelayMs: Math.max(initialDelayMs, clampInt(maxMs, 100, 600_000, 10_000)),
  };
}

function nullableText(value: string): string | null {
  const trimmed = value.trim();
  return trimmed.length === 0 ? null : trimmed;
}

/** 表单草稿 → 后端 IPC 契约（字段与 types/ipc.ts 完全一致）。 */
export function draftToTransportConfig(
  kind: TransportKind,
  draft: TransportDraft,
): TransportConfig {
  switch (kind) {
    case 'serial':
      return {
        kind,
        portName: draft.serialPortName.trim(),
        baudRate: clampInt(draft.serialBaudRate, 50, 4_000_000, 115_200),
        dataBits: clampInt(draft.serialDataBits, 5, 8, 8),
        stopBits: draft.serialStopBits,
        parity: draft.serialParity,
        flowControl: draft.serialFlowControl,
      };
    case 'tcpClient':
      return {
        kind,
        remoteHost: draft.tcpRemoteHost.trim(),
        remotePort: clampInt(draft.tcpRemotePort, 1, 65535, 9000),
        reconnect: makeReconnect(
          draft.tcpReconnectEnabled,
          draft.tcpReconnectInitialMs,
          draft.tcpReconnectMaxMs,
        ),
      };
    case 'tcpServer':
      return {
        kind,
        bindAddress: draft.tcpBindAddress.trim(),
        listenPort: clampInt(draft.tcpListenPort, 1, 65535, 9001),
      };
    case 'udp':
      return {
        kind,
        bindAddress: draft.udpBindAddress.trim(),
        bindPort: clampInt(draft.udpBindPort, 1, 65535, 8000),
        remoteHost: draft.udpRemoteHost.trim(),
        remotePort: clampInt(draft.udpRemotePort, 1, 65535, 9000),
      };
    case 'udpBroadcast':
      return {
        kind,
        bindAddress: draft.broadcastBindAddress.trim(),
        bindPort: clampInt(draft.broadcastBindPort, 1, 65535, 8001),
        broadcastAddress: draft.broadcastAddress.trim(),
        broadcastPort: clampInt(draft.broadcastPort, 1, 65535, 9000),
      };
    case 'wsClient':
      return {
        kind,
        url: draft.wsUrl.trim(),
        subprotocol: nullableText(draft.wsSubprotocol),
        pingIntervalMs: clampInt(draft.wsPingIntervalMs, 1000, 600_000, 15_000),
        pongTimeoutMs: clampInt(draft.wsPongTimeoutMs, 500, 600_000, 5000),
        reconnect: makeReconnect(
          draft.wsReconnectEnabled,
          draft.wsReconnectInitialMs,
          draft.wsReconnectMaxMs,
        ),
      };
    case 'wsServer':
      return {
        kind,
        bindAddress: draft.wsServerBindAddress.trim(),
        listenPort: clampInt(draft.wsServerListenPort, 1, 65535, 9002),
        subprotocol: nullableText(draft.wsServerSubprotocol),
      };
  }
}

/** 后端配置 → 表单草稿（加载持久化配置时使用，原地写入草稿）。 */
export function applyTransportConfig(draft: TransportDraft, config: TransportConfig): void {
  switch (config.kind) {
    case 'serial':
      draft.serialPortName = config.portName;
      draft.serialBaudRate = config.baudRate;
      draft.serialDataBits = config.dataBits;
      draft.serialStopBits = config.stopBits;
      draft.serialParity = config.parity;
      draft.serialFlowControl = config.flowControl;
      break;
    case 'tcpClient':
      draft.tcpRemoteHost = config.remoteHost;
      draft.tcpRemotePort = config.remotePort;
      draft.tcpReconnectEnabled = config.reconnect.enabled;
      draft.tcpReconnectInitialMs = config.reconnect.initialDelayMs;
      draft.tcpReconnectMaxMs = config.reconnect.maxDelayMs;
      break;
    case 'tcpServer':
      draft.tcpBindAddress = config.bindAddress;
      draft.tcpListenPort = config.listenPort;
      break;
    case 'udp':
      draft.udpBindAddress = config.bindAddress;
      draft.udpBindPort = config.bindPort;
      draft.udpRemoteHost = config.remoteHost;
      draft.udpRemotePort = config.remotePort;
      break;
    case 'udpBroadcast':
      draft.broadcastBindAddress = config.bindAddress;
      draft.broadcastBindPort = config.bindPort;
      draft.broadcastAddress = config.broadcastAddress;
      draft.broadcastPort = config.broadcastPort;
      break;
    case 'wsClient':
      draft.wsUrl = config.url;
      draft.wsSubprotocol = config.subprotocol ?? '';
      draft.wsPingIntervalMs = config.pingIntervalMs;
      draft.wsPongTimeoutMs = config.pongTimeoutMs;
      draft.wsReconnectEnabled = config.reconnect.enabled;
      draft.wsReconnectInitialMs = config.reconnect.initialDelayMs;
      draft.wsReconnectMaxMs = config.reconnect.maxDelayMs;
      break;
    case 'wsServer':
      draft.wsServerBindAddress = config.bindAddress;
      draft.wsServerListenPort = config.listenPort;
      draft.wsServerSubprotocol = config.subprotocol ?? '';
      break;
  }
}
