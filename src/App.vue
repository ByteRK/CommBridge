<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Channel } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import AboutDialog from './components/AboutDialog.vue';
import AppSelect from './components/AppSelect.vue';
import BufferSettingsDialog from './components/BufferSettingsDialog.vue';
import CommandEditorDialog from './components/CommandEditorDialog.vue';
import CommandPanel from './components/CommandPanel.vue';
import ConnectionList from './components/ConnectionList.vue';
import FlowRail from './components/FlowRail.vue';
import ForwardPanel from './components/ForwardPanel.vue';
import LogSettingsDialog from './components/LogSettingsDialog.vue';
import ReceivePanel from './components/ReceivePanel.vue';
import ScriptManagerDialog from './components/ScriptManagerDialog.vue';
import SendPanel from './components/SendPanel.vue';
import StatusBar from './components/StatusBar.vue';
import TitleBar from './components/TitleBar.vue';
import TransportConfigPanel from './components/TransportConfigPanel.vue';
import type { SelectOption } from './components/select';
import {
  APP_VERSION,
  BUFFER_LIMIT_MIB_MAX,
  BUFFER_LIMIT_MIB_MIN,
  BUFFER_LIMIT_MIB_STEP,
  COLUMN_WIDTH_STEP_PX,
  COMPACT_BREAKPOINT_PX,
  CONFIG_PERSIST_DEBOUNCE_MS,
  DEFAULT_COLUMN_WIDTHS,
  DEFAULT_FONT_SIZE_PX,
  FLUSH_INTERVAL_MS,
  FONT_SIZE_MAX_PX,
  FONT_SIZE_MIN_PX,
  FONT_SIZE_OPTIONS,
  LEFT_COLUMN_MAX_PX,
  LEFT_COLUMN_MIN_PX,
  LOG_OPTIONS_DEBOUNCE_MS,
  LOG_TIMESTAMP_FORMAT_DEFAULT,
  LOG_TIMESTAMP_FORMAT_LEGACY,
  MIB_BYTES,
  RIGHT_COLUMN_MAX_PX,
  RIGHT_COLUMN_MIN_PX,
} from './constants';
import {
  decodeDataFrame,
  FRAME_KIND_DROP,
  FRAME_KIND_ENTRY,
  FRAME_KIND_RESET,
} from './display/binaryFrame';
import { DisplayBuffer, type DisplayBlock } from './display/displayBuffer';
import {
  attachDataChannel,
  clearBuffer,
  closeChannel,
  createDataChannel,
  disconnectConnection,
  getStats,
  listLocalAddresses,
  listSerialPorts,
  loadConfig,
  onAppNotice,
  onChannelStateChanged,
  onConnectionListChanged,
  onLogStateChanged,
  onScriptStateChanged,
  onStatsUpdated,
  openChannel,
  pickLogDirectory,
  saveConfig,
  scriptLibrary as fetchScriptLibrary,
  scriptState as fetchScriptState,
  sendData,
  setActiveScript,
  setAutoAllowForwardRx,
  setBufferLimit,
  setDisplayFormat,
  setForwardDirection,
  setLogOptions,
  setScriptEnabled,
  startLog,
  stopLog,
} from './services/tauri/channelService';
import {
  isWindowMaximized,
  setSystemTitleBar,
  toggleMaximizeWindow,
} from './services/tauri/windowService';
import type {
  AppConfig,
  ChannelState,
  ChannelStats,
  CommandGroup,
  CommandItem,
  ConnectionInfo,
  DisplayFormat,
  ForwardConfig,
  LineEnding,
  LocalAddress,
  LogState,
  ScriptLibrary,
  ScriptState,
  SerialPortInfo,
  SendTarget,
  Theme,
  TransportConfig,
  TransportKind,
} from './types/ipc';
import {
  applyForwardConfig,
  applyTransportConfig,
  createDefaultDraft,
  describeForwardConfig,
  draftToForwardConfig,
  draftToTransportConfig,
  FORWARD_MODE_LABELS,
  supportsConnectionList,
  supportsForwarding,
  TRANSPORT_LABELS,
  validateForwardDraft,
  type ForwardMode,
} from './types/transportDraft';
import { channelStateIcon, channelStateLabel } from './utils/format';
import { formatHexText } from './utils/hex';
import { directoryName, joinDirectory } from './utils/path';
import { sendTargetLabel } from './utils/sendTarget';

// ---------------------------------------------------------------------------
// 低频 UI 状态。高频接收块只放 DisplayBuffer + shallowRef，30ms 批量刷新。
// ---------------------------------------------------------------------------

function createEmptyStats(): ChannelStats {
  return {
    rxBytesTotal: 0,
    txBytesTotal: 0,
    rxBytesPerSecond: 0,
    txBytesPerSecond: 0,
    bufferBytes: 0,
    bufferLimitBytes: 0,
  };
}

const transportKind = ref<TransportKind>('serial');
/** 7 种传输的参数草稿（扁平结构，切换类型不丢已填值）。 */
const draft = reactive(createDefaultDraft());
/** 外观偏好：system 跟随系统（默认，符合 HIG），dark/light 为用户显式选择。 */
const theme = ref<Theme>('system');
/** 系统外观查询对象只创建一次，change 时更新 systemDark，避免每次渲染新建 matchMedia。 */
const darkMedia = window.matchMedia('(prefers-color-scheme: dark)');
const systemDark = ref(darkMedia.matches);
/** 三态切换按钮的文案。 */
const THEME_LABELS: Record<Theme, string> = {
  system: '跟随系统',
  light: '浅色',
  dark: '深色',
};
/** true 使用系统标题栏；false（默认）使用自绘无边框标题栏。 */
const useSystemTitleBar = ref(false);
const titleBarBusy = ref(false);
const format = ref<DisplayFormat>('ascii');
const showHexOffset = ref(false);
/** 转发服务端：自动把 RX 交给第一台/最早在线设备。 */
const autoAllowForwardRx = ref(true);

const lineEnding = ref<LineEnding>('none');
const channelState = ref<ChannelState>('closed');
const channelError = ref('');
const noticeMessage = ref('');
const persistenceEnabled = ref(true);
const configPath = ref('');
const hasOverflow = ref(false);

const sendContent = ref('');
const sendError = ref('');
const sendInfo = ref('');
/**
 * 手动发送进度：只用来驱动发送按钮的“发送中…”外观与置灰。
 * 快速发送不会置真（延迟 SENDING_INDICATOR_DELAY_MS 后才显示），
 * 避免按钮闪一下；定时发送也不复用这个标记，否则每个周期都会闪。
 */
const isSending = ref(false);
/** 发送通常几毫秒就结束，立刻显示“发送中…”反而会让按钮闪一下。 */
const SENDING_INDICATOR_DELAY_MS = 200;
let sendingIndicatorTimer: number | null = null;
/** 手动/定时发送共用的互斥标记，防止两次写入重叠；不参与渲染。 */
let sendInFlight = false;
const sendTarget = ref<SendTarget>('active');
const autoSendEnabled = ref(false);
const autoSendIntervalMs = ref(1000);

// 常用指令（替代发送历史）：分组、排序与备注全部随配置持久化。
const commandGroups = ref<CommandGroup[]>([]);
const activeCommandGroupId = ref<number | null>(null);
const commandEditorVisible = ref(false);
const aboutVisible = ref(false);

// 日志：默认关闭，选项随配置持久化但不自动开启。
const logState = ref<LogState>({ isActive: false, directory: null, error: null });
const logLastDirectory = ref<string | null>(null);
const logTimestampEnabled = ref(true);
/** 已生效/已持久化的格式。 */
const logTimestampFormat = ref(LOG_TIMESTAMP_FORMAT_DEFAULT);
/** 输入框当前文本（可能尚未通过后端校验）。 */
const logTimestampFormatInput = ref(LOG_TIMESTAMP_FORMAT_DEFAULT);
const logError = ref('');
const logBusy = ref(false);

// 接收缓冲上限（MiB），随 ui.bufferLimitBytes 持久化。
const bufferLimitMiB = ref(4);
const bufferLimitError = ref('');
const bufferDialogVisible = ref(false);
const logDialogVisible = ref(false);

// 脚本库：当前脚本、启用状态与运行状态。
const scriptLibrary = ref<ScriptLibrary>({ activeId: '', enabled: false, scripts: [] });
const scriptState = ref<ScriptState>({ running: false, name: null, error: null });
const scriptManagerVisible = ref(false);

const serialPorts = ref<SerialPortInfo[]>([]);
const localAddresses = ref<LocalAddress[]>([]);
const connections = ref<ConnectionInfo[]>([]);
const disconnectingIds = ref<number[]>([]);
const rightPanelVisible = ref(true);
const leftPanelVisible = ref(true);
/** 窄窗口（内宽 < 1024）下右栏以抽屉展示。 */
const isCompact = ref(
  typeof window !== 'undefined'
    ? window.matchMedia(`(max-width: ${COMPACT_BREAKPOINT_PX - 1}px)`).matches
    : false,
);
const drawerOpen = ref(false);

// 三栏宽度（[左栏, 右栏] px）与数据区字号，均持久化到 ui。
const columnWidths = ref<[number, number]>([
  DEFAULT_COLUMN_WIDTHS[0],
  DEFAULT_COLUMN_WIDTHS[1],
]);
const fontSizePx = ref(DEFAULT_FONT_SIZE_PX);
const draggingSide = ref<'left' | 'right' | null>(null);
let dragStartX = 0;
let dragStartWidth = 0;
let compactMedia: MediaQueryList | null = null;

// 转发通道（角色 forward）：与 primary 并行推送状态/统计/连接列表。
const forwardState = ref<ChannelState>('closed');
const forwardError = ref('');
const forwardConnections = ref<ConnectionInfo[]>([]);
const forwardDisconnectingIds = ref<number[]>([]);
/** 本次打开实际挂载的转发配置；null 表示未开启转发。 */
const activeForward = ref<ForwardConfig | null>(null);

const blocks = shallowRef<DisplayBlock[]>([]);
const stats = ref<ChannelStats>(createEmptyStats());

const isOpen = computed(() => channelState.value === 'open');
const isOpening = computed(() => channelState.value === 'opening');
const isReconnecting = computed(() => channelState.value === 'reconnecting');
const supportsConnections = computed(() => supportsConnectionList(transportKind.value));
const transportLabel = computed(() => TRANSPORT_LABELS[transportKind.value]);

/** 实际生效的外观：system 时取系统偏好，否则取用户显式选择；tokens.css 只认 dark/light。 */
const resolvedTheme = computed<'dark' | 'light'>(() => {
  if (theme.value === 'system') {
    return systemDark.value ? 'dark' : 'light';
  }
  return theme.value;
});
const themeLabel = computed(() => THEME_LABELS[theme.value]);
/** 外观三态图标：与文字标签一起表示当前值，避免只靠文案区分。 */
const themeIcon = computed(() => {
  if (theme.value === 'system') {
    return 'icon-circle-half-stroke';
  }
  return theme.value === 'dark' ? 'icon-moon' : 'icon-sun';
});
/** 按钮可见文案与悬浮提示共用；说明当前外观值。 */
const themeTip = computed(() => `外观：${themeLabel.value}（点击切换）`);

const formatOptions: SelectOption<DisplayFormat>[] = [
  { value: 'ascii', label: 'ASCII' },
  { value: 'utf8', label: 'UTF-8' },
  { value: 'hex', label: 'HEX' },
];

const fontSizeOptions: SelectOption<number>[] = FONT_SIZE_OPTIONS.map((size) => ({
  value: size,
  label: `${size}px`,
}));

// 窄窗口：右栏折叠为抽屉；宽窗口恢复用户手动折叠状态。
const effectiveRightVisible = computed(() =>
  isCompact.value ? drawerOpen.value : rightPanelVisible.value,
);
const workspaceStyle = computed<Record<string, string>>(() => ({
  '--left-width': `${columnWidths.value[0]}px`,
  '--right-width': `${columnWidths.value[1]}px`,
}));
const workspaceClass = computed(() => ({
  'left-collapsed': !leftPanelVisible.value,
  'right-collapsed': !isCompact.value && !rightPanelVisible.value,
  compact: isCompact.value,
}));

// 转发面板/状态栏展示用：打开时以实际配置为准，关闭时预览草稿配置。
const forwardConfigPreview = computed<ForwardConfig | null>(() =>
  supportsForwarding(transportKind.value) ? draftToForwardConfig(draft) : null,
);
const forwardMode = computed<ForwardMode>(() => {
  const config = activeForward.value ?? forwardConfigPreview.value;
  return config ? config.mode : 'off';
});
const forwardModeLabel = computed(() => FORWARD_MODE_LABELS[forwardMode.value]);
const forwardIsServer = computed(() => forwardMode.value === 'server');
const forwardActive = computed(() => activeForward.value !== null);
const forwardPanelVisible = computed(
  () =>
    supportsForwarding(transportKind.value) &&
    (activeForward.value !== null || draft.forwardMode !== 'off'),
);
/** 转发源名称：用于转发面板标题与接收窗口的“写入源”标注。 */
const forwardSourceLabel = computed(() => {
  if (transportKind.value === 'serial') {
    return '串口';
  }
  return transportKind.value === 'tcpClient' ? 'TCP 客户端' : '主通道';
});
const forwardTargetSummary = computed(() => {
  const config = activeForward.value ?? forwardConfigPreview.value;
  return config ? describeForwardConfig(config) : '';
});

/** 日志默认目录：exe 同级配置文件的目录 + logs。 */
const defaultLogDirectory = computed(() => {
  if (configPath.value === '') {
    return '';
  }
  const base = directoryName(configPath.value);
  return base ? joinDirectory(base, 'logs') : '';
});

const effectiveLogDirectory = computed(() => logLastDirectory.value ?? defaultLogDirectory.value);

// ---------------------------------------------------------------------------
// 高频数据通道 + 批量刷新
// ---------------------------------------------------------------------------

const displayBuffer = new DisplayBuffer();
let flushTimer: number | null = null;
let persistTimer: number | null = null;
let logFormatTimer: number | null = null;
let autoSendTimer: number | null = null;
let dataChannel: Channel<ArrayBuffer> | null = null;
let configReady = false;
const unlistenFns: UnlistenFn[] = [];

function describeError(error: unknown): string {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === 'string') {
    return error;
  }
  return '未知错误';
}

/** 容错读取配置中的常用指令（旧配置没有该字段或数据损坏时保持可用）。 */
function normalizeCommandGroups(raw: unknown): CommandGroup[] {
  if (!Array.isArray(raw)) {
    return [];
  }
  const used = new Set<number>();
  let nextId = 1;
  const ensureId = (value: unknown): number => {
    const candidate =
      typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : 0;
    let id = candidate;
    if (id === 0 || used.has(id)) {
      while (used.has(nextId)) {
        nextId += 1;
      }
      id = nextId;
    }
    used.add(id);
    nextId = Math.max(nextId, id + 1);
    return id;
  };
  const groups: CommandGroup[] = [];
  for (const entry of raw) {
    if (typeof entry !== 'object' || entry === null) {
      continue;
    }
    const record = entry as Record<string, unknown>;
    const rawItems = Array.isArray(record.items) ? record.items : [];
    const items: CommandItem[] = [];
    for (const itemEntry of rawItems) {
      if (typeof itemEntry !== 'object' || itemEntry === null) {
        continue;
      }
      const itemRecord = itemEntry as Record<string, unknown>;
      const content = typeof itemRecord.content === 'string' ? itemRecord.content : '';
      if (content.trim() === '') {
        continue;
      }
      items.push({
        id: ensureId(itemRecord.id),
        content,
        note: typeof itemRecord.note === 'string' ? itemRecord.note : '',
      });
    }
    groups.push({
      id: ensureId(record.id),
      name:
        typeof record.name === 'string' && record.name.trim() !== ''
          ? record.name
          : `分组 ${groups.length + 1}`,
      items,
    });
  }
  return groups;
}

function scheduleFlush(): void {
  if (flushTimer !== null) {
    return;
  }
  flushTimer = window.setTimeout(() => {
    flushTimer = null;
    blocks.value = displayBuffer.snapshot();
  }, FLUSH_INTERVAL_MS);
}

function handleFrame(buffer: ArrayBuffer): void {
  try {
    const frame = decodeDataFrame(buffer);
    switch (frame.kind) {
      case FRAME_KIND_ENTRY: {
        // 关掉 HEX 偏移时后端已不再插入换行，界面与日志拿到的是同一份连续文本。
        displayBuffer.append(
          {
            seq: frame.seq,
            roleIndex: frame.roleIndex,
            directionIndex: frame.directionIndex,
            connectionId: frame.connectionId,
            flags: frame.flags,
            receivedAtMs: frame.receivedAtMs,
            lastReceivedAtMs: frame.receivedAtMs,
            format: format.value,
            text: frame.text,
            hexWrapped: showHexOffset.value,
          },
          {
            format: format.value,
            // 原始显示：把短间隔的接收块合并为一段，避免大段内容被拆行。
            merge: frame.directionIndex === 0,
            hexWrapped: showHexOffset.value,
          },
        );
        scheduleFlush();
        break;
      }
      case FRAME_KIND_DROP:
        displayBuffer.dropBefore(frame.seq);
        hasOverflow.value = true;
        scheduleFlush();
        break;
      case FRAME_KIND_RESET:
        displayBuffer.reset();
        scheduleFlush();
        break;
      default:
        break;
    }
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

// ---------------------------------------------------------------------------
// 配置构建 / 持久化
// ---------------------------------------------------------------------------

function buildConfig(): TransportConfig {
  return draftToTransportConfig(transportKind.value, draft);
}

/** 仅串口/TCP 客户端源可挂转发；其他传输类型 open_channel 时传 null。 */
function buildForwardConfig(): ForwardConfig | null {
  return supportsForwarding(transportKind.value) ? draftToForwardConfig(draft) : null;
}

function buildAppConfig(): AppConfig {
  return {
    schemaVersion: 1,
    lastChannel: buildConfig(),
    lastForward: buildForwardConfig(),
    log: {
      lastDirectory: logLastDirectory.value,
      isTimestampEnabled: logTimestampEnabled.value,
      timestampFormat: logTimestampFormat.value,
    },
    ui: {
      theme: theme.value,
      format: format.value,
      showHexOffset: showHexOffset.value,
      bufferLimitBytes: Math.round(bufferLimitMiB.value * MIB_BYTES),
      columnWidthsPx: [columnWidths.value[0], columnWidths.value[1]],
      fontSizePx: fontSizePx.value,
      useSystemTitleBar: useSystemTitleBar.value,
      autoAllowForwardRx: autoAllowForwardRx.value,
    },
    commands: commandGroups.value.map((group) => ({
      id: group.id,
      name: group.name,
      items: group.items.map((item) => ({ ...item })),
    })),
    script: {
      enabled: scriptLibrary.value.enabled,
      activeId: scriptLibrary.value.activeId,
      scripts: scriptLibrary.value.scripts.map((script) => ({ ...script })),
    },
  };
}

async function persistConfig(): Promise<void> {
  if (!configReady || !persistenceEnabled.value) {
    return;
  }
  try {
    await saveConfig(buildAppConfig());
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

function schedulePersist(): void {
  if (!configReady || !persistenceEnabled.value) {
    return;
  }
  if (persistTimer !== null) {
    window.clearTimeout(persistTimer);
  }
  persistTimer = window.setTimeout(() => {
    persistTimer = null;
    void persistConfig();
  }, CONFIG_PERSIST_DEBOUNCE_MS);
}

/** 把解析后的外观写到 <html data-theme>；tokens.css 通过该属性切换到浅色变量。 */
function syncThemeAppearance(): void {
  document.documentElement.dataset.theme = resolvedTheme.value;
}

/** 旧配置可能缺失外观字段或含非法值，统一回落到跟随系统。 */
function normalizeTheme(value: unknown): Theme {
  return value === 'dark' || value === 'light' || value === 'system' ? value : 'system';
}

function applyTheme(next: Theme): void {
  theme.value = next;
  syncThemeAppearance();
}

function applyConfig(config: AppConfig): void {
  applyTheme(normalizeTheme(config.ui.theme));
  format.value = config.ui.format;
  showHexOffset.value = config.ui.showHexOffset;
  useSystemTitleBar.value = config.ui.useSystemTitleBar;
  void syncSystemTitleBar(useSystemTitleBar.value);
  autoAllowForwardRx.value = config.ui.autoAllowForwardRx;
  scriptLibrary.value = {
    enabled: config.script.enabled,
    activeId: config.script.activeId,
    scripts: config.script.scripts ?? [],
  };
  bufferLimitMiB.value = config.ui.bufferLimitBytes / MIB_BYTES;
  const widths = config.ui.columnWidthsPx;
  columnWidths.value = [clampLeftColumn(widths[0]), clampRightColumn(widths[1])];
  applyFontSize(config.ui.fontSizePx);

  commandGroups.value = normalizeCommandGroups(config.commands);
  activeCommandGroupId.value = commandGroups.value[0]?.id ?? null;

  logLastDirectory.value =
    config.log.lastDirectory && config.log.lastDirectory.trim() !== ''
      ? config.log.lastDirectory
      : null;
  // 旧版本默认日志目录是 <exe>/logs；数据目录迁移后改为 <exe>/data/logs。
  if (logLastDirectory.value !== null && configPath.value !== '') {
    const dataBase = directoryName(configPath.value);
    const legacyBase = directoryName(dataBase);
    if (dataBase !== '' && legacyBase !== '') {
      const legacyDefault = joinDirectory(legacyBase, 'logs').replace(/\\/g, '/').toLowerCase();
      if (logLastDirectory.value.replace(/\\/g, '/').toLowerCase() === legacyDefault) {
        logLastDirectory.value = null;
      }
    }
  }
  logTimestampEnabled.value = config.log.isTimestampEnabled;
  // 旧配置里的默认格式迁移为带年月日的新默认值。
  const timestampFormat =
    config.log.timestampFormat === LOG_TIMESTAMP_FORMAT_LEGACY
      ? LOG_TIMESTAMP_FORMAT_DEFAULT
      : config.log.timestampFormat;
  logTimestampFormat.value = timestampFormat;
  logTimestampFormatInput.value = timestampFormat;

  const channel = config.lastChannel;
  if (channel) {
    transportKind.value = channel.kind;
    applyTransportConfig(draft, channel);
    if (!supportsConnectionList(channel.kind)) {
      sendTarget.value = 'active';
    }
  }
  applyForwardConfig(draft, config.lastForward);
  activeForward.value = null;
  resetForwardRuntime();
}

// ---------------------------------------------------------------------------
// 串口枚举 / 通道开关 / 显示格式
// ---------------------------------------------------------------------------

async function refreshPorts(): Promise<void> {
  try {
    const ports = await listSerialPorts();
    serialPorts.value = ports;
    const first = ports[0];
    if (first && !ports.some((port) => port.portName === draft.serialPortName)) {
      draft.serialPortName = first.portName;
    }
  } catch (error) {
    channelError.value = describeError(error);
  }
}

/** 服务端监听地址下拉：枚举本机 IPv4；失败时仍保留 0.0.0.0 / 127.0.0.1。 */
async function refreshLocalAddresses(): Promise<void> {
  try {
    localAddresses.value = await listLocalAddresses();
  } catch {
    localAddresses.value = [];
  }
}

async function handleOpen(): Promise<void> {
  channelError.value = '';
  sendError.value = '';
  forwardError.value = '';
  const forward = buildForwardConfig();
  if (supportsForwarding(transportKind.value)) {
    const forwardIssue = validateForwardDraft(draft, transportKind.value);
    if (forwardIssue) {
      channelError.value = forwardIssue;
      return;
    }
  }
  await persistConfig();
  channelState.value = 'opening';
  resetForwardRuntime();
  if (forward) {
    forwardState.value = 'opening';
  }
  try {
    const snapshot = await openChannel(buildConfig(), forward);
    activeForward.value = forward;
    // 事件可能已经先一步把状态推进到 open/closed/reconnecting；只在仍停留
    // 在 opening 时采纳快照，避免把更新鲜的事件状态覆盖回旧值。
    if (channelState.value === 'opening') {
      channelState.value = snapshot.state;
    }
    stats.value = snapshot.stats;
    if (snapshot.format !== format.value || snapshot.showHexOffset !== showHexOffset.value) {
      await setDisplayFormat('primary', format.value, showHexOffset.value);
    }
  } catch (error) {
    // 转发打开失败时后端会回滚并关闭 primary；最终状态以事件为准，
    // 这里只兜底把仍停留在 opening 的状态收尾。
    activeForward.value = null;
    if (forwardState.value === 'opening') {
      forwardState.value = 'closed';
    }
    if (channelState.value === 'opening') {
      channelState.value = 'closed';
    }
    forwardConnections.value = [];
    channelError.value = describeError(error);
  }
}

function resetConnectionState(): void {
  connections.value = [];
  disconnectingIds.value = [];
  if (sendTarget.value !== 'active') {
    sendTarget.value = 'active';
  }
}

function resetForwardRuntime(): void {
  forwardState.value = 'closed';
  forwardError.value = '';
  forwardConnections.value = [];
  forwardDisconnectingIds.value = [];
}

async function handleClose(): Promise<void> {
  try {
    await closeChannel('primary');
    channelState.value = 'closed';
    channelError.value = '';
    activeForward.value = null;
    resetConnectionState();
    resetForwardRuntime();
  } catch (error) {
    channelError.value = describeError(error);
  }
}

async function handleClear(): Promise<void> {
  hasOverflow.value = false;
  displayBuffer.reset();
  blocks.value = [];
  if (!isOpen.value) {
    return;
  }
  try {
    await clearBuffer('primary');
  } catch (error) {
    channelError.value = describeError(error);
  }
}

async function applyDisplayFormat(): Promise<void> {
  if (!isOpen.value) {
    return;
  }
  try {
    await setDisplayFormat('primary', format.value, showHexOffset.value);
  } catch (error) {
    channelError.value = describeError(error);
  }
}

async function handleFormatChange(value: DisplayFormat): Promise<void> {
  if (value === format.value) {
    return;
  }
  format.value = value;
  await applyDisplayFormat();
  schedulePersist();
}

async function handleOffsetChange(event: Event): Promise<void> {
  showHexOffset.value = (event.target as HTMLInputElement).checked;
  await applyDisplayFormat();
  schedulePersist();
}

function handleKindChange(kind: TransportKind): void {
  if (kind === transportKind.value) {
    return;
  }
  // 重连中的客户端通道仍由后台会话持有；先停止重连再切换，避免旧会话
  // 继续重试并把失败信息串到新模式的界面上。
  if (isOpen.value || isOpening.value || isReconnecting.value) {
    return;
  }
  transportKind.value = kind;
  // 切换通道类型后清空左栏底部的连接提示，避免旧通道的错误/通知串台。
  channelError.value = '';
  noticeMessage.value = '';
  // 转发默认关闭；切换传输类型后不复用上一次的转发模式。
  draft.forwardMode = 'off';
  resetConnectionState();
  activeForward.value = null;
  resetForwardRuntime();
  if (kind === 'serial' && serialPorts.value.length === 0) {
    void refreshPorts();
  }
  schedulePersist();
}

function toggleTheme(): void {
  // 三态循环：跟随系统 → 浅色 → 深色 → 跟随系统。
  const next: Theme =
    theme.value === 'system' ? 'light' : theme.value === 'light' ? 'dark' : 'system';
  applyTheme(next);
  schedulePersist();
}

// ---------------------------------------------------------------------------
// 标题栏模式：系统装饰 / 自绘无边框（运行时切换并持久化）
// ---------------------------------------------------------------------------

async function syncSystemTitleBar(enabled: boolean): Promise<void> {
  try {
    await setSystemTitleBar(enabled);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function applySystemTitleBar(enabled: boolean): Promise<boolean> {
  if (titleBarBusy.value) {
    return false;
  }
  titleBarBusy.value = true;
  try {
    if (enabled) {
      // 无边框最大化时切回系统标题栏，先还原窗口避免系统边框边缘异常。
      try {
        if (await isWindowMaximized()) {
          await toggleMaximizeWindow();
        }
      } catch {
        // 还原失败不阻塞标题栏切换。
      }
    }
    await setSystemTitleBar(enabled);
    useSystemTitleBar.value = enabled;
    schedulePersist();
    return true;
  } catch (error) {
    noticeMessage.value = describeError(error);
    return false;
  } finally {
    titleBarBusy.value = false;
  }
}

async function handleSystemTitleBarToggle(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const applied = await applySystemTitleBar(input.checked);
  if (!applied) {
    input.checked = useSystemTitleBar.value;
  }
}

function handleWindowError(message: string): void {
  noticeMessage.value = message;
}

// ---------------------------------------------------------------------------
// 转发服务端：设备 TX/RX 开关与自动放行
// ---------------------------------------------------------------------------

/** 启动时把“自动放行 RX”偏好同步给后端；失败仅行内提示，不阻塞启动。 */
async function syncAutoAllowForwardRx(): Promise<void> {
  try {
    await setAutoAllowForwardRx(autoAllowForwardRx.value);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function handleAutoAllowRxChange(enabled: boolean): Promise<void> {
  autoAllowForwardRx.value = enabled;
  schedulePersist();
  try {
    await setAutoAllowForwardRx(enabled);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function handleForwardTxChange(connectionId: number, enabled: boolean): Promise<void> {
  try {
    await setForwardDirection(connectionId, enabled, undefined);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function handleForwardRxChange(connectionId: number, enabled: boolean): Promise<void> {
  try {
    await setForwardDirection(connectionId, undefined, enabled);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

// ---------------------------------------------------------------------------
// Rhai 发送脚本（仅非转发模式）
// ---------------------------------------------------------------------------

function applyScriptLibrary(library: ScriptLibrary): void {
  scriptLibrary.value = {
    enabled: library.enabled,
    activeId: library.activeId,
    scripts: library.scripts ?? [],
  };
}

async function refreshScriptState(): Promise<void> {
  try {
    scriptState.value = await fetchScriptState();
  } catch {
    // 状态查询失败不打断界面，事件会继续更新。
  }
}

/** 启动时加载脚本库与运行状态。脚本的启用状态由后端在启动时按配置准备，
 * 首次打开通道即可启动，不依赖这里的时序。 */
async function loadScriptState(): Promise<void> {
  try {
    applyScriptLibrary(await fetchScriptLibrary());
    await refreshScriptState();
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function handleScriptChange(id: string): Promise<void> {
  try {
    applyScriptLibrary(await setActiveScript(id));
    await refreshScriptState();
  } catch (error) {
    applyScriptLibrary(scriptLibrary.value);
    noticeMessage.value = describeError(error);
  }
}

async function handleScriptEnabledChange(enabled: boolean): Promise<void> {
  try {
    applyScriptLibrary(await setScriptEnabled(enabled));
    await refreshScriptState();
  } catch (error) {
    applyScriptLibrary(scriptLibrary.value);
    noticeMessage.value = describeError(error);
  }
}

function openScriptManager(): void {
  scriptManagerVisible.value = true;
}

function handleScriptLibraryChange(library: ScriptLibrary): void {
  applyScriptLibrary(library);
  void refreshScriptState();
}

// ---------------------------------------------------------------------------
// 三栏宽度拖拽 / 数据区字号 / 响应式抽屉
// ---------------------------------------------------------------------------

function clampLeftColumn(value: number): number {
  const width = Number.isFinite(value) ? Math.round(value) : DEFAULT_COLUMN_WIDTHS[0];
  return Math.min(LEFT_COLUMN_MAX_PX, Math.max(LEFT_COLUMN_MIN_PX, width));
}

function clampRightColumn(value: number): number {
  const width = Number.isFinite(value) ? Math.round(value) : DEFAULT_COLUMN_WIDTHS[1];
  return Math.min(RIGHT_COLUMN_MAX_PX, Math.max(RIGHT_COLUMN_MIN_PX, width));
}

function normalizeFontSize(value: unknown): number {
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) {
    return DEFAULT_FONT_SIZE_PX;
  }
  return Math.min(FONT_SIZE_MAX_PX, Math.max(FONT_SIZE_MIN_PX, Math.round(parsed)));
}

function applyFontSize(size: number): void {
  const clamped = normalizeFontSize(size);
  fontSizePx.value = clamped;
  document.documentElement.style.setProperty('--font-size-data', `${clamped}px`);
}

function handleFontSizeChange(value: number): void {
  applyFontSize(value);
  schedulePersist();
}

function startColumnDrag(side: 'left' | 'right', event: PointerEvent): void {
  if (event.button !== 0) {
    return;
  }
  event.preventDefault();
  // 点击手柄时同步获取焦点，方便随后用方向键微调。
  if (event.currentTarget instanceof HTMLElement) {
    event.currentTarget.focus();
  }
  draggingSide.value = side;
  dragStartX = event.clientX;
  dragStartWidth = side === 'left' ? columnWidths.value[0] : columnWidths.value[1];
  window.addEventListener('pointermove', handleColumnDragMove);
  window.addEventListener('pointerup', stopColumnDrag);
  window.addEventListener('pointercancel', stopColumnDrag);
}

function handleColumnDragMove(event: PointerEvent): void {
  const side = draggingSide.value;
  if (side === null) {
    return;
  }
  const delta = event.clientX - dragStartX;
  if (side === 'left') {
    columnWidths.value = [clampLeftColumn(dragStartWidth + delta), columnWidths.value[1]];
  } else {
    columnWidths.value = [columnWidths.value[0], clampRightColumn(dragStartWidth - delta)];
  }
}

function stopColumnDrag(): void {
  if (draggingSide.value === null) {
    return;
  }
  draggingSide.value = null;
  window.removeEventListener('pointermove', handleColumnDragMove);
  window.removeEventListener('pointerup', stopColumnDrag);
  window.removeEventListener('pointercancel', stopColumnDrag);
  schedulePersist();
}

/** 键盘调整：左栏 → 宽度同向变化；右栏 → 箭头向中栏方向加宽。 */
function nudgeColumn(side: 'left' | 'right', deltaPx: number): void {
  if (side === 'left') {
    columnWidths.value = [
      clampLeftColumn(columnWidths.value[0] + deltaPx),
      columnWidths.value[1],
    ];
  } else {
    columnWidths.value = [
      columnWidths.value[0],
      clampRightColumn(columnWidths.value[1] - deltaPx),
    ];
  }
  schedulePersist();
}

function handleColumnKeydown(side: 'left' | 'right', event: KeyboardEvent): void {
  if (event.key === 'ArrowLeft') {
    event.preventDefault();
    nudgeColumn(side, -COLUMN_WIDTH_STEP_PX);
  } else if (event.key === 'ArrowRight') {
    event.preventDefault();
    nudgeColumn(side, COLUMN_WIDTH_STEP_PX);
  }
}

function resetColumnWidths(): void {
  columnWidths.value = [DEFAULT_COLUMN_WIDTHS[0], DEFAULT_COLUMN_WIDTHS[1]];
  schedulePersist();
}

function toggleLeftPanel(): void {
  leftPanelVisible.value = !leftPanelVisible.value;
}

function toggleRightPanel(): void {
  if (isCompact.value) {
    drawerOpen.value = !drawerOpen.value;
    return;
  }
  rightPanelVisible.value = !rightPanelVisible.value;
}

function closeDrawer(): void {
  drawerOpen.value = false;
}

function handleCompactChange(event: MediaQueryListEvent): void {
  isCompact.value = event.matches;
  drawerOpen.value = false;
}

/** 系统外观变化：更新系统偏好；只有跟随系统时才重绘，显式 dark/light 不受影响。 */
function handleSystemThemeChange(event: MediaQueryListEvent): void {
  systemDark.value = event.matches;
  if (theme.value === 'system') {
    syncThemeAppearance();
  }
}

/** Esc：关闭抽屉/浮层，并把焦点从输入框移开（不阻塞调试）。 */
function handleGlobalKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') {
    return;
  }
  if (drawerOpen.value) {
    drawerOpen.value = false;
  }
  const active = document.activeElement;
  if (active instanceof HTMLElement) {
    active.blur();
  }
}

// ---------------------------------------------------------------------------
// 接收缓冲上限（随 ui.bufferLimitBytes 持久化，即时生效）
// ---------------------------------------------------------------------------

function clampBufferLimitMiB(value: number): number {
  const rounded = Math.round(value / BUFFER_LIMIT_MIB_STEP) * BUFFER_LIMIT_MIB_STEP;
  return Math.min(BUFFER_LIMIT_MIB_MAX, Math.max(BUFFER_LIMIT_MIB_MIN, rounded));
}

async function syncBufferLimitToBackend(): Promise<void> {
  const bytes = Math.round(bufferLimitMiB.value * MIB_BYTES);
  try {
    await setBufferLimit(bytes);
    stats.value = { ...stats.value, bufferLimitBytes: bytes };
  } catch (error) {
    bufferLimitError.value = describeError(error);
  }
}

async function applyBufferLimitMiB(value: number): Promise<void> {
  const clamped = clampBufferLimitMiB(value);
  bufferLimitMiB.value = clamped;
  const bytes = Math.round(clamped * MIB_BYTES);
  stats.value = { ...stats.value, bufferLimitBytes: bytes };
  try {
    await setBufferLimit(bytes);
    bufferLimitError.value = '';
    schedulePersist();
  } catch (error) {
    bufferLimitError.value = describeError(error);
  }
}

function openBufferDialog(): void {
  bufferLimitError.value = '';
  bufferDialogVisible.value = true;
}

async function handleBufferApply(value: number): Promise<void> {
  await applyBufferLimitMiB(value);
  if (bufferLimitError.value === '') {
    bufferDialogVisible.value = false;
  }
}

function openLogDialog(): void {
  logDialogVisible.value = true;
}

// ---------------------------------------------------------------------------
// 日志：目录 / 选项 / 开关；状态以 log_state_changed 事件为准
// ---------------------------------------------------------------------------

async function applyLogOptions(nextEnabled: boolean, nextFormat: string): Promise<void> {
  try {
    logState.value = await setLogOptions({
      isTimestampEnabled: nextEnabled,
      timestampFormat: nextFormat,
    });
    logTimestampEnabled.value = nextEnabled;
    logTimestampFormat.value = nextFormat;
    logError.value = '';
    schedulePersist();
  } catch (error) {
    logError.value = describeError(error);
  }
}

function handleLogTimestampToggle(enabled: boolean): void {
  void applyLogOptions(enabled, logTimestampFormatInput.value);
}

function handleLogFormatInput(value: string): void {
  logTimestampFormatInput.value = value;
  logError.value = '';
  if (logFormatTimer !== null) {
    window.clearTimeout(logFormatTimer);
  }
  logFormatTimer = window.setTimeout(() => {
    logFormatTimer = null;
    void applyLogOptions(logTimestampEnabled.value, logTimestampFormatInput.value);
  }, LOG_OPTIONS_DEBOUNCE_MS);
}

async function handleLogToggle(): Promise<void> {
  if (logBusy.value) {
    return;
  }
  logBusy.value = true;
  logError.value = '';
  try {
    if (logState.value.isActive) {
      logState.value = await stopLog();
      return;
    }
    const directory = effectiveLogDirectory.value;
    if (directory === '') {
      logError.value = '请先选择日志目录';
      return;
    }
    logState.value = await startLog(directory);
    logLastDirectory.value = directory;
    schedulePersist();
  } catch (error) {
    const message = describeError(error);
    logError.value = message;
    logState.value = {
      isActive: false,
      directory: logState.value.directory,
      error: message,
    };
  } finally {
    logBusy.value = false;
  }
}

async function handlePickLogDirectory(): Promise<void> {
  if (logBusy.value) {
    return;
  }
  logBusy.value = true;
  logError.value = '';
  try {
    const directory = await pickLogDirectory();
    if (directory === null) {
      return;
    }
    logLastDirectory.value = directory;
    schedulePersist();
    if (logState.value.isActive) {
      logState.value = await startLog(directory);
    }
  } catch (error) {
    logError.value = describeError(error);
  } finally {
    logBusy.value = false;
  }
}

/** 启动时把持久化的时间戳选项同步给后端（不开启日志）。 */
async function syncLogOptionsToBackend(): Promise<void> {
  try {
    logState.value = await setLogOptions({
      isTimestampEnabled: logTimestampEnabled.value,
      timestampFormat: logTimestampFormat.value,
    });
  } catch (error) {
    logError.value = describeError(error);
  }
}

// ---------------------------------------------------------------------------
// 常用指令：配置持久化，点击回填/直接发送
// ---------------------------------------------------------------------------

function handleCommandSelectGroup(id: number): void {
  activeCommandGroupId.value = id;
}

/** 指令内容按当前格式回填；HEX 模式统一大写与空格。 */
function commandContentForComposer(item: CommandItem): string {
  return format.value === 'hex' ? formatHexText(item.content) : item.content;
}

function handleCommandFill(item: CommandItem): void {
  sendContent.value = commandContentForComposer(item);
  sendError.value = '';
  sendInfo.value = '';
}

function handleCommandSend(item: CommandItem): void {
  sendContent.value = commandContentForComposer(item);
  void handleSend();
}

function handleCommandSave(groups: CommandGroup[]): void {
  commandGroups.value = groups;
  if (!groups.some((group) => group.id === activeCommandGroupId.value)) {
    activeCommandGroupId.value = groups[0]?.id ?? null;
  }
  schedulePersist();
}

// ---------------------------------------------------------------------------
// 发送：HEX 校验、目标
// ---------------------------------------------------------------------------

function validateSend(): string {
  if (format.value !== 'hex') {
    return '';
  }
  const compact = sendContent.value.replace(/\s+/g, '');
  if (compact.length === 0) {
    return '';
  }
  if (compact.length % 2 !== 0) {
    return 'HEX 输入必须是偶数个字符';
  }
  if (!/^[0-9a-fA-F]+$/.test(compact)) {
    return 'HEX 输入包含非法字符';
  }
  return '';
}

/** HEX 内容非法时直接禁用发送按钮；错误文案仍由 sendError 行内展示。 */
const sendContentInvalid = computed(() => validateSend() !== '');

function handleContentChange(value: string): void {
  sendContent.value = value;
  sendInfo.value = '';
}

function handleTargetChange(target: SendTarget): void {
  sendTarget.value = target;
}

function clampAutoSendInterval(value: number): number {
  const rounded = Math.round(value / 100) * 100;
  return Math.min(600_000, Math.max(100, rounded));
}

function stopAutoSendTimer(): void {
  if (autoSendTimer !== null) {
    window.clearInterval(autoSendTimer);
    autoSendTimer = null;
  }
}

function syncAutoSendTimer(): void {
  stopAutoSendTimer();
  if (!autoSendEnabled.value || !isOpen.value) {
    return;
  }
  autoSendTimer = window.setInterval(() => {
    void autoSendTick();
  }, autoSendIntervalMs.value);
}

async function autoSendTick(): Promise<void> {
  if (!autoSendEnabled.value || !isOpen.value || sendInFlight) {
    return;
  }
  if (sendContent.value.length === 0) {
    return;
  }
  await sendCurrent(true);
}

function handleAutoSendToggle(enabled: boolean): void {
  autoSendEnabled.value = enabled;
  if (!enabled) {
    stopAutoSendTimer();
    return;
  }
  syncAutoSendTimer();
}

function handleAutoSendIntervalChange(intervalMs: number): void {
  autoSendIntervalMs.value = clampAutoSendInterval(intervalMs);
  if (autoSendEnabled.value) {
    syncAutoSendTimer();
  }
}

/**
 * 发送通常在几毫秒内完成；立刻切到“发送中…”会让按钮置灰、文案变化，
 * 随后马上复原，看起来就像闪了一下。延迟到发送确实变慢时才显示。
 */
function scheduleSendingIndicator(): void {
  clearSendingIndicator();
  sendingIndicatorTimer = window.setTimeout(() => {
    sendingIndicatorTimer = null;
    isSending.value = true;
  }, SENDING_INDICATOR_DELAY_MS);
}

function clearSendingIndicator(): void {
  if (sendingIndicatorTimer !== null) {
    window.clearTimeout(sendingIndicatorTimer);
    sendingIndicatorTimer = null;
  }
  isSending.value = false;
}

/**
 * 发送一次当前内容。
 *
 * `fromTimer` 为 true 时不驱动按钮的“发送中…”外观：定时器每隔一个周期
 * 调用一次，若共用 isSending，按钮会反复置灰/复原并切换文案，看起来在闪。
 */
async function sendCurrent(fromTimer: boolean): Promise<void> {
  if (sendInFlight) {
    return;
  }
  if (!fromTimer) {
    sendInfo.value = '';
  }
  sendError.value = validateSend();
  if (sendError.value) {
    return;
  }
  if (!isOpen.value) {
    sendError.value = '通道未打开，无法发送';
    return;
  }
  const content = sendContent.value;
  if (content.length === 0) {
    sendError.value = '发送内容为空';
    return;
  }
  const sentFormat = format.value;
  const target = sendTarget.value;
  const targetText = sendTargetLabel(target, connections.value);
  sendInFlight = true;
  if (!fromTimer) {
    scheduleSendingIndicator();
  }
  try {
    const result = await sendData({
      role: 'primary',
      content,
      format: sentFormat,
      lineEnding: lineEnding.value,
      target,
    });
    sendInfo.value = `已发送 ${result.bytesWritten} 字节 → ${targetText}`;
  } catch (error) {
    sendError.value = describeError(error);
  } finally {
    sendInFlight = false;
    if (!fromTimer) {
      clearSendingIndicator();
    }
  }
}

function handleSend(): Promise<void> {
  return sendCurrent(false);
}

async function handleDisconnect(connectionId: number): Promise<void> {
  if (disconnectingIds.value.includes(connectionId)) {
    return;
  }
  disconnectingIds.value = [...disconnectingIds.value, connectionId];
  try {
    await disconnectConnection('primary', connectionId);
  } catch (error) {
    noticeMessage.value = describeError(error);
  } finally {
    disconnectingIds.value = disconnectingIds.value.filter((id) => id !== connectionId);
  }
}

/** 服务端广播模式下断开 forward 通道上的设备。 */
async function handleForwardDisconnect(connectionId: number): Promise<void> {
  if (forwardDisconnectingIds.value.includes(connectionId)) {
    return;
  }
  forwardDisconnectingIds.value = [...forwardDisconnectingIds.value, connectionId];
  try {
    await disconnectConnection('forward', connectionId);
  } catch (error) {
    noticeMessage.value = describeError(error);
  } finally {
    forwardDisconnectingIds.value = forwardDisconnectingIds.value.filter(
      (id) => id !== connectionId,
    );
  }
}

// ---------------------------------------------------------------------------
// 低频状态 watcher
// ---------------------------------------------------------------------------

// 配置面板改动 → 防抖持久化（仅内存模式自动跳过）。
watch(draft, schedulePersist, { deep: true });

// 通道关闭时停止自动发送，避免定时器在无连接状态下空转。
watch(isOpen, (open) => {
  if (!open) {
    autoSendEnabled.value = false;
    stopAutoSendTimer();
    return;
  }
  syncAutoSendTimer();
});

// 连接随时可能变化：指定目标消失时回落；多设备在线时默认改为广播。
watch(connections, (list) => {
  const target = sendTarget.value;
  if (
    typeof target === 'object' &&
    !list.some((connection) => connection.id === target.connection)
  ) {
    sendTarget.value = 'active';
  }
  if (supportsConnections.value && list.length > 1 && sendTarget.value === 'active') {
    sendTarget.value = 'broadcast';
  }
});

// HEX 行内校验：输入时实时反馈（非 HEX 模式清除输入类错误）。
watch([sendContent, format], () => {
  if (format.value === 'hex' && sendContent.value.trim().length > 0) {
    sendError.value = validateSend();
  } else if (sendError.value.startsWith('HEX')) {
    sendError.value = '';
  }
});

// ---------------------------------------------------------------------------
// 事件注册 / 生命周期
// ---------------------------------------------------------------------------

async function registerEvents(): Promise<void> {
  unlistenFns.push(
    await onChannelStateChanged((payload) => {
      if (payload.role === 'forward') {
        forwardState.value = payload.state;
        if (payload.error) {
          forwardError.value = payload.error;
        } else if (payload.state === 'open') {
          forwardError.value = '';
        }
        if (payload.state === 'closed' || payload.state === 'reconnecting') {
          forwardConnections.value = [];
          forwardDisconnectingIds.value = [];
        }
        return;
      }
      channelState.value = payload.state;
      if (payload.error) {
        channelError.value = payload.error;
      } else if (payload.state === 'open' || payload.state === 'closed') {
        channelError.value = '';
      }
      if (payload.state === 'closed' || payload.state === 'reconnecting') {
        resetConnectionState();
        // 后端关闭 primary 时会一并关闭 forward；事件顺序不保证，这里先收尾。
        activeForward.value = null;
        forwardState.value = 'closed';
        forwardConnections.value = [];
      }
    }),
    await onStatsUpdated((payload) => {
      if (payload.role === 'primary') {
        stats.value = payload.stats;
      }
    }),
    await onConnectionListChanged((payload) => {
      if (payload.role === 'forward') {
        forwardConnections.value = payload.connections;
        return;
      }
      connections.value = payload.connections;
    }),
    await onAppNotice((payload) => {
      noticeMessage.value = payload.message;
    }),
    await onLogStateChanged((payload) => {
      logState.value = payload;
      if (payload.error) {
        logError.value = payload.error;
      } else if (payload.isActive) {
        logError.value = '';
      }
    }),
    await onScriptStateChanged((payload) => {
      scriptState.value = payload;
      if (payload.error) {
        noticeMessage.value = payload.error;
      }
    }),
  );
}

onMounted(async () => {
  darkMedia.addEventListener('change', handleSystemThemeChange);
  // 配置加载完成前先按系统偏好上色，避免默认跟随系统时闪深色。
  syncThemeAppearance();
  compactMedia = window.matchMedia(`(max-width: ${COMPACT_BREAKPOINT_PX - 1}px)`);
  isCompact.value = compactMedia.matches;
  compactMedia.addEventListener('change', handleCompactChange);
  window.addEventListener('keydown', handleGlobalKeydown);

  dataChannel = createDataChannel(handleFrame);
  try {
    await attachDataChannel(dataChannel);
  } catch (error) {
    channelError.value = describeError(error);
  }
  try {
    await registerEvents();
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
  await refreshPorts();
  void refreshLocalAddresses();
  try {
    const view = await loadConfig();
    persistenceEnabled.value = view.isPersistenceEnabled;
    configPath.value = view.path;
    applyConfig(view.config);
    if (!view.isPersistenceEnabled) {
      noticeMessage.value = view.error ?? '配置目录不可写，本次不保存配置';
    }
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
  configReady = true;
  await syncAutoAllowForwardRx();
  await loadScriptState();
  await syncLogOptionsToBackend();
  await syncBufferLimitToBackend();
  try {
    const current = await getStats();
    if (current.role === 'primary') {
      stats.value = current.stats;
    }
  } catch {
    // 统计尚未就绪时保持零值，不打断界面。
  }
});

onUnmounted(() => {
  for (const unlisten of unlistenFns) {
    unlisten();
  }
  unlistenFns.length = 0;
  darkMedia.removeEventListener('change', handleSystemThemeChange);
  compactMedia?.removeEventListener('change', handleCompactChange);
  compactMedia = null;
  window.removeEventListener('keydown', handleGlobalKeydown);
  if (flushTimer !== null) {
    window.clearTimeout(flushTimer);
    flushTimer = null;
  }
  if (persistTimer !== null) {
    window.clearTimeout(persistTimer);
    persistTimer = null;
  }
  if (logFormatTimer !== null) {
    window.clearTimeout(logFormatTimer);
    logFormatTimer = null;
  }
  clearSendingIndicator();
  stopAutoSendTimer();
  dataChannel = null;
});
</script>

<template>
  <div class="app-shell" :class="{ 'is-resizing': draggingSide !== null }">
    <TitleBar
      v-if="!useSystemTitleBar"
      :theme="resolvedTheme"
      @window-error="handleWindowError"
      @about="aboutVisible = true"
    />
    <header class="toolbar">
      <button
        v-if="useSystemTitleBar"
        type="button"
        class="brand"
        aria-label="关于 CommBridge"
        @click="aboutVisible = true"
      >
        <span class="brand-name">CommBridge</span>
        <span class="brand-version">v{{ APP_VERSION }}</span>
      </button>
      <span v-if="!leftPanelVisible" class="transport-badge">{{ transportLabel }}</span>
      <button
        class="has-icon"
        :class="isOpen || isReconnecting ? 'close-highlight' : 'primary'"
        :disabled="isOpening"
        @click="isOpen || isReconnecting ? handleClose() : handleOpen()"
      >
        <span
          class="icon"
          :class="isOpen || isReconnecting ? 'icon-power-off' : 'icon-plug'"
          aria-hidden="true"
        />
        {{ isOpening ? '打开中…' : isReconnecting ? '停止重连' : isOpen ? '关闭' : '打开' }}
      </button>
      <span class="divider" />
      <label class="toolbar-item">
        格式
        <AppSelect
          class="format-select"
          compact
          :model-value="format"
          :options="formatOptions"
          aria-label="显示格式"
          @update:model-value="handleFormatChange"
        />
      </label>
      <label class="toolbar-check">
        <input type="checkbox" :checked="showHexOffset" @change="handleOffsetChange" />
        HEX 偏移
      </label>
      <span class="divider" />
      <label class="toolbar-item">
        字号
        <AppSelect
          class="font-select"
          compact
          :model-value="fontSizePx"
          :options="fontSizeOptions"
          aria-label="数据区字号"
          @update:model-value="handleFontSizeChange"
        />
      </label>
      <button
        class="ghost small has-icon"
        :aria-label="themeTip"
        @click="toggleTheme"
      >
        <span class="icon" :class="themeIcon" aria-hidden="true" />
        {{ themeLabel }}
      </button>
      <label class="toolbar-check" v-tip="'关闭时使用自绘无边框标题栏'">
        <input
          type="checkbox"
          :checked="useSystemTitleBar"
          :disabled="titleBarBusy"
          aria-label="使用系统标题栏"
          @change="handleSystemTitleBarToggle"
        />
        系统标题栏
      </label>
      <button
        class="ghost small has-icon"
        :class="{ active: leftPanelVisible }"
        :aria-pressed="leftPanelVisible"
        aria-label="显示或隐藏左栏"
        @click="toggleLeftPanel"
      >
        <span class="icon icon-sidebar" aria-hidden="true" />
        左栏
      </button>
      <button
        class="ghost small has-icon"
        :class="{ active: effectiveRightVisible }"
        :aria-pressed="effectiveRightVisible"
        :aria-label="isCompact ? '打开或关闭右栏抽屉' : '显示或隐藏右栏'"
        @click="toggleRightPanel"
      >
        <span class="icon icon-sidebar-flip" aria-hidden="true" />
        {{ isCompact ? '右栏抽屉' : '右栏' }}
      </button>
      <span class="spacer" />
      <span
        class="state-pill"
        :data-state="channelState"
        v-tip="channelError || undefined"
      >
        <span class="state-icon">{{ channelStateIcon(channelState) }}</span>
        {{ channelStateLabel(channelState) }}
      </span>
    </header>

    <main class="workspace" :class="workspaceClass" :style="workspaceStyle">
      <aside v-if="leftPanelVisible" class="left-panel" aria-label="通道配置">
        <TransportConfigPanel
          :kind="transportKind"
          :draft="draft"
          :serial-ports="serialPorts"
          :local-addresses="localAddresses"
          :disabled="isOpen || isOpening || isReconnecting"
          @kind-change="handleKindChange"
          @refresh-ports="refreshPorts"
        />

        <div v-if="channelError || noticeMessage || isReconnecting" class="panel-notes">
          <p v-if="isReconnecting" class="hint">
            正在自动重连，点顶部「停止重连」后可切换传输类型。
          </p>
          <p v-if="channelError" class="error">{{ channelError }}</p>
          <p v-if="noticeMessage" class="notice">{{ noticeMessage }}</p>
        </div>
      </aside>

      <div
        v-if="leftPanelVisible"
        class="column-resizer"
        role="separator"
        aria-orientation="vertical"
        aria-label="调整左栏宽度"
        :aria-valuenow="columnWidths[0]"
        :aria-valuemin="LEFT_COLUMN_MIN_PX"
        :aria-valuemax="LEFT_COLUMN_MAX_PX"
        tabindex="0"
        v-tip="`拖拽调整左栏宽度（当前 ${columnWidths[0]}px，双击恢复默认 ${DEFAULT_COLUMN_WIDTHS[0]}px）`"
        @pointerdown="startColumnDrag('left', $event)"
        @keydown="handleColumnKeydown('left', $event)"
        @dblclick="resetColumnWidths"
      />

      <section class="center-panel">
        <ReceivePanel
          :blocks="blocks"
          :has-overflow="hasOverflow"
          :state="channelState"
          :font-size-px="fontSizePx"
          :connections="connections"
          :forward-connections="forwardConnections"
          :forward-source-label="forwardSourceLabel"
          @clear="handleClear"
          @dismiss-overflow="hasOverflow = false"
        />
        <FlowRail
          :rx-bytes-per-second="stats.rxBytesPerSecond"
          :tx-bytes-per-second="stats.txBytesPerSecond"
          :active="isOpen"
        />
        <SendPanel
          :content="sendContent"
          :format="format"
          :line-ending="lineEnding"
          :target="sendTarget"
          :connections="connections"
          :supports-connections="supportsConnections"
          :is-open="isOpen"
          :is-sending="isSending"
          :error="sendError"
          :info="sendInfo"
          :content-invalid="sendContentInvalid"
          :auto-send-enabled="autoSendEnabled"
          :auto-send-interval-ms="autoSendIntervalMs"
          :scripts="scriptLibrary.scripts"
          :active-script-id="scriptLibrary.activeId"
          :script-enabled="scriptLibrary.enabled"
          :script-running="scriptState.running"
          :script-name="scriptState.name"
          :script-available="forwardMode === 'off'"
          @content-change="handleContentChange"
          @line-ending-change="lineEnding = $event"
          @target-change="handleTargetChange"
          @send="handleSend"
          @auto-send-toggle="handleAutoSendToggle"
          @auto-send-interval-change="handleAutoSendIntervalChange"
          @script-manage="openScriptManager"
          @script-change="handleScriptChange"
          @script-enabled-change="handleScriptEnabledChange"
        />
      </section>

      <div
        v-if="!isCompact && effectiveRightVisible"
        class="column-resizer"
        role="separator"
        aria-orientation="vertical"
        aria-label="调整右栏宽度"
        :aria-valuenow="columnWidths[1]"
        :aria-valuemin="RIGHT_COLUMN_MIN_PX"
        :aria-valuemax="RIGHT_COLUMN_MAX_PX"
        tabindex="0"
        v-tip="`拖拽调整右栏宽度（当前 ${columnWidths[1]}px，双击恢复默认 ${DEFAULT_COLUMN_WIDTHS[1]}px）`"
        @pointerdown="startColumnDrag('right', $event)"
        @keydown="handleColumnKeydown('right', $event)"
        @dblclick="resetColumnWidths"
      />

      <aside
        v-show="effectiveRightVisible"
        class="right-panel"
        :class="{ 'is-drawer': isCompact }"
        :aria-label="isCompact ? '右栏抽屉' : '右栏'"
      >
        <div v-if="isCompact" class="drawer-head">
          <span class="drawer-title">右栏</span>
          <button class="ghost small" aria-label="关闭右栏抽屉" @click="closeDrawer">关闭</button>
        </div>
        <ForwardPanel
          v-if="forwardPanelVisible"
          :state="forwardState"
          :source-label="forwardSourceLabel"
          :mode-label="forwardModeLabel"
          :target-summary="forwardTargetSummary"
          :is-server="forwardIsServer"
          :active="forwardActive"
          :error="forwardError"
          :connections="forwardConnections"
          :disconnecting-ids="forwardDisconnectingIds"
          :auto-allow-rx="autoAllowForwardRx"
          :can-disconnect="isOpen"
          @disconnect="handleForwardDisconnect"
          @tx-change="handleForwardTxChange"
          @rx-change="handleForwardRxChange"
          @auto-allow-rx-change="handleAutoAllowRxChange"
        />
        <ConnectionList
          v-else-if="supportsConnections"
          :connections="connections"
          :target="sendTarget"
          :supports-connections="supportsConnections"
          :is-open="isOpen"
          :disconnecting-ids="disconnectingIds"
          @target-change="handleTargetChange"
          @disconnect="handleDisconnect"
        />
        <CommandPanel
          :groups="commandGroups"
          :active-group-id="activeCommandGroupId"
          :is-open="isOpen"
          :persistence-enabled="persistenceEnabled"
          @select-group="handleCommandSelectGroup"
          @fill="handleCommandFill"
          @send="handleCommandSend"
          @edit="commandEditorVisible = true"
        />
      </aside>

      <div
        v-if="isCompact && drawerOpen"
        class="drawer-mask"
        aria-hidden="true"
        @click="closeDrawer"
      />
    </main>

    <StatusBar
      :stats="stats"
      :persistence-enabled="persistenceEnabled"
      :config-path="configPath"
      :forward-active="forwardActive"
      :forward-state="forwardState"
      :script-running="scriptState.running"
      :script-name="scriptState.name"
      :log-state="logState"
      @open-buffer-settings="openBufferDialog"
      @open-log-settings="openLogDialog"
    />

    <AboutDialog v-if="aboutVisible" @close="aboutVisible = false" />

    <CommandEditorDialog
      v-if="commandEditorVisible"
      :groups="commandGroups"
      :persistence-enabled="persistenceEnabled"
      @close="commandEditorVisible = false"
      @save="handleCommandSave"
    />

    <BufferSettingsDialog
      v-if="bufferDialogVisible"
      :buffer-mi-b="bufferLimitMiB"
      :used-bytes="stats.bufferBytes"
      :limit-bytes="stats.bufferLimitBytes"
      :error="bufferLimitError"
      @close="bufferDialogVisible = false"
      @apply="handleBufferApply"
    />

    <LogSettingsDialog
      v-if="logDialogVisible"
      :state="logState"
      :directory="effectiveLogDirectory"
      :is-timestamp-enabled="logTimestampEnabled"
      :timestamp-format="logTimestampFormatInput"
      :error="logError"
      :busy="logBusy"
      :persistence-enabled="persistenceEnabled"
      @close="logDialogVisible = false"
      @toggle="handleLogToggle"
      @pick-directory="handlePickLogDirectory"
      @timestamp-toggle="handleLogTimestampToggle"
      @format-change="handleLogFormatInput"
    />

    <ScriptManagerDialog
      v-if="scriptManagerVisible"
      :library="scriptLibrary"
      :state="scriptState"
      @close="scriptManagerVisible = false"
      @library-change="handleScriptLibraryChange"
    />
  </div>
</template>

<style scoped>
.app-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-width: 0;
  overflow: hidden;
}

/* 拖拽宽度期间禁止选中文本、全局列宽光标。 */
.app-shell.is-resizing {
  cursor: col-resize;
  user-select: none;
}

.app-shell.is-resizing * {
  cursor: col-resize !important;
}

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  /* 行距 8px、列距 12px：贴近 HIG 的控件间距建议。 */
  gap: var(--space-2) var(--space-3);
  padding: 5px var(--space-3);
  border-bottom: 1px solid var(--color-border);
  background: var(--color-panel);
}

.brand {
  display: flex;
  align-items: baseline;
  gap: 5px;
  /* 与自绘标题栏的品牌入口一致：悬停高亮留出内边距，负外边距保持左对齐。 */
  padding: 3px 8px;
  margin-left: -8px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font: inherit;
}

.brand:hover {
  background: var(--color-hover);
}

.brand:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: 2px;
}

/* 打开/关闭复用同一按钮；已打开时用高亮危险色提示“关闭”动作。 */
button.close-highlight {
  border-color: var(--color-danger);
  background: var(--color-danger-soft);
  color: var(--color-danger);
  font-weight: 600;
}

button.close-highlight:hover:not(:disabled) {
  background: var(--color-danger);
  color: var(--color-on-danger);
}

.brand-name {
  color: var(--color-accent);
  font-weight: 650;
  letter-spacing: 0.02em;
}

.brand-version {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

.transport-badge {
  padding: 0 6px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 18px;
}

.divider {
  width: 1px;
  height: 18px;
  background: var(--color-border);
}

.toolbar-item,
.toolbar-check {
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.format-select {
  width: 76px;
}

.font-select {
  width: 68px;
}

.state-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-xs);
  font-size: var(--font-size-caption);
  font-weight: 600;
  line-height: 20px;
}

.state-pill[data-state="open"] {
  border-color: var(--color-success);
  color: var(--color-success);
}

.state-pill[data-state="opening"],
.state-pill[data-state="reconnecting"] {
  border-color: var(--color-warning);
  color: var(--color-warning);
}

.state-pill[data-state="error"] {
  border-color: var(--color-danger);
  color: var(--color-danger);
}

.state-pill[data-state="closed"] {
  color: var(--color-text-muted);
}

.state-icon {
  font-size: var(--font-size-glyph);
  line-height: 1;
}

.workspace {
  display: grid;
  grid-template-columns: var(--left-width) 4px minmax(0, 1fr) 4px var(--right-width);
  flex: 1;
  min-height: 0;
  min-width: 0;
}

/* 左栏收起：中心 + 右栏手柄 + 右栏。 */
.workspace.left-collapsed {
  grid-template-columns: minmax(0, 1fr) 4px var(--right-width);
}

/* 右栏收起：左栏 + 左栏手柄 + 中心。 */
.workspace.right-collapsed {
  grid-template-columns: var(--left-width) 4px minmax(0, 1fr);
}

.workspace.left-collapsed.right-collapsed {
  grid-template-columns: minmax(0, 1fr);
}

/* 窄窗口：右栏以 fixed 抽屉展示（不在网格内），仅左栏/中心参与网格。 */
.workspace.compact {
  grid-template-columns: var(--left-width) 4px minmax(0, 1fr);
}

.workspace.compact.left-collapsed {
  grid-template-columns: minmax(0, 1fr);
}

/* 4px 拖拽手柄：hover/focus 高亮，键盘可操作。 */
.column-resizer {
  position: relative;
  width: 4px;
  cursor: col-resize;
  touch-action: none;
  outline: none;
}

.column-resizer::before {
  content: "";
  position: absolute;
  inset: 0 1px;
  background: var(--color-border-strong);
  opacity: 0.8;
}

.column-resizer:hover::before,
.column-resizer:focus-visible::before {
  background: var(--color-accent);
  opacity: 1;
}

.column-resizer:focus-visible {
  outline: var(--focus-ring-width) solid var(--color-accent);
  outline-offset: -1px;
}

.left-panel {
  min-height: 0;
  padding: var(--space-2);
  overflow: auto;
  border-right: 1px solid var(--color-border);
  background: var(--color-panel);
}

.center-panel {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--color-bg);
}

.right-panel {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-height: 0;
  padding: var(--space-2);
  overflow: hidden;
  border-left: 1px solid var(--color-border);
  background: var(--color-panel);
}

.panel-notes {
  display: grid;
  gap: 3px;
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.panel-notes p {
  margin: 0;
}

/* 窄窗口右栏抽屉：浮层覆盖，遮罩点击/Esc 关闭。 */
.right-panel.is-drawer {
  position: fixed;
  top: 0;
  right: 0;
  bottom: 0;
  z-index: 40;
  width: min(360px, 88vw);
  border-left: 1px solid var(--color-border);
  box-shadow: var(--shadow-drawer);
}



.drawer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: var(--space-1);
  border-bottom: 1px solid var(--color-border);
}

.drawer-title {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  font-weight: 600;
}

.drawer-mask {
  position: fixed;
  inset: 0;
  z-index: 39;
  background: var(--color-mask);
}
</style>
