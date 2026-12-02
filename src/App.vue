<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue';
import type { Channel } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import {
  attachDataChannel,
  clearBuffer,
  closeChannel,
  createDataChannel,
  getStats,
  listSerialPorts,
  loadConfig,
  onAppNotice,
  onChannelStateChanged,
  onConnectionListChanged,
  onStatsUpdated,
  openChannel,
  saveConfig,
  sendData,
  setDisplayFormat,
} from './services/tauri/channelService';
import {
  decodeDataFrame,
  FRAME_KIND_DROP,
  FRAME_KIND_ENTRY,
  FRAME_KIND_RESET,
} from './display/binaryFrame';
import { DisplayBuffer, type DisplayBlock } from './display/displayBuffer';
import type {
  AppConfig,
  ChannelState,
  ChannelStats,
  ConnectionInfo,
  DisplayFormat,
  SerialPortInfo,
  Theme,
  TransportConfig,
} from './types/ipc';

type TransportKind = 'serial' | 'tcpClient' | 'tcpServer';

const transportKind = ref<TransportKind>('serial');
const format = ref<DisplayFormat>('ascii');
const showHexOffset = ref(false);
const channelState = ref<ChannelState>('closed');
const errorMessage = ref('');
const noticeMessage = ref('');
const persistenceEnabled = ref(true);
const configPath = ref('');
const hasOverflow = ref(false);
const sendContent = ref('');
const sendError = ref('');
const isSending = ref(false);
const serialPorts = ref<SerialPortInfo[]>([]);
const connections = ref<ConnectionInfo[]>([]);
const blocks = shallowRef<DisplayBlock[]>([]);
const stats = ref<ChannelStats>({
  rxBytesTotal: 0,
  txBytesTotal: 0,
  rxBytesPerSecond: 0,
  txBytesPerSecond: 0,
  bufferBytes: 0,
  bufferLimitBytes: 0,
});

const serialPortName = ref('COM4');
const baudRate = ref(115200);
const dataBits = ref(8);
const stopBits = ref<'one' | 'two'>('one');
const parity = ref<'none' | 'odd' | 'even'>('none');
const flowControl = ref<'none' | 'software' | 'hardware'>('none');
const remoteHost = ref('127.0.0.1');
const remotePort = ref(9000);
const reconnectEnabled = ref(true);
const initialDelayMs = ref(1000);
const maxDelayMs = ref(10000);
const bindAddress = ref('0.0.0.0');
const listenPort = ref(9001);

const displayBuffer = new DisplayBuffer();
let flushTimer: number | null = null;
let dataChannel: Channel<ArrayBuffer> | null = null;
const unlistenFns: UnlistenFn[] = [];

const isOpen = computed(() => channelState.value === 'open');
const stateLabel = computed(() => {
  switch (channelState.value) {
    case 'open':
      return '已连接';
    case 'opening':
      return '连接中';
    case 'error':
      return '错误';
    default:
      return '断开';
  }
});
const bufferPercent = computed(() => {
  const limit = stats.value.bufferLimitBytes;
  if (limit <= 0) {
    return 0;
  }
  return Math.min(100, Math.round((stats.value.bufferBytes / limit) * 100));
});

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
  }, 30);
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

function buildConfig(): TransportConfig {
  if (transportKind.value === 'serial') {
    return {
      kind: 'serial',
      portName: serialPortName.value,
      baudRate: baudRate.value,
      dataBits: dataBits.value,
      stopBits: stopBits.value,
      parity: parity.value,
      flowControl: flowControl.value,
    };
  }
  if (transportKind.value === 'tcpClient') {
    return {
      kind: 'tcpClient',
      remoteHost: remoteHost.value,
      remotePort: remotePort.value,
      reconnect: {
        enabled: reconnectEnabled.value,
        initialDelayMs: initialDelayMs.value,
        maxDelayMs: maxDelayMs.value,
      },
    };
  }
  return {
    kind: 'tcpServer',
    bindAddress: bindAddress.value,
    listenPort: listenPort.value,
  };
}

function currentTheme(): Theme {
  return document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
}

function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme;
}

function applyConfig(config: AppConfig): void {
  applyTheme(config.ui.theme);
  format.value = config.ui.format;
  showHexOffset.value = config.ui.showHexOffset;

  const channel = config.lastChannel;
  if (!channel) {
    return;
  }
  transportKind.value = channel.kind;
  if (channel.kind === 'serial') {
    serialPortName.value = channel.portName;
    baudRate.value = channel.baudRate;
    dataBits.value = channel.dataBits;
    stopBits.value = channel.stopBits;
    parity.value = channel.parity;
    flowControl.value = channel.flowControl;
  } else if (channel.kind === 'tcpClient') {
    remoteHost.value = channel.remoteHost;
    remotePort.value = channel.remotePort;
    reconnectEnabled.value = channel.reconnect.enabled;
    initialDelayMs.value = channel.reconnect.initialDelayMs;
    maxDelayMs.value = channel.reconnect.maxDelayMs;
  } else {
    bindAddress.value = channel.bindAddress;
    listenPort.value = channel.listenPort;
  }
}

function buildAppConfig(): AppConfig {
  return {
    schemaVersion: 1,
    lastChannel: buildConfig(),
    ui: {
      theme: currentTheme(),
      format: format.value,
      showHexOffset: showHexOffset.value,
    },
  };
}

async function persistConfig(): Promise<void> {
  if (!persistenceEnabled.value) {
    return;
  }
  try {
    await saveConfig(buildAppConfig());
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
}

async function refreshPorts(): Promise<void> {
  try {
    serialPorts.value = await listSerialPorts();
    const first = serialPorts.value[0];
    if (first && !serialPorts.value.some((port) => port.portName === serialPortName.value)) {
      serialPortName.value = first.portName;
    }
  } catch (error) {
    errorMessage.value = describeError(error);
  }
}

async function handleOpen(): Promise<void> {
  errorMessage.value = '';
  await persistConfig();
  try {
    const snapshot = await openChannel(buildConfig());
    channelState.value = snapshot.state;
    stats.value = snapshot.stats;
    if (format.value !== snapshot.format) {
      await setDisplayFormat('primary', format.value, showHexOffset.value);
    }
  } catch (error) {
    errorMessage.value = describeError(error);
  }
}

async function handleClose(): Promise<void> {
  try {
    await closeChannel('primary');
    channelState.value = 'closed';
  } catch (error) {
    errorMessage.value = describeError(error);
  }
}

async function handleClear(): Promise<void> {
  try {
    await clearBuffer('primary');
    displayBuffer.reset();
    blocks.value = [];
    hasOverflow.value = false;
  } catch (error) {
    errorMessage.value = describeError(error);
  }
}

async function handleFormatChange(): Promise<void> {
  if (isOpen.value) {
    try {
      await setDisplayFormat('primary', format.value, showHexOffset.value);
    } catch (error) {
      errorMessage.value = describeError(error);
    }
  }
  await persistConfig();
}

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

async function handleSend(): Promise<void> {
  sendError.value = validateSend();
  if (sendError.value || sendContent.value.length === 0) {
    return;
  }
  isSending.value = true;
  try {
    await sendData({
      role: 'primary',
      content: sendContent.value,
      format: format.value,
      lineEnding: 'none',
    });
  } catch (error) {
    sendError.value = describeError(error);
  } finally {
    isSending.value = false;
  }
}

function formatTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  const hh = String(date.getHours()).padStart(2, '0');
  const mm = String(date.getMinutes()).padStart(2, '0');
  const ss = String(date.getSeconds()).padStart(2, '0');
  const ms = String(date.getMilliseconds()).padStart(3, '0');
  return `${hh}:${mm}:${ss}.${ms}`;
}

function directionLabel(index: number): string {
  return index === 1 ? 'TX' : index === 2 ? 'SYS' : 'RX';
}

function roleLabel(index: number): string {
  return index === 1 ? 'FORWARD' : 'PRIMARY';
}

function formatByteCount(value: number): string {
  if (value < 1024) {
    return `${value} B`;
  }
  if (value < 1024 * 1024) {
    return `${(value / 1024).toFixed(1)} KiB`;
  }
  return `${(value / (1024 * 1024)).toFixed(2)} MiB`;
}

function toggleTheme(): void {
  applyTheme(currentTheme() === 'light' ? 'dark' : 'light');
  void persistConfig();
}

onMounted(async () => {
  dataChannel = createDataChannel(handleFrame);
  try {
    await attachDataChannel(dataChannel);
  } catch (error) {
    errorMessage.value = describeError(error);
  }
  unlistenFns.push(
    await onChannelStateChanged((payload) => {
      channelState.value = payload.state;
      errorMessage.value = payload.error ?? '';
    }),
    await onStatsUpdated((payload) => {
      stats.value = payload.stats;
    }),
    await onConnectionListChanged((payload) => {
      connections.value = payload.connections;
    }),
    await onAppNotice((payload) => {
      noticeMessage.value = payload.message;
    }),
  );
  await refreshPorts();
  try {
    const view = await loadConfig();
    persistenceEnabled.value = view.isPersistenceEnabled;
    configPath.value = view.path;
    if (!view.isPersistenceEnabled) {
      noticeMessage.value = view.error ?? '配置目录不可写，本次不保存配置';
    }
    applyConfig(view.config);
  } catch (error) {
    noticeMessage.value = describeError(error);
  }
  try {
    const current = await getStats();
    stats.value = current.stats;
  } catch {
    // 统计尚未就绪时保持零值，不打断界面。
  }
});

onUnmounted(() => {
  for (const unlisten of unlistenFns) {
    unlisten();
  }
  if (flushTimer !== null) {
    window.clearTimeout(flushTimer);
  }
});
</script>

<template>
  <div class="app-shell">
    <header class="toolbar">
      <div class="brand">CommBridge</div>
      <select v-model="transportKind" :disabled="isOpen">
        <option value="serial">串口</option>
        <option value="tcpClient">TCP 客户端</option>
        <option value="tcpServer">TCP 服务端</option>
      </select>
      <button class="primary" :disabled="isOpen" @click="handleOpen">打开</button>
      <button :disabled="!isOpen" @click="handleClose">关闭</button>
      <span class="divider" />
      <select v-model="format" @change="handleFormatChange">
        <option value="ascii">ASCII</option>
        <option value="utf8">UTF-8</option>
        <option value="hex">HEX</option>
      </select>
      <label class="inline-check">
        <input v-model="showHexOffset" type="checkbox" @change="handleFormatChange" />
        偏移
      </label>
      <button class="ghost" @click="toggleTheme">主题</button>
      <span class="state" :data-state="channelState">{{ stateLabel }}</span>
    </header>

    <main class="workspace">
      <aside class="left-panel">
        <h3>当前通道</h3>
        <template v-if="transportKind === 'serial'">
          <label>
            串口
            <span class="row">
              <select v-model="serialPortName">
                <option v-for="port in serialPorts" :key="port.portName" :value="port.portName">
                  {{ port.portName }} · {{ port.portType }}
                </option>
              </select>
              <button class="ghost small" @click="refreshPorts">刷新</button>
            </span>
          </label>
          <label>波特率 <input v-model.number="baudRate" type="number" min="50" /></label>
          <label>
            数据位
            <select v-model.number="dataBits">
              <option :value="5">5</option>
              <option :value="6">6</option>
              <option :value="7">7</option>
              <option :value="8">8</option>
            </select>
          </label>
          <label>
            停止位
            <select v-model="stopBits">
              <option value="one">1</option>
              <option value="two">2</option>
            </select>
          </label>
          <label>
            校验
            <select v-model="parity">
              <option value="none">无</option>
              <option value="odd">奇</option>
              <option value="even">偶</option>
            </select>
          </label>
          <label>
            流控
            <select v-model="flowControl">
              <option value="none">无</option>
              <option value="software">软件</option>
              <option value="hardware">硬件</option>
            </select>
          </label>
        </template>

        <template v-else-if="transportKind === 'tcpClient'">
          <label>远端地址 <input v-model="remoteHost" type="text" /></label>
          <label>远端端口 <input v-model.number="remotePort" type="number" min="1" max="65535" /></label>
          <label class="inline-check">
            <input v-model="reconnectEnabled" type="checkbox" />
            断线重连
          </label>
          <label>初始重连(ms) <input v-model.number="initialDelayMs" type="number" min="100" /></label>
          <label>最大重连(ms) <input v-model.number="maxDelayMs" type="number" min="100" /></label>
        </template>

        <template v-else>
          <label>监听地址 <input v-model="bindAddress" type="text" /></label>
          <label>监听端口 <input v-model.number="listenPort" type="number" min="1" max="65535" /></label>
        </template>

        <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
        <p v-if="noticeMessage" class="notice">{{ noticeMessage }}</p>
        <p v-if="configPath" class="config-path">配置: {{ configPath }}</p>
      </aside>

      <section class="center-panel">
        <div class="receive-pane">
          <div class="pane-header">
            <span>接收 / 发送</span>
            <span class="pane-actions">
              <button class="ghost small" @click="handleClear">清空</button>
            </span>
          </div>
          <div v-if="hasOverflow" class="warning-bar">
            缓冲区已达上限，已丢弃最旧数据
            <button class="ghost small" @click="hasOverflow = false">关闭</button>
          </div>
          <div class="receive-list">
            <div v-if="blocks.length === 0" class="empty">等待数据…</div>
            <div v-for="block in blocks" :key="block.seq" class="block">
              <div class="block-prefix">
                <span class="timestamp">{{ formatTime(block.receivedAtMs) }}</span>
                <span class="direction">{{ directionLabel(block.directionIndex) }}</span>
                <span class="role">{{ roleLabel(block.roleIndex) }}</span>
              </div>
              <pre class="block-data">{{ block.text }}</pre>
            </div>
          </div>
        </div>

        <div class="send-pane">
          <div class="pane-header">
            <span>发送</span>
            <span class="muted">{{ format.toUpperCase() }}</span>
          </div>
          <textarea
            v-model="sendContent"
            spellcheck="false"
            placeholder="Ctrl+Enter 发送；HEX 模式输入带空格的十六进制"
            @keydown.ctrl.enter.prevent="handleSend"
          />
          <div class="send-actions">
            <span class="error">{{ sendError }}</span>
            <button class="primary" :disabled="isSending" @click="handleSend">发送</button>
          </div>
        </div>
      </section>

      <aside class="right-panel">
        <h3>统计</h3>
        <dl class="stats">
          <dt>接收</dt><dd>{{ formatByteCount(stats.rxBytesTotal) }}</dd>
          <dt>发送</dt><dd>{{ formatByteCount(stats.txBytesTotal) }}</dd>
          <dt>接收速度</dt><dd>{{ formatByteCount(stats.rxBytesPerSecond) }}/s</dd>
          <dt>发送速度</dt><dd>{{ formatByteCount(stats.txBytesPerSecond) }}/s</dd>
          <dt>缓冲</dt><dd>{{ formatByteCount(stats.bufferBytes) }}</dd>
        </dl>
        <h3>连接</h3>
        <div v-if="connections.length === 0" class="muted">暂无连接设备</div>
        <ul v-else class="connection-list">
          <li v-for="connection in connections" :key="connection.id">
            <span>{{ connection.label }}</span>
            <span class="muted">{{ connection.state }}</span>
          </li>
        </ul>
      </aside>
    </main>

    <footer class="status-bar">
      <span>RX {{ formatByteCount(stats.rxBytesTotal) }}</span>
      <span>TX {{ formatByteCount(stats.txBytesTotal) }}</span>
      <span>{{ formatByteCount(stats.rxBytesPerSecond) }}/s ↓</span>
      <span>{{ formatByteCount(stats.txBytesPerSecond) }}/s ↑</span>
      <span>缓冲 {{ bufferPercent }}%</span>
      <span>格式 {{ format.toUpperCase() }}</span>
      <span class="state" :data-state="channelState">{{ stateLabel }}</span>
    </footer>
  </div>
</template>

<style scoped>
.app-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-width: 900px;
}

.toolbar {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: var(--space-2) var(--space-3);
  border-bottom: 1px solid var(--color-border);
  background: var(--color-panel);
}

.brand {
  font-weight: 650;
  color: var(--color-accent);
  margin-right: var(--space-2);
}

.divider {
  width: 1px;
  height: 20px;
  background: var(--color-border);
  margin: 0 var(--space-1);
}

.workspace {
  display: grid;
  grid-template-columns: 280px minmax(0, 1fr) 240px;
  flex: 1;
  min-height: 0;
}

.left-panel,
.right-panel {
  background: var(--color-panel);
  padding: var(--space-3);
  overflow: auto;
}

.left-panel {
  border-right: 1px solid var(--color-border);
}

.right-panel {
  border-left: 1px solid var(--color-border);
}

h3 {
  margin: 0 0 var(--space-2);
  font-size: 13px;
  font-weight: 600;
}

label {
  display: grid;
  gap: var(--space-1);
  margin-bottom: var(--space-2);
  color: var(--color-text-muted);
}

label .row {
  display: flex;
  gap: var(--space-1);
}

input,
select,
textarea,
button {
  font: inherit;
  color: var(--color-text);
  background: var(--color-bg);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  padding: 5px 7px;
}

input:focus,
select:focus,
textarea:focus,
button:focus-visible {
  outline: 1px solid var(--color-accent);
  border-color: var(--color-accent);
}

button {
  cursor: pointer;
}

button:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

button.primary {
  background: var(--color-accent);
  border-color: var(--color-accent);
  color: #102030;
  font-weight: 600;
}

button.ghost {
  background: transparent;
}

button.small {
  padding: 2px 6px;
  font-size: 12px;
}

.inline-check {
  display: flex;
  grid-template-columns: none;
  align-items: center;
  gap: var(--space-1);
}

.inline-check input {
  width: auto;
}

.center-panel {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.receive-pane {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

.pane-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 6px var(--space-2);
  border-bottom: 1px solid var(--color-border);
  color: var(--color-text-muted);
}

.receive-list {
  flex: 1;
  min-height: 0;
  overflow: auto;
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  line-height: 1.45;
}

.block {
  padding: var(--space-1) var(--space-2);
  border-bottom: 1px solid var(--color-border);
}

.block-prefix {
  display: flex;
  gap: var(--space-2);
  color: var(--color-text-muted);
  font-size: 12px;
}

.timestamp {
  color: var(--color-timestamp);
}

.direction {
  color: var(--color-accent);
}

.block-data {
  margin: 2px 0 0;
  white-space: pre;
  overflow-x: auto;
  color: var(--color-text);
}

.empty,
.muted {
  color: var(--color-text-muted);
}

.empty {
  padding: var(--space-3);
}

.warning-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 4px var(--space-2);
  color: var(--color-warning);
  border-bottom: 1px solid var(--color-border);
}

.send-pane {
  display: flex;
  flex-direction: column;
  min-height: 160px;
  border-top: 1px solid var(--color-border);
}

textarea {
  flex: 1;
  resize: none;
  border: 0;
  border-radius: 0;
  font-family: var(--font-mono);
  font-size: var(--font-size-data);
  padding: var(--space-2);
}

.send-actions {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: var(--space-1) var(--space-2);
  border-top: 1px solid var(--color-border);
}

.error {
  color: var(--color-danger);
  font-size: 12px;
}

.notice {
  color: var(--color-warning);
  font-size: 12px;
}

.config-path {
  color: var(--color-text-muted);
  font-size: 11px;
  word-break: break-all;
}

.stats {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 4px 8px;
  margin: 0 0 var(--space-3);
}

.stats dt {
  color: var(--color-text-muted);
}

.stats dd {
  margin: 0;
  text-align: right;
  font-family: var(--font-mono);
}

.connection-list {
  list-style: none;
  padding: 0;
  margin: 0;
  display: grid;
  gap: var(--space-1);
}

.connection-list li {
  display: flex;
  justify-content: space-between;
  gap: var(--space-2);
  font-family: var(--font-mono);
  font-size: 12px;
}

.status-bar {
  display: flex;
  gap: var(--space-4);
  padding: 4px var(--space-3);
  border-top: 1px solid var(--color-border);
  background: var(--color-panel);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: 12px;
}

.state[data-state="open"] {
  color: var(--color-success);
}

.state[data-state="opening"] {
  color: var(--color-warning);
}

.state[data-state="error"] {
  color: var(--color-danger);
}
</style>
