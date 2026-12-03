export type ChannelRole = 'primary' | 'forward';
export type DisplayFormat = 'ascii' | 'utf8' | 'hex';
export type LineEnding = 'none' | 'cr' | 'lf' | 'crlf';
export type ChannelState = 'closed' | 'opening' | 'open' | 'error';
export type ConnectionState = 'connected' | 'disconnected';

export interface ReconnectConfig {
  enabled: boolean;
  initialDelayMs: number;
  maxDelayMs: number;
}

export interface SerialConfig {
  kind: 'serial';
  portName: string;
  baudRate: number;
  dataBits: number;
  stopBits: 'one' | 'two';
  parity: 'none' | 'odd' | 'even';
  flowControl: 'none' | 'software' | 'hardware';
}

export interface TcpClientConfig {
  kind: 'tcpClient';
  remoteHost: string;
  remotePort: number;
  reconnect: ReconnectConfig;
}

export interface TcpServerConfig {
  kind: 'tcpServer';
  bindAddress: string;
  listenPort: number;
}

export interface UdpConfig {
  kind: 'udp';
  bindAddress: string;
  bindPort: number;
  remoteHost: string;
  remotePort: number;
}

export interface UdpBroadcastConfig {
  kind: 'udpBroadcast';
  bindAddress: string;
  bindPort: number;
  broadcastAddress: string;
  broadcastPort: number;
}

export interface WsClientConfig {
  kind: 'wsClient';
  url: string;
  subprotocol: string | null;
  pingIntervalMs: number;
  pongTimeoutMs: number;
  reconnect: ReconnectConfig;
}

export interface WsServerConfig {
  kind: 'wsServer';
  bindAddress: string;
  listenPort: number;
  subprotocol: string | null;
}

export type TransportKind =
  | 'serial'
  | 'tcpClient'
  | 'tcpServer'
  | 'udp'
  | 'udpBroadcast'
  | 'wsClient'
  | 'wsServer';

export type TransportConfig =
  | SerialConfig
  | TcpClientConfig
  | TcpServerConfig
  | UdpConfig
  | UdpBroadcastConfig
  | WsClientConfig
  | WsServerConfig;

/** 串口转发的定向目标：TCP 客户端或另一个串口。 */
export type ForwardTarget =
  | {
      kind: 'tcpClient';
      remoteHost: string;
      remotePort: number;
      reconnect: ReconnectConfig;
    }
  | {
      kind: 'serial';
      portName: string;
      baudRate: number;
      dataBits: number;
      stopBits: 'one' | 'two';
      parity: 'none' | 'odd' | 'even';
      flowControl: 'none' | 'software' | 'hardware';
    };

/** 串口转发的目标通道；源通道必须是串口（primary）。 */
export type ForwardConfig =
  | { mode: 'directed'; target: ForwardTarget }
  | { mode: 'server'; target: TcpServerConfig };

/** Rust `SendTarget`：`"active"` | `{ connection: id }` | `"broadcast"`。 */
export type SendTarget = 'active' | { connection: number } | 'broadcast';

export interface SerialPortInfo {
  portName: string;
  portType: string;
  vid: number | null;
  pid: number | null;
}

export interface ChannelStats {
  rxBytesTotal: number;
  txBytesTotal: number;
  rxBytesPerSecond: number;
  txBytesPerSecond: number;
  bufferBytes: number;
  bufferLimitBytes: number;
}

export interface ConnectionInfo {
  id: number;
  label: string;
  state: ConnectionState;
  rxBytes: number;
  txBytes: number;
}

export interface ChannelSnapshot {
  role: ChannelRole;
  state: ChannelState;
  format: DisplayFormat;
  showHexOffset: boolean;
  bufferBytes: number;
  bufferLimitBytes: number;
  stats: ChannelStats;
}

export interface SendDataRequest {
  role: ChannelRole;
  content: string;
  format: DisplayFormat;
  lineEnding: LineEnding;
  target: SendTarget;
}

export interface SendResult {
  bytesWritten: number;
}

export interface ChannelStateEvent {
  role: ChannelRole;
  state: ChannelState;
  error: string | null;
}

export interface StatsEvent {
  role: ChannelRole;
  stats: ChannelStats;
}

export interface ConnectionListEvent {
  role: ChannelRole;
  connections: ConnectionInfo[];
}

export interface AppNoticeEvent {
  level: 'info' | 'warning' | 'error';
  code: string;
  message: string;
}

export type Theme = 'dark' | 'light';

export interface UiConfig {
  theme: Theme;
  format: DisplayFormat;
  showHexOffset: boolean;
  bufferLimitBytes: number;
  /** [左栏, 右栏] 宽度，单位 CSS px。 */
  columnWidthsPx: [number, number];
  /** 数据区字号 12–16。 */
  fontSizePx: number;
  /** true 使用系统标题栏；false（默认）使用无边框自绘标题栏。 */
  useSystemTitleBar: boolean;
}

export interface LogConfig {
  lastDirectory: string | null;
  isTimestampEnabled: boolean;
  timestampFormat: string;
}

export interface LogOptions {
  isTimestampEnabled: boolean;
  timestampFormat: string;
}

export interface LogState {
  isActive: boolean;
  directory: string | null;
  error: string | null;
}

export interface HistoryEntry {
  id: number;
  content: string;
  format: DisplayFormat;
  targetLabel: string;
  sentAtMs: number;
  isPinned: boolean;
  bytesWritten: number;
}

export interface HistoryView {
  entries: HistoryEntry[];
  isPersistenceEnabled: boolean;
  error: string | null;
}

export interface ParserInfo {
  name: string;
  label: string;
}

export interface AppConfig {
  schemaVersion: number;
  lastChannel: TransportConfig | null;
  lastForward: ForwardConfig | null;
  parser: string;
  log: LogConfig;
  ui: UiConfig;
}

export interface ConfigView {
  config: AppConfig;
  isPersistenceEnabled: boolean;
  error: string | null;
  path: string;
}
