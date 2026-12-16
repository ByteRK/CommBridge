export type ChannelRole = 'primary' | 'forward';
export type DisplayFormat = 'ascii' | 'utf8' | 'hex';
export type LineEnding = 'none' | 'cr' | 'lf' | 'crlf';
export type ChannelState = 'closed' | 'opening' | 'reconnecting' | 'open' | 'error';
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
  /** null/缺省表示不限制连接数；转发服务端由转发配置决定。 */
  maxConnections?: number | null;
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

/** 转发的定向目标：TCP 客户端或串口。 */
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

/** 转发的目标通道；源通道必须是串口或 TCP 客户端（primary）。 */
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
  /** 转发服务端：是否把主通道（串口/TCP 客户端）数据写给该客户端；其他模式恒为 true。 */
  txEnabled: boolean;
  /** 转发服务端：是否把该客户端的 RX 转发给主通道；同一时间最多一台。 */
  rxEnabled: boolean;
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

/** 外观偏好：system 跟随系统；dark/light 为用户显式选择。 */
export type Theme = 'system' | 'dark' | 'light';

export interface UiConfig {
  theme: Theme;
  format: DisplayFormat;
  showHexOffset: boolean;
  bufferLimitBytes: number;
  /** [左栏, 右栏] 宽度，单位 CSS px。 */
  columnWidthsPx: [number, number];
  /** 数据区字号 12–20。 */
  fontSizePx: number;
  /** true 使用系统标题栏；false（默认）使用无边框自绘标题栏。 */
  useSystemTitleBar: boolean;
  /** 转发服务端：新设备接入时自动放行 RX，持有者断开后自动接管。 */
  autoAllowForwardRx: boolean;
}

export interface LogConfig {
  lastDirectory: string | null;
  isTimestampEnabled: boolean;
  timestampFormat: string;
}

/** 脚本库条目；源码在 data/scripts/<id>.rhai。 */
export interface ScriptMeta {
  id: string;
  name: string;
  intervalMs: number;
}

export interface ScriptLibrary {
  activeId: string;
  enabled: boolean;
  scripts: ScriptMeta[];
}

export interface ScriptDetail {
  id: string;
  name: string;
  source: string;
  intervalMs: number;
}

/** 脚本语法检查结果：1-based 行/列，指向第一个语法错误。 */
export interface ScriptDiagnostic {
  line: number;
  column: number;
  message: string;
}

export interface ScriptState {
  running: boolean;
  name: string | null;
  error: string | null;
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

/** 常用指令条目：点击回填发送框，备注只用于列表展示。 */
export interface CommandItem {
  id: number;
  content: string;
  note: string;
}

/** 常用指令分组；数组顺序即显示/发送排序。 */
export interface CommandGroup {
  id: number;
  name: string;
  items: CommandItem[];
}

/** 本机网卡地址（用于服务端监听地址下拉）。 */
export interface LocalAddress {
  address: string;
  interface: string;
}

export interface AppConfig {
  schemaVersion: number;
  lastChannel: TransportConfig | null;
  lastForward: ForwardConfig | null;
  log: LogConfig;
  ui: UiConfig;
  /** 常用指令（替代原发送历史）。旧配置缺失时按空列表处理。 */
  commands: CommandGroup[];
  /** 脚本库元数据；源码按 id 存放。 */
  script: ScriptLibrary;
}

export interface ConfigView {
  config: AppConfig;
  isPersistenceEnabled: boolean;
  error: string | null;
  path: string;
}
