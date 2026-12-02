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

export type TransportConfig = SerialConfig | TcpClientConfig | TcpServerConfig;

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
}

export interface AppConfig {
  schemaVersion: number;
  lastChannel: TransportConfig | null;
  ui: UiConfig;
}

export interface ConfigView {
  config: AppConfig;
  isPersistenceEnabled: boolean;
  error: string | null;
  path: string;
}
