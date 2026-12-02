<script setup lang="ts">
import { computed } from 'vue';
import type { SerialPortInfo, TransportKind } from '../types/ipc';
import type { TransportDraft } from '../types/transportDraft';
import { TRANSPORT_KINDS, TRANSPORT_LABELS } from '../types/transportDraft';

const props = defineProps<{
  kind: TransportKind;
  /** 与 App 共享的响应式草稿对象；子组件只改字段，不替换对象本身。 */
  draft: TransportDraft;
  serialPorts: SerialPortInfo[];
  disabled: boolean;
}>();

const emit = defineEmits<{
  (event: 'kind-change', kind: TransportKind): void;
  (event: 'refresh-ports'): void;
}>();

/** 当前值不在后端枚举结果里时补一个占位项，避免打开后下拉框显示为空。 */
const knownPorts = computed<SerialPortInfo[]>(() => {
  const current = props.draft.serialPortName;
  if (current === '' || props.serialPorts.some((port) => port.portName === current)) {
    return props.serialPorts;
  }
  return [{ portName: current, portType: '未检测到', vid: null, pid: null }, ...props.serialPorts];
});

function handleKindChange(event: Event): void {
  const value = (event.target as HTMLSelectElement).value as TransportKind;
  if (value !== props.kind) {
    emit('kind-change', value);
  }
}
</script>

<template>
  <section class="config-panel">
    <div class="panel-head">
      <h3>当前通道配置</h3>
      <span class="hint">单通道</span>
    </div>

    <label class="field">
      <span class="label">传输类型</span>
      <select :value="kind" :disabled="disabled" @change="handleKindChange">
        <option v-for="item in TRANSPORT_KINDS" :key="item" :value="item">
          {{ TRANSPORT_LABELS[item] }}
        </option>
      </select>
    </label>

    <template v-if="kind === 'serial'">
      <label class="field">
        <span class="label">串口</span>
        <span class="inline">
          <select v-model="draft.serialPortName" :disabled="disabled">
            <option v-if="knownPorts.length === 0" :value="draft.serialPortName">
              {{ draft.serialPortName || '未检测到串口' }}
            </option>
            <option v-for="port in knownPorts" :key="port.portName" :value="port.portName">
              {{ port.portName }} · {{ port.portType }}
            </option>
          </select>
          <button class="ghost small" :disabled="disabled" @click="emit('refresh-ports')">
            刷新
          </button>
        </span>
      </label>
      <label class="field">
        <span class="label">波特率</span>
        <input
          v-model.number="draft.serialBaudRate"
          type="number"
          min="50"
          max="4000000"
          step="1"
          :disabled="disabled"
        />
      </label>
      <div class="field-grid">
        <label class="field">
          <span class="label">数据位</span>
          <select v-model.number="draft.serialDataBits" :disabled="disabled">
            <option :value="5">5</option>
            <option :value="6">6</option>
            <option :value="7">7</option>
            <option :value="8">8</option>
          </select>
        </label>
        <label class="field">
          <span class="label">停止位</span>
          <select v-model="draft.serialStopBits" :disabled="disabled">
            <option value="one">1</option>
            <option value="two">2</option>
          </select>
        </label>
      </div>
      <div class="field-grid">
        <label class="field">
          <span class="label">校验</span>
          <select v-model="draft.serialParity" :disabled="disabled">
            <option value="none">无</option>
            <option value="odd">奇</option>
            <option value="even">偶</option>
          </select>
        </label>
        <label class="field">
          <span class="label">流控</span>
          <select v-model="draft.serialFlowControl" :disabled="disabled">
            <option value="none">无</option>
            <option value="software">软件</option>
            <option value="hardware">硬件</option>
          </select>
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
      <div class="field-grid">
        <label class="field">
          <span class="label">初始延迟 (ms)</span>
          <input
            v-model.number="draft.tcpReconnectInitialMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled || !draft.tcpReconnectEnabled"
          />
        </label>
        <label class="field">
          <span class="label">最大延迟 (ms)</span>
          <input
            v-model.number="draft.tcpReconnectMaxMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled || !draft.tcpReconnectEnabled"
          />
        </label>
      </div>
    </template>

    <template v-else-if="kind === 'tcpServer'">
      <label class="field">
        <span class="label">监听地址</span>
        <input v-model="draft.tcpBindAddress" type="text" placeholder="0.0.0.0" :disabled="disabled" />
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
      <p class="hint">服务端最多允许一台设备连接；连接管理见右栏。</p>
    </template>

    <template v-else-if="kind === 'udp'">
      <div class="field-grid">
        <label class="field">
          <span class="label">本地绑定地址</span>
          <input v-model="draft.udpBindAddress" type="text" placeholder="0.0.0.0" :disabled="disabled" />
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
          <input
            v-model="draft.broadcastBindAddress"
            type="text"
            placeholder="0.0.0.0"
            :disabled="disabled"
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
        <span class="label">子协议（可空）</span>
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
      <div class="field-grid">
        <label class="field">
          <span class="label">初始延迟 (ms)</span>
          <input
            v-model.number="draft.wsReconnectInitialMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled || !draft.wsReconnectEnabled"
          />
        </label>
        <label class="field">
          <span class="label">最大延迟 (ms)</span>
          <input
            v-model.number="draft.wsReconnectMaxMs"
            type="number"
            min="100"
            step="100"
            :disabled="disabled || !draft.wsReconnectEnabled"
          />
        </label>
      </div>
    </template>

    <template v-else>
      <label class="field">
        <span class="label">监听地址</span>
        <input
          v-model="draft.wsServerBindAddress"
          type="text"
          placeholder="0.0.0.0"
          :disabled="disabled"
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
        <span class="label">子协议（可空）</span>
        <input v-model="draft.wsServerSubprotocol" type="text" placeholder="可空" :disabled="disabled" />
      </label>
      <p class="hint">服务端最多允许一台设备连接；连接管理见右栏。</p>
    </template>
  </section>
</template>

<style scoped>
.config-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.field {
  display: grid;
  gap: 3px;
  margin-bottom: var(--space-2);
}

.field > .label {
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
}

.field-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 0 var(--space-2);
}

.inline {
  display: flex;
  gap: var(--space-1);
}

.inline select {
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
</style>
