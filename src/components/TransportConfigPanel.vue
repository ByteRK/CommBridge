<script setup lang="ts">
import { computed } from 'vue';
import AppCombo from './AppCombo.vue';
import AppSelect from './AppSelect.vue';
import type { SelectOption } from './select';
import { SERIAL_BAUD_PRESETS } from '../constants';
import type { LocalAddress, SerialPortInfo, TransportKind } from '../types/ipc';
import type { ForwardMode, ForwardTargetKind, TransportDraft } from '../types/transportDraft';
import {
  supportsForwarding,
  TRANSPORT_KINDS,
  TRANSPORT_LABELS,
  validateForwardDraft,
} from '../types/transportDraft';

const props = defineProps<{
  kind: TransportKind;
  /** 与 App 共享的响应式草稿对象；子组件只改字段，不替换对象本身。 */
  draft: TransportDraft;
  serialPorts: SerialPortInfo[];
  /** 启动时从后端枚举的本机 IPv4 地址，用于服务端监听地址下拉。 */
  localAddresses: LocalAddress[];
  disabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'kind-change', kind: TransportKind): void;
  (event: 'refresh-ports'): void;
}>();

type SerialStopBits = TransportDraft['serialStopBits'];
type SerialParity = TransportDraft['serialParity'];
type SerialFlowControl = TransportDraft['serialFlowControl'];

// 下拉选项集中在这里定义，模板只负责绑定；value 保留原始类型供 v-model 使用。
const transportOptions: SelectOption<TransportKind>[] = TRANSPORT_KINDS.map((kind) => ({
  value: kind,
  label: TRANSPORT_LABELS[kind],
}));

const dataBitOptions: SelectOption<number>[] = [5, 6, 7, 8].map((value) => ({
  value,
  label: String(value),
}));

const stopBitOptions: SelectOption<SerialStopBits>[] = [
  { value: 'one', label: '1' },
  { value: 'two', label: '2' },
];

const parityOptions: SelectOption<SerialParity>[] = [
  { value: 'none', label: '无' },
  { value: 'odd', label: '奇' },
  { value: 'even', label: '偶' },
];

const flowControlOptions: SelectOption<SerialFlowControl>[] = [
  { value: 'none', label: '无' },
  { value: 'software', label: '软件' },
  { value: 'hardware', label: '硬件' },
];

const baudOptions: SelectOption<number>[] = SERIAL_BAUD_PRESETS.map((value) => ({
  value,
  label: String(value),
}));

const forwardModeOptions: SelectOption<ForwardMode>[] = [
  { value: 'off', label: '关闭' },
  { value: 'directed', label: '定向转发' },
  { value: 'server', label: '服务端广播' },
];

const forwardTargetKindOptions: SelectOption<ForwardTargetKind>[] = [
  { value: 'tcpClient', label: 'TCP 客户端' },
  { value: 'serial', label: '串口' },
];

/** 当前值不在后端枚举结果里时补一个占位项，避免打开后下拉框显示为空。 */
const knownPorts = computed<SerialPortInfo[]>(() => {
  const current = props.draft.serialPortName;
  if (current === '' || props.serialPorts.some((port) => port.portName === current)) {
    return props.serialPorts;
  }
  return [{ portName: current, portType: '未检测到', vid: null, pid: null }, ...props.serialPorts];
});

function handleKindChange(value: TransportKind): void {
  if (value !== props.kind) {
    emit('kind-change', value);
  }
}

/** 当前源串口下拉；列表为空时保留一个占位项，避免下拉框显示空白。 */
const serialPortOptions = computed<SelectOption<string>[]>(() => {
  if (knownPorts.value.length === 0) {
    return [
      {
        value: props.draft.serialPortName,
        label: props.draft.serialPortName || '未检测到串口',
      },
    ];
  }
  return knownPorts.value.map((port) => ({
    value: port.portName,
    label: `${port.portName} · ${port.portType}`,
  }));
});

/** 仅当源通道是串口时才需要排除源串口作为转发目标。 */
const sourceSerialName = computed(() =>
  props.kind === 'serial' ? props.draft.serialPortName.trim().toLowerCase() : '',
);

/** 定向转发的目标串口下拉：排除源串口；当前值非法时保留并标注。 */
const forwardSerialOptions = computed<SerialPortInfo[]>(() => {
  const source = sourceSerialName.value;
  const options = props.serialPorts.filter((port) => {
    if (source === '') {
      return true;
    }
    return port.portName.trim().toLowerCase() !== source;
  });
  const current = props.draft.forwardSerialPortName.trim();
  if (current === '' || options.some((port) => port.portName === current)) {
    return options;
  }
  const sameAsSource = source !== '' && current.toLowerCase() === source;
  return [
    {
      portName: current,
      portType: sameAsSource ? '与源串口相同（非法）' : '未检测到',
      vid: null,
      pid: null,
    },
    ...options,
  ];
});

const forwardSerialPortOptions = computed<SelectOption<string>[]>(() => {
  if (forwardSerialOptions.value.length === 0) {
    return [
      {
        value: props.draft.forwardSerialPortName,
        label: props.draft.forwardSerialPortName || '未检测到串口',
      },
    ];
  }
  return forwardSerialOptions.value.map((port) => ({
    value: port.portName,
    label: `${port.portName} · ${port.portType}`,
  }));
});

/** 服务端监听地址候选：全部接口 / 回环 / 本机网卡 + 当前值兜底。 */
function bindAddressOptions(current: string): SelectOption<string>[] {
  const options: SelectOption<string>[] = [
    { value: '0.0.0.0', label: '0.0.0.0（全部接口）' },
    { value: '127.0.0.1', label: '127.0.0.1（本机回环）' },
  ];
  for (const local of props.localAddresses) {
    if (!options.some((option) => option.value === local.address)) {
      options.push({
        value: local.address,
        label: `${local.address}（${local.interface}）`,
      });
    }
  }
  const trimmed = current.trim();
  if (trimmed !== '' && !options.some((option) => option.value === trimmed)) {
    options.push({ value: trimmed, label: `${trimmed}（当前配置）` });
  }
  return options;
}

/** 与后端 validate_against 一致的行内提示；空串表示可以打开。 */
const forwardIssue = computed(() => validateForwardDraft(props.draft, props.kind));

/** 转发分区标题跟随源通道类型。 */
const forwardSectionLabel = computed(() => `${TRANSPORT_LABELS[props.kind]}转发`);

function handleForwardTargetKindChange(value: ForwardTargetKind): void {
  props.draft.forwardTargetKind = value;
  if (value !== 'serial') {
    return;
  }
  const source = sourceSerialName.value;
  const current = props.draft.forwardSerialPortName.trim();
  const currentValid =
    current !== '' && (source === '' || current.toLowerCase() !== source);
  if (currentValid) {
    return;
  }
  const first = props.serialPorts.find(
    (port) => source === '' || port.portName.trim().toLowerCase() !== source,
  );
  if (first) {
    props.draft.forwardSerialPortName = first.portName;
  }
}
</script>

<template>
  <section class="config-panel">
    <div class="panel-head">
      <h3>当前通道配置</h3>
    </div>

    <label class="field">
      <span class="label">传输类型</span>
      <AppSelect
        :model-value="kind"
        :options="transportOptions"
        :disabled="disabled"
        aria-label="传输类型"
        @update:model-value="handleKindChange"
      />
    </label>

    <template v-if="kind === 'serial'">
      <label class="field">
        <span class="label">串口</span>
        <span class="inline">
          <AppSelect
            v-model="draft.serialPortName"
            class="inline-select"
            :options="serialPortOptions"
            :disabled="disabled"
            aria-label="串口"
          />
          <button class="ghost small has-icon" :disabled="disabled" @click="emit('refresh-ports')">
            <span class="icon icon-arrows-rotate" aria-hidden="true" />
            刷新
          </button>
        </span>
      </label>
      <label class="field">
        <span class="label">波特率</span>
        <AppCombo
          v-model="draft.serialBaudRate"
          :options="baudOptions"
          :disabled="disabled"
          aria-label="波特率"
        />
      </label>
      <div class="field-grid">
        <label class="field">
          <span class="label">数据位</span>
          <AppSelect
            v-model="draft.serialDataBits"
            :options="dataBitOptions"
            :disabled="disabled"
            aria-label="数据位"
          />
        </label>
        <label class="field">
          <span class="label">停止位</span>
          <AppSelect
            v-model="draft.serialStopBits"
            :options="stopBitOptions"
            :disabled="disabled"
            aria-label="停止位"
          />
        </label>
      </div>
      <div class="field-grid">
        <label class="field">
          <span class="label">校验</span>
          <AppSelect
            v-model="draft.serialParity"
            :options="parityOptions"
            :disabled="disabled"
            aria-label="校验"
          />
        </label>
        <label class="field">
          <span class="label">流控</span>
          <AppSelect
            v-model="draft.serialFlowControl"
            :options="flowControlOptions"
            :disabled="disabled"
            aria-label="流控"
          />
        </label>
      </div>

    </template>

    <template v-else-if="kind === 'tcpClient'">
      <label class="field">
        <span class="label">远端地址</span>
        <input v-model="draft.tcpRemoteHost" type="text" placeholder="127.0.0.1" :disabled="disabled" />
      </label>
      <label class="field">
        <span class="label">远端端口</span>
        <input
          v-model.number="draft.tcpRemotePort"
          type="number"
          min="1"
          max="65535"
          :disabled="disabled"
        />
      </label>
      <label class="check-row">
        <input v-model="draft.tcpReconnectEnabled" type="checkbox" :disabled="disabled" />
        断线重连
      </label>
      <div v-if="draft.tcpReconnectEnabled" class="field-grid">
        <label class="field">
          <span class="label">初始延迟 (ms)</span>
          <input
            v-model.number="draft.tcpReconnectInitialMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled"
          />
        </label>
        <label class="field">
          <span class="label">最大延迟 (ms)</span>
          <input
            v-model.number="draft.tcpReconnectMaxMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled"
          />
        </label>
      </div>
    </template>

    <template v-else-if="kind === 'tcpServer'">
      <label class="field">
        <span class="label">监听地址</span>
        <AppSelect
          v-model="draft.tcpBindAddress"
          :options="bindAddressOptions(draft.tcpBindAddress)"
          :disabled="disabled"
          aria-label="TCP 服务端监听地址"
        />
      </label>
      <label class="field">
        <span class="label">监听端口</span>
        <input
          v-model.number="draft.tcpListenPort"
          type="number"
          min="1"
          max="65535"
          :disabled="disabled"
        />
      </label>
    </template>

    <template v-else-if="kind === 'udp'">
      <div class="field-grid">
        <label class="field">
          <span class="label">本地绑定地址</span>
          <AppSelect
            v-model="draft.udpBindAddress"
            :options="bindAddressOptions(draft.udpBindAddress)"
            :disabled="disabled"
            aria-label="UDP 本地绑定地址"
          />
        </label>
        <label class="field">
          <span class="label">本地端口</span>
          <input
            v-model.number="draft.udpBindPort"
            type="number"
            min="1"
            max="65535"
            :disabled="disabled"
          />
        </label>
      </div>
      <div class="field-grid">
        <label class="field">
          <span class="label">远端地址</span>
          <input v-model="draft.udpRemoteHost" type="text" placeholder="127.0.0.1" :disabled="disabled" />
        </label>
        <label class="field">
          <span class="label">远端端口</span>
          <input
            v-model.number="draft.udpRemotePort"
            type="number"
            min="1"
            max="65535"
            :disabled="disabled"
          />
        </label>
      </div>
    </template>

    <template v-else-if="kind === 'udpBroadcast'">
      <div class="field-grid">
        <label class="field">
          <span class="label">本地绑定地址</span>
          <AppSelect
            v-model="draft.broadcastBindAddress"
            :options="bindAddressOptions(draft.broadcastBindAddress)"
            :disabled="disabled"
            aria-label="UDP 广播本地绑定地址"
          />
        </label>
        <label class="field">
          <span class="label">本地端口</span>
          <input
            v-model.number="draft.broadcastBindPort"
            type="number"
            min="1"
            max="65535"
            :disabled="disabled"
          />
        </label>
      </div>
      <div class="field-grid">
        <label class="field">
          <span class="label">广播地址</span>
          <input
            v-model="draft.broadcastAddress"
            type="text"
            placeholder="255.255.255.255"
            :disabled="disabled"
          />
        </label>
        <label class="field">
          <span class="label">广播端口</span>
          <input
            v-model.number="draft.broadcastPort"
            type="number"
            min="1"
            max="65535"
            :disabled="disabled"
          />
        </label>
      </div>
    </template>

    <template v-else-if="kind === 'wsClient'">
      <label class="field">
        <span class="label">URL</span>
        <input v-model="draft.wsUrl" type="text" placeholder="ws://127.0.0.1:9000" :disabled="disabled" />
      </label>
      <label class="field">
        <span class="label">子协议</span>
        <input v-model="draft.wsSubprotocol" type="text" placeholder="可空" :disabled="disabled" />
      </label>
      <div class="field-grid">
        <label class="field">
          <span class="label">心跳间隔 (ms)</span>
          <input
            v-model.number="draft.wsPingIntervalMs"
            type="number"
            min="1000"
            step="1000"
            :disabled="disabled"
          />
        </label>
        <label class="field">
          <span class="label">pong 超时 (ms)</span>
          <input
            v-model.number="draft.wsPongTimeoutMs"
            type="number"
            min="500"
            step="500"
            :disabled="disabled"
          />
        </label>
      </div>
      <label class="check-row">
        <input v-model="draft.wsReconnectEnabled" type="checkbox" :disabled="disabled" />
        断线重连
      </label>
      <div v-if="draft.wsReconnectEnabled" class="field-grid">
        <label class="field">
          <span class="label">初始延迟 (ms)</span>
          <input
            v-model.number="draft.wsReconnectInitialMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled"
          />
        </label>
        <label class="field">
          <span class="label">最大延迟 (ms)</span>
          <input
            v-model.number="draft.wsReconnectMaxMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled"
          />
        </label>
      </div>
    </template>

    <template v-else>
      <label class="field">
        <span class="label">监听地址</span>
        <AppSelect
          v-model="draft.wsServerBindAddress"
          :options="bindAddressOptions(draft.wsServerBindAddress)"
          :disabled="disabled"
          aria-label="WebSocket 服务端监听地址"
        />
      </label>
      <label class="field">
        <span class="label">监听端口</span>
        <input
          v-model.number="draft.wsServerListenPort"
          type="number"
          min="1"
          max="65535"
          :disabled="disabled"
        />
      </label>
      <label class="field">
        <span class="label">子协议</span>
        <input v-model="draft.wsServerSubprotocol" type="text" placeholder="可空" :disabled="disabled" />
      </label>
    </template>

    <div v-if="supportsForwarding(kind)" class="forward-section">
      <div class="section-head">
        <span>{{ forwardSectionLabel }}</span>
      </div>

      <label class="field">
        <span class="label">转发模式</span>
        <AppSelect
          v-model="draft.forwardMode"
          :options="forwardModeOptions"
          :disabled="disabled"
          aria-label="转发模式"
        />
      </label>

      <template v-if="draft.forwardMode === 'directed'">
        <label class="field">
          <span class="label">目标类型</span>
          <AppSelect
            :model-value="draft.forwardTargetKind"
            :options="forwardTargetKindOptions"
            :disabled="disabled"
            aria-label="目标类型"
            @update:model-value="handleForwardTargetKindChange"
          />
        </label>

        <template v-if="draft.forwardTargetKind === 'tcpClient'">
          <label class="field">
            <span class="label">远端地址</span>
            <input
              v-model="draft.forwardTcpRemoteHost"
              type="text"
              placeholder="127.0.0.1"
              :disabled="disabled"
            />
          </label>
          <label class="field">
            <span class="label">远端端口</span>
            <input
              v-model.number="draft.forwardTcpRemotePort"
              type="number"
              min="1"
              max="65535"
              :disabled="disabled"
            />
          </label>
          <label class="check-row">
            <input
              v-model="draft.forwardTcpReconnectEnabled"
              type="checkbox"
              :disabled="disabled"
            />
            断线重连
          </label>
          <div v-if="draft.forwardTcpReconnectEnabled" class="field-grid">
            <label class="field">
              <span class="label">初始延迟 (ms)</span>
              <input
                v-model.number="draft.forwardTcpReconnectInitialMs"
                type="number"
                min="100"
                step="100"
                :disabled="disabled"
              />
            </label>
            <label class="field">
              <span class="label">最大延迟 (ms)</span>
              <input
                v-model.number="draft.forwardTcpReconnectMaxMs"
                type="number"
                min="100"
                step="100"
                :disabled="disabled"
              />
            </label>
          </div>
        </template>

        <template v-else>
          <label class="field">
            <span class="label">目标串口</span>
            <span class="inline">
              <AppSelect
                v-model="draft.forwardSerialPortName"
                class="inline-select"
                :options="forwardSerialPortOptions"
                :disabled="disabled"
                aria-label="目标串口"
              />
              <button class="ghost small has-icon" :disabled="disabled" @click="emit('refresh-ports')">
                <span class="icon icon-arrows-rotate" aria-hidden="true" />
                刷新
              </button>
            </span>
          </label>
          <label class="field">
            <span class="label">波特率</span>
            <AppCombo
              v-model="draft.forwardSerialBaudRate"
              :options="baudOptions"
              :disabled="disabled"
              aria-label="转发串口波特率"
            />
          </label>
          <div class="field-grid">
            <label class="field">
              <span class="label">数据位</span>
              <AppSelect
                v-model="draft.forwardSerialDataBits"
                :options="dataBitOptions"
                :disabled="disabled"
                aria-label="转发串口数据位"
              />
            </label>
            <label class="field">
              <span class="label">停止位</span>
              <AppSelect
                v-model="draft.forwardSerialStopBits"
                :options="stopBitOptions"
                :disabled="disabled"
                aria-label="转发串口停止位"
              />
            </label>
          </div>
          <div class="field-grid">
            <label class="field">
              <span class="label">校验</span>
              <AppSelect
                v-model="draft.forwardSerialParity"
                :options="parityOptions"
                :disabled="disabled"
                aria-label="转发串口校验"
              />
            </label>
            <label class="field">
              <span class="label">流控</span>
              <AppSelect
                v-model="draft.forwardSerialFlowControl"
                :options="flowControlOptions"
                :disabled="disabled"
                aria-label="转发串口流控"
              />
            </label>
          </div>
        </template>
      </template>

      <template v-else-if="draft.forwardMode === 'server'">
        <label class="field">
          <span class="label">监听地址</span>
          <AppSelect
            v-model="draft.forwardServerBindAddress"
            :options="bindAddressOptions(draft.forwardServerBindAddress)"
            :disabled="disabled"
            aria-label="转发服务端监听地址"
          />
        </label>
        <label class="field">
          <span class="label">监听端口</span>
          <input
            v-model.number="draft.forwardServerListenPort"
            type="number"
            min="1"
            max="65535"
            :disabled="disabled"
          />
        </label>
        <p class="forward-hint">
          接入设备默认接收主通道 TX；RX 在右侧设备列表选择，同一时间最多一台回传。
        </p>
      </template>

      <p v-if="forwardIssue" class="forward-error">{{ forwardIssue }}</p>
    </div>

  </section>
</template>

<style scoped>
.config-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.field {
  margin-bottom: var(--space-2);
}

.field-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 0 var(--space-2);
}

.field-grid > .field {
  min-width: 0;
}

.inline {
  display: flex;
  align-items: stretch;
  gap: var(--space-1);
}

.inline .inline-select {
  flex: 1;
  min-width: 0;
}

.check-row {
  display: flex;
  align-items: center;
  gap: var(--space-1);
  margin-bottom: var(--space-2);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.hint {
  margin: 0;
}

.forward-section {
  margin-top: var(--space-2);
  padding-top: var(--space-2);
  border-top: 1px solid var(--color-border);
}

.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-1);
  color: var(--color-text);
  font-size: var(--font-size-caption);
  font-weight: 600;
}

.section-note {
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
  font-weight: 400;
}

.forward-error {
  margin: 0 0 var(--space-1);
  color: var(--color-danger);
  font-size: var(--font-size-small);
}

.forward-hint {
  margin: 0 0 var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-2xs);
  line-height: 1.5;
}
</style>
