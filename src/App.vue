<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, shallowRef, watch } from 'vue';
import type { Channel } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import AppSelect from './components/AppSelect.vue';
import ConnectionList from './components/ConnectionList.vue';
import ForwardPanel from './components/ForwardPanel.vue';
import HistoryPanel from './components/HistoryPanel.vue';
import LogPanel from './components/LogPanel.vue';
import ReceivePanel from './components/ReceivePanel.vue';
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
  DEFAULT_PARSER_NAME,
  FLUSH_INTERVAL_MS,
  FONT_SIZE_MAX_PX,
  FONT_SIZE_MIN_PX,
  FONT_SIZE_OPTIONS,
  LEFT_COLUMN_MAX_PX,
  LEFT_COLUMN_MIN_PX,
  LOG_OPTIONS_DEBOUNCE_MS,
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
  clearHistory,
  closeChannel,
  createDataChannel,
  deleteHistory,
  disconnectConnection,
  getStats,
  listHistory,
  listParsers,
  listSerialPorts,
  loadConfig,
  onAppNotice,
  onChannelStateChanged,
  onConnectionListChanged,
  onHistoryChanged,
  onLogStateChanged,
  onStatsUpdated,
  openChannel,
  pickLogDirectory,
  saveConfig,
  sendData,
  setBufferLimit,
  setDisplayFormat,
  setHistoryPinned,
  setLogOptions,
  setParser,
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
  ConnectionInfo,
  DisplayFormat,
  ForwardConfig,
  HistoryEntry,
  HistoryView,
  LineEnding,
  LogState,
  ParserInfo,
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
  TRANSPORT_LABELS,
  validateForwardDraft,
  type ForwardMode,
} from './types/transportDraft';
import { channelStateIcon, channelStateLabel, formatByteCount } from './utils/format';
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
const theme = ref<Theme>('dark');
/** true 使用系统标题栏；false（默认）使用自绘无边框标题栏。 */
const useSystemTitleBar = ref(false);
const titleBarBusy = ref(false);
const format = ref<DisplayFormat>('ascii');
const showHexOffset = ref(false);

// 接收显示解析器：列表来自后端 registry，选择持久化到 config.parser。
const parserList = ref<ParserInfo[]>([{ name: DEFAULT_PARSER_NAME, label: '透传' }]);
const parserName = ref(DEFAULT_PARSER_NAME);
const parserBusy = ref(false);
const parserError = ref('');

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
const isSending = ref(false);
const sendTarget = ref<SendTarget>('active');

// 发送历史由后端维护（固定项持久化），前端只缓存最新 HistoryView。
const historyView = ref<HistoryView>({
  entries: [],
  isPersistenceEnabled: true,
  error: null,
});
const historyError = ref('');
const historyBusy = ref(false);

// 日志：默认关闭，选项随配置持久化但不自动开启。
const logState = ref<LogState>({ isActive: false, directory: null, error: null });
const logLastDirectory = ref<string | null>(null);
const logTimestampEnabled = ref(true);
/** 已生效/已持久化的格式。 */
const logTimestampFormat = ref('%H:%M:%S%.3f');
/** 输入框当前文本（可能尚未通过后端校验）。 */
const logTimestampFormatInput = ref('%H:%M:%S%.3f');
const logError = ref('');
const logBusy = ref(false);

// 接收缓冲上限（MiB），随 ui.bufferLimitBytes 持久化。
const bufferLimitMiB = ref(4);
const bufferLimitError = ref('');

const serialPorts = ref<SerialPortInfo[]>([]);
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
const forwardStats = ref<ChannelStats>(createEmptyStats());
/** 本次打开实际挂载的转发配置；null 表示未开启转发。 */
const activeForward = ref<ForwardConfig | null>(null);

const blocks = shallowRef<DisplayBlock[]>([]);
const stats = ref<ChannelStats>(createEmptyStats());

const isOpen = computed(() => channelState.value === 'open');
const isOpening = computed(() => channelState.value === 'opening');
const canOpen = computed(() => !isOpen.value && !isOpening.value);
const supportsConnections = computed(() => supportsConnectionList(transportKind.value));
const transportLabel = computed(() => TRANSPORT_LABELS[transportKind.value]);
const parserLabel = computed(
  () => parserList.value.find((parser) => parser.name === parserName.value)?.label ?? parserName.value,
);

const formatOptions: SelectOption<DisplayFormat>[] = [
  { value: 'ascii', label: 'ASCII' },
  { value: 'utf8', label: 'UTF-8' },
  { value: 'hex', label: 'HEX' },
];

const parserOptions = computed<SelectOption<string>[]>(() =>
  parserList.value.map((parser) => ({ value: parser.name, label: parser.label })),
);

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
  transportKind.value === 'serial' ? draftToForwardConfig(draft) : null,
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
    transportKind.value === 'serial' &&
    (activeForward.value !== null || draft.forwardMode !== 'off'),
);
const forwardTargetSummary = computed(() => {
  const config = activeForward.value ?? forwardConfigPreview.value;
  return config ? describeForwardConfig(config) : '';
});
const forwardHint = computed(() => {
  const config = activeForward.value;
  if (!config) {
    return '';
  }
  const modeText = config.mode === 'server' ? '服务端透传' : '定向转发';
  return `转发已开启（${modeText} → ${describeForwardConfig(config)}）：自动双向透传；手动发送仅写入源串口。`;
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
      case FRAME_KIND_ENTRY:
        displayBuffer.append({
          seq: frame.seq,
          roleIndex: frame.roleIndex,
          directionIndex: frame.directionIndex,
          connectionId: frame.connectionId,
          receivedAtMs: frame.receivedAtMs,
          text: frame.text,
        });
        scheduleFlush();
        break;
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

/** 仅串口源可挂转发；其他传输类型 open_channel 时传 null。 */
function buildForwardConfig(): ForwardConfig | null {
  return transportKind.value === 'serial' ? draftToForwardConfig(draft) : null;
}

function buildAppConfig(): AppConfig {
  return {
    schemaVersion: 1,
    lastChannel: buildConfig(),
    lastForward: buildForwardConfig(),
    parser: parserName.value,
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

function applyTheme(next: Theme): void {
  theme.value = next;
  document.documentElement.dataset.theme = next;
}

function applyConfig(config: AppConfig): void {
  applyTheme(config.ui.theme);
  format.value = config.ui.format;
  showHexOffset.value = config.ui.showHexOffset;
  useSystemTitleBar.value = config.ui.useSystemTitleBar;
  void syncSystemTitleBar(useSystemTitleBar.value);
  parserName.value = resolveParserName(config.parser);
  bufferLimitMiB.value = config.ui.bufferLimitBytes / MIB_BYTES;
  const widths = config.ui.columnWidthsPx;
  columnWidths.value = [clampLeftColumn(widths[0]), clampRightColumn(widths[1])];
  applyFontSize(config.ui.fontSizePx);

  logLastDirectory.value =
    config.log.lastDirectory && config.log.lastDirectory.trim() !== ''
      ? config.log.lastDirectory
      : null;
  logTimestampEnabled.value = config.log.isTimestampEnabled;
  logTimestampFormat.value = config.log.timestampFormat;
  logTimestampFormatInput.value = config.log.timestampFormat;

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

async function handleOpen(): Promise<void> {
  channelError.value = '';
  sendError.value = '';
  forwardError.value = '';
  const forward = buildForwardConfig();
  if (transportKind.value === 'serial') {
    const forwardIssue = validateForwardDraft(draft);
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
    channelState.value = snapshot.state;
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
  forwardStats.value = createEmptyStats();
}

async function handleClose(): Promise<void> {
  try {
    await closeChannel('primary');
    channelState.value = 'closed';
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

function handleFormatChangeFromPanel(value: DisplayFormat): void {
  if (value === format.value) {
    return;
  }
  format.value = value;
  void applyDisplayFormat();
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
  transportKind.value = kind;
  channelError.value = '';
  resetConnectionState();
  activeForward.value = null;
  resetForwardRuntime();
  if (kind === 'serial' && serialPorts.value.length === 0) {
    void refreshPorts();
  }
  schedulePersist();
}

function toggleTheme(): void {
  applyTheme(theme.value === 'dark' ? 'light' : 'dark');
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
// 接收显示解析器（可插拔管道；只影响显示与日志，不影响传输/转发）
// ---------------------------------------------------------------------------

async function loadParsers(): Promise<void> {
  try {
    const parsers = await listParsers();
    if (parsers.length > 0) {
      parserList.value = parsers;
    }
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

function resolveParserName(name: unknown): string {
  const candidate = typeof name === 'string' ? name.trim() : '';
  if (candidate !== '' && parserList.value.some((parser) => parser.name === candidate)) {
    return candidate;
  }
  return DEFAULT_PARSER_NAME;
}

async function applyParserSelection(name: string): Promise<boolean> {
  if (parserBusy.value) {
    return false;
  }
  if (name === parserName.value) {
    return true;
  }
  parserBusy.value = true;
  parserError.value = '';
  try {
    await setParser(name);
    parserName.value = name;
    schedulePersist();
    return true;
  } catch (error) {
    parserError.value = describeError(error);
    noticeMessage.value = parserError.value;
    return false;
  } finally {
    parserBusy.value = false;
  }
}

function handleParserChange(name: string): void {
  // 失败时 parserName 不会被更新，AppSelect 会继续显示后端仍生效的解析器。
  void applyParserSelection(name);
}

/** 启动时把配置中的解析器同步给后端；失败仅行内提示，不阻塞启动。 */
async function syncParserToBackend(): Promise<void> {
  try {
    await setParser(parserName.value);
  } catch (error) {
    parserError.value = describeError(error);
    noticeMessage.value = parserError.value;
  }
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

function handleBufferLimitChange(event: Event): void {
  const input = event.target as HTMLInputElement;
  const parsed = Number(input.value);
  if (!Number.isFinite(parsed)) {
    bufferLimitError.value = `缓冲上限需为 ${BUFFER_LIMIT_MIB_MIN}–${BUFFER_LIMIT_MIB_MAX} MiB 的数字`;
    input.value = String(bufferLimitMiB.value);
    return;
  }
  void applyBufferLimitMiB(parsed);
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
// 发送历史：后端维护（固定项持久化），前端只渲染最新 HistoryView
// ---------------------------------------------------------------------------

async function loadHistory(): Promise<void> {
  try {
    historyView.value = await listHistory();
    historyError.value = '';
  } catch (error) {
    historyError.value = describeError(error);
  }
}

async function runHistoryAction(action: () => Promise<HistoryView>): Promise<void> {
  if (historyBusy.value) {
    return;
  }
  historyBusy.value = true;
  historyError.value = '';
  try {
    historyView.value = await action();
  } catch (error) {
    historyError.value = describeError(error);
  } finally {
    historyBusy.value = false;
  }
}

function handleHistoryTogglePin(entry: HistoryEntry): void {
  void runHistoryAction(() => setHistoryPinned(entry.id, !entry.isPinned));
}

function handleHistoryDelete(entry: HistoryEntry): void {
  void runHistoryAction(() => deleteHistory(entry.id));
}

function handleHistoryClear(includePinned: boolean): void {
  void runHistoryAction(() => clearHistory(includePinned));
}

function handleHistoryFill(entry: HistoryEntry): void {
  sendContent.value = entry.content;
  sendError.value = '';
  sendInfo.value = '';
}

// ---------------------------------------------------------------------------
// 发送：HEX 校验、目标、历史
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

function handleContentChange(value: string): void {
  sendContent.value = value;
  sendInfo.value = '';
}

function handleTargetChange(target: SendTarget): void {
  sendTarget.value = target;
}

async function handleSend(): Promise<void> {
  sendInfo.value = '';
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
  isSending.value = true;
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
    isSending.value = false;
  }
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

/** 服务端透传模式下断开 forward 通道上的设备。 */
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

// 连接随时可能变化：当前指定的发送目标消失时回落到“当前连接”。
watch(connections, (list) => {
  const target = sendTarget.value;
  if (
    typeof target === 'object' &&
    !list.some((connection) => connection.id === target.connection)
  ) {
    sendTarget.value = 'active';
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
        if (payload.state === 'closed') {
          forwardConnections.value = [];
          forwardDisconnectingIds.value = [];
        }
        return;
      }
      channelState.value = payload.state;
      if (payload.error) {
        channelError.value = payload.error;
      } else if (payload.state === 'open') {
        channelError.value = '';
      }
      if (payload.state === 'closed') {
        resetConnectionState();
        // 后端关闭 primary 时会一并关闭 forward；事件顺序不保证，这里先收尾。
        activeForward.value = null;
        forwardState.value = 'closed';
        forwardConnections.value = [];
        forwardStats.value = createEmptyStats();
      }
    }),
    await onStatsUpdated((payload) => {
      if (payload.role === 'forward') {
        forwardStats.value = payload.stats;
        return;
      }
      stats.value = payload.stats;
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
    await onHistoryChanged((payload) => {
      historyView.value = payload;
      historyError.value = '';
    }),
  );
}

onMounted(async () => {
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
  await loadParsers();
  await refreshPorts();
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
  await syncParserToBackend();
  await syncLogOptionsToBackend();
  await syncBufferLimitToBackend();
  await loadHistory();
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
  dataChannel = null;
});
</script>

<template>
  <div class="app-shell" :class="{ 'is-resizing': draggingSide !== null }">
    <TitleBar
      v-if="!useSystemTitleBar"
      :theme="theme"
      @window-error="handleWindowError"
    />
    <header class="toolbar">
      <div v-if="useSystemTitleBar" class="brand">
        <span class="brand-name">CommBridge</span>
        <span class="brand-version">v{{ APP_VERSION }}</span>
      </div>
      <span class="transport-badge">{{ transportLabel }}</span>
      <button class="primary" :disabled="!canOpen" @click="handleOpen">
        {{ isOpening ? '打开中…' : '打开' }}
      </button>
      <button
        class="ghost"
        :disabled="channelState === 'closed' || isOpening"
        @click="handleClose"
      >
        关闭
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
      <label
        class="toolbar-item parser-item"
        :title="`接收显示解析器：${parserLabel}（只影响显示与日志，不影响传输/转发）`"
      >
        解析器
        <AppSelect
          class="parser-select"
          compact
          :model-value="parserName"
          :options="parserOptions"
          :disabled="parserBusy"
          aria-label="接收显示解析器"
          @update:model-value="handleParserChange"
        />
      </label>
      <span v-if="parserError" class="parser-error" :title="parserError" aria-live="polite">
        解析器错误
      </span>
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
      <button class="ghost small" @click="toggleTheme">
        {{ theme === 'dark' ? '☾ 深色' : '☀ 浅色' }}
      </button>
      <label class="toolbar-check" title="关闭时使用自绘无边框标题栏">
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
        class="ghost small"
        :class="{ active: leftPanelVisible }"
        :aria-pressed="leftPanelVisible"
        aria-label="显示或隐藏左栏"
        title="显示/隐藏左栏"
        @click="toggleLeftPanel"
      >
        左栏
      </button>
      <button
        class="ghost small"
        :class="{ active: effectiveRightVisible }"
        :aria-pressed="effectiveRightVisible"
        :aria-label="isCompact ? '打开或关闭右栏抽屉' : '显示或隐藏右栏'"
        :title="isCompact ? '右栏抽屉（窄窗口）' : '显示/隐藏右栏'"
        @click="toggleRightPanel"
      >
        {{ isCompact ? '右栏抽屉' : '右栏' }}
      </button>
      <span class="spacer" />
      <span
        class="state-pill"
        :data-state="channelState"
        :title="channelError || channelStateLabel(channelState)"
      >
        <span class="state-icon">{{ channelStateIcon(channelState) }}</span>
        {{ channelStateLabel(channelState) }}
      </span>
    </header>

    <main class="workspace" :class="workspaceClass" :style="workspaceStyle">
      <aside v-if="leftPanelVisible" class="left-panel" aria-label="通道配置与日志">
        <TransportConfigPanel
          :kind="transportKind"
          :draft="draft"
          :serial-ports="serialPorts"
          :disabled="isOpen || isOpening"
          @kind-change="handleKindChange"
          @refresh-ports="refreshPorts"
        />

        <LogPanel
          :state="logState"
          :directory="effectiveLogDirectory"
          :is-timestamp-enabled="logTimestampEnabled"
          :timestamp-format="logTimestampFormatInput"
          :error="logError"
          :busy="logBusy"
          :persistence-enabled="persistenceEnabled"
          @toggle="handleLogToggle"
          @pick-directory="handlePickLogDirectory"
          @timestamp-toggle="handleLogTimestampToggle"
          @format-change="handleLogFormatInput"
        />

        <section class="buffer-section">
          <div class="panel-head">
            <h3>接收缓冲上限</h3>
            <span class="hint">{{ formatByteCount(stats.bufferLimitBytes) }}</span>
          </div>
          <label class="field">
            <span class="label">
              上限 (MiB · {{ BUFFER_LIMIT_MIB_MIN }}–{{ BUFFER_LIMIT_MIB_MAX }})
            </span>
            <input
              :value="bufferLimitMiB"
              type="number"
              :min="BUFFER_LIMIT_MIB_MIN"
              :max="BUFFER_LIMIT_MIB_MAX"
              :step="BUFFER_LIMIT_MIB_STEP"
              @change="handleBufferLimitChange"
            />
          </label>
          <p v-if="bufferLimitError" class="error">{{ bufferLimitError }}</p>
          <p v-else class="hint">超限丢弃最旧数据；修改后立即生效并持久化。</p>
        </section>

        <div class="panel-notes">
          <p v-if="channelError" class="error">{{ channelError }}</p>
          <p v-if="noticeMessage" class="notice">{{ noticeMessage }}</p>
          <p v-if="configPath" class="config-path" :title="configPath">配置：{{ configPath }}</p>
          <p v-if="!persistenceEnabled" class="notice">配置目录不可写，本次仅内存保存</p>
          <p class="hint">阶段 6+：可插拔 Parser 管道、无边框自绘标题栏已接入。</p>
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
        :title="`拖拽调整左栏宽度（当前 ${columnWidths[0]}px，双击恢复默认 ${DEFAULT_COLUMN_WIDTHS[0]}px）`"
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
          @clear="handleClear"
          @dismiss-overflow="hasOverflow = false"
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
          :forward-hint="forwardHint"
          @content-change="handleContentChange"
          @format-change="handleFormatChangeFromPanel"
          @line-ending-change="lineEnding = $event"
          @target-change="handleTargetChange"
          @send="handleSend"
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
        :title="`拖拽调整右栏宽度（当前 ${columnWidths[1]}px，双击恢复默认 ${DEFAULT_COLUMN_WIDTHS[1]}px）`"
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
          :mode-label="forwardModeLabel"
          :target-summary="forwardTargetSummary"
          :is-server="forwardIsServer"
          :active="forwardActive"
          :error="forwardError"
          :stats="forwardStats"
          :connections="forwardConnections"
          :disconnecting-ids="forwardDisconnectingIds"
          :can-disconnect="isOpen"
          @disconnect="handleForwardDisconnect"
        />
        <ConnectionList
          v-else
          :connections="connections"
          :target="sendTarget"
          :supports-connections="supportsConnections"
          :is-open="isOpen"
          :disconnecting-ids="disconnectingIds"
          @target-change="handleTargetChange"
          @disconnect="handleDisconnect"
        />
        <HistoryPanel
          :view="historyView"
          :error="historyError"
          :busy="historyBusy"
          @fill="handleHistoryFill"
          @toggle-pin="handleHistoryTogglePin"
          @delete="handleHistoryDelete"
          @clear="handleHistoryClear"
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
      :format="format"
      :state="channelState"
      :connection-count="connections.length"
      :persistence-enabled="persistenceEnabled"
      :forward-active="forwardActive"
      :forward-state="forwardState"
      :forward-stats="forwardStats"
      :log-state="logState"
      @retry-log="handleLogToggle"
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
  gap: var(--space-2);
  padding: 5px var(--space-3);
  border-bottom: 1px solid var(--color-border);
  background: var(--color-panel);
}

.brand {
  display: flex;
  align-items: baseline;
  gap: 5px;
}

.brand-name {
  color: var(--color-accent);
  font-weight: 650;
  letter-spacing: 0.02em;
}

.brand-version {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 10px;
}

.transport-badge {
  padding: 0 6px;
  border: 1px solid var(--color-border);
  border-radius: 3px;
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

.parser-select {
  width: 152px;
}

.font-select {
  width: 68px;
}

.parser-error {
  color: var(--color-danger);
  font-size: var(--font-size-small);
  white-space: nowrap;
  cursor: help;
}

.state-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  border: 1px solid var(--color-border);
  border-radius: 3px;
  font-size: 12px;
  font-weight: 600;
  line-height: 20px;
}

.state-pill[data-state="open"] {
  border-color: var(--color-success);
  color: var(--color-success);
}

.state-pill[data-state="opening"] {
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
  font-size: 9px;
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
  outline: 1px solid var(--color-accent);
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

.config-path {
  overflow: hidden;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.buffer-section {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.buffer-section .field {
  display: grid;
  gap: 3px;
}

.buffer-section .field > .label {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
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
  box-shadow: -8px 0 24px rgba(0, 0, 0, 0.35);
}

.right-panel.is-drawer .history-panel {
  min-height: 0;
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
