// 左栏“当前通道配置”的表单草稿模型。
//
// 单通道产品只保留一份草稿：切换传输类型时整体替换参数表单，但各类型的
// 已填值仍保留在草稿里，切回来不会丢。草稿是扁平结构，便于在 Vue 模板里
// 直接用 v-model 绑定，最后由 draftToTransportConfig 转成 IPC 契约类型。

import type {
  ForwardConfig,
  ReconnectConfig,
  TransportConfig,
  TransportKind,
} from './ipc';

/** 转发模式：关闭 / 定向转发 / 服务端广播。 */
export type ForwardMode = 'off' | 'directed' | 'server';
/** 定向转发的目标类型。 */
export type ForwardTargetKind = 'tcpClient' | 'serial';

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

  // 转发（仅源通道 kind === 'serial' 或 'tcpClient' 可用；其他源类型不传 forward）
  forwardMode: ForwardMode;
  forwardTargetKind: ForwardTargetKind;
  forwardTcpRemoteHost: string;
  forwardTcpRemotePort: number;
  forwardTcpReconnectEnabled: boolean;
  forwardTcpReconnectInitialMs: number;
  forwardTcpReconnectMaxMs: number;
  forwardSerialPortName: string;
  forwardSerialBaudRate: number;
  forwardSerialDataBits: number;
  forwardSerialStopBits: 'one' | 'two';
  forwardSerialParity: 'none' | 'odd' | 'even';
  forwardSerialFlowControl: 'none' | 'software' | 'hardware';
  forwardServerBindAddress: string;
  forwardServerListenPort: number;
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

    forwardMode: 'off',
    forwardTargetKind: 'tcpClient',
    forwardTcpRemoteHost: '127.0.0.1',
    forwardTcpRemotePort: 7000,
    forwardTcpReconnectEnabled: true,
    forwardTcpReconnectInitialMs: 1000,
    forwardTcpReconnectMaxMs: 10000,
    forwardSerialPortName: 'COM5',
    forwardSerialBaudRate: 115200,
    forwardSerialDataBits: 8,
    forwardSerialStopBits: 'one',
    forwardSerialParity: 'none',
    forwardSerialFlowControl: 'none',
    forwardServerBindAddress: '0.0.0.0',
    forwardServerListenPort: 7001,
  };
}

/** 服务端模式（TCP/WS）才需要连接列表。 */
export function supportsConnectionList(kind: TransportKind): boolean {
  return kind === 'tcpServer' || kind === 'wsServer';
}

/** 支持挂载转发通道的源类型：串口与 TCP 客户端。 */
export function supportsForwarding(kind: TransportKind): boolean {
  return kind === 'serial' || kind === 'tcpClient';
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
        maxConnections: null,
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

export const FORWARD_MODE_LABELS: Record<ForwardMode, string> = {
  off: '关闭',
  directed: '定向转发',
  server: '服务端广播',
};

/** 表单草稿 → IPC ForwardConfig；模式为关闭时返回 null（open_channel 传 null）。 */
export function draftToForwardConfig(draft: TransportDraft): ForwardConfig | null {
  if (draft.forwardMode === 'off') {
    return null;
  }
  if (draft.forwardMode === 'server') {
    return {
      mode: 'server',
      target: {
        kind: 'tcpServer',
        bindAddress: draft.forwardServerBindAddress.trim(),
        listenPort: clampInt(draft.forwardServerListenPort, 1, 65535, 7001),
        maxConnections: null,
      },
    };
  }
  if (draft.forwardTargetKind === 'serial') {
    return {
      mode: 'directed',
      target: {
        kind: 'serial',
        portName: draft.forwardSerialPortName.trim(),
        baudRate: clampInt(draft.forwardSerialBaudRate, 50, 4_000_000, 115_200),
        dataBits: clampInt(draft.forwardSerialDataBits, 5, 8, 8),
        stopBits: draft.forwardSerialStopBits,
        parity: draft.forwardSerialParity,
        flowControl: draft.forwardSerialFlowControl,
      },
    };
  }
  return {
    mode: 'directed',
    target: {
      kind: 'tcpClient',
      remoteHost: draft.forwardTcpRemoteHost.trim(),
      remotePort: clampInt(draft.forwardTcpRemotePort, 1, 65535, 7000),
      reconnect: makeReconnect(
        draft.forwardTcpReconnectEnabled,
        draft.forwardTcpReconnectInitialMs,
        draft.forwardTcpReconnectMaxMs,
      ),
    },
  };
}

/** 持久化配置 → 表单草稿；null 表示转发关闭。 */
export function applyForwardConfig(draft: TransportDraft, forward: ForwardConfig | null): void {
  if (!forward) {
    draft.forwardMode = 'off';
    return;
  }
  if (forward.mode === 'server') {
    draft.forwardMode = 'server';
    draft.forwardServerBindAddress = forward.target.bindAddress;
    draft.forwardServerListenPort = forward.target.listenPort;
    return;
  }
  draft.forwardMode = 'directed';
  const target = forward.target;
  if (target.kind === 'serial') {
    draft.forwardTargetKind = 'serial';
    draft.forwardSerialPortName = target.portName;
    draft.forwardSerialBaudRate = target.baudRate;
    draft.forwardSerialDataBits = target.dataBits;
    draft.forwardSerialStopBits = target.stopBits;
    draft.forwardSerialParity = target.parity;
    draft.forwardSerialFlowControl = target.flowControl;
    return;
  }
  draft.forwardTargetKind = 'tcpClient';
  draft.forwardTcpRemoteHost = target.remoteHost;
  draft.forwardTcpRemotePort = target.remotePort;
  draft.forwardTcpReconnectEnabled = target.reconnect.enabled;
  draft.forwardTcpReconnectInitialMs = target.reconnect.initialDelayMs;
  draft.forwardTcpReconnectMaxMs = target.reconnect.maxDelayMs;
}

/** 转发目标摘要：定向显示 TCP/串口，服务端显示监听地址。 */
export function describeForwardConfig(forward: ForwardConfig): string {
  if (forward.mode === 'server') {
    return `${forward.target.bindAddress}:${forward.target.listenPort}`;
  }
  if (forward.target.kind === 'serial') {
    return `串口 ${forward.target.portName}`;
  }
  return `TCP ${forward.target.remoteHost}:${forward.target.remotePort}`;
}

function isInvalidPort(value: unknown): boolean {
  const port = Number(value);
  return !Number.isInteger(port) || port < 1 || port > 65535;
}

/**
 * 打开前的前端校验，与后端 validate_against 保持一致的可见提示：
 * 源串口不能作为定向串口目标，源 TCP 客户端不能作为定向 TCP 目标；
 * 地址/端口不能为空。
 */
export function validateForwardDraft(draft: TransportDraft, sourceKind: TransportKind): string {
  if (draft.forwardMode === 'off') {
    return '';
  }
  if (draft.forwardMode === 'server') {
    if (draft.forwardServerBindAddress.trim() === '') {
      return '请填写转发监听地址';
    }
    if (isInvalidPort(draft.forwardServerListenPort)) {
      return '转发监听端口需在 1-65535 之间';
    }
    return '';
  }
  if (draft.forwardTargetKind === 'serial') {
    const target = draft.forwardSerialPortName.trim();
    if (target === '') {
      return '请选择转发目标串口';
    }
    if (
      sourceKind === 'serial' &&
      target.toLowerCase() === draft.serialPortName.trim().toLowerCase()
    ) {
      return '转发目标串口不能与源串口相同';
    }
    return '';
  }
  if (draft.forwardTcpRemoteHost.trim() === '') {
    return '请填写转发目标的远端地址';
  }
  if (isInvalidPort(draft.forwardTcpRemotePort)) {
    return '转发目标端口需在 1-65535 之间';
  }
  if (
    sourceKind === 'tcpClient' &&
    draft.forwardTcpRemoteHost.trim().toLowerCase() === draft.tcpRemoteHost.trim().toLowerCase() &&
    Number(draft.forwardTcpRemotePort) === Number(draft.tcpRemotePort)
  ) {
    return '转发目标不能与源 TCP 客户端相同';
  }
  return '';
}
