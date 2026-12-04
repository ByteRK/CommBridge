<script setup lang="ts">
import { computed, ref } from 'vue';
import { copyToClipboard } from '../services/clipboard';

const emit = defineEmits<{
  (event: 'close'): void;
}>();

const basicsSample = `// 单行注释；也支持 /* 块注释 */
let count = 0;         // 变量
const LIMIT = 10;      // 常量
let name = "bridge";   // 字符串
let data = blob(4, 0); // BLOB（字节数组）
count += 1;`;

const flowSample = `if count > LIMIT {
    count = 0;
} else if count == LIMIT {
    count -= 1;
} else {
    count += 1;
}

switch count {
    0 => print("zero"),
    1 | 2 => print("small"),
    _ => print("large")
}

for index in 0..10 {
    if index == 3 { continue; }
    if index == 8 { break; }
}

let total = 0;
while total < 100 {
    total += 1;
}`;

const collectionSample = `let values = [1, 2, 3];
values.push(4);
print(\`values=\${values.len}\`);   // 字符串插值

let device = #{ name: "bridge", baud: 115200 };
print(device.name);
device.baud = 9600;`;

const functionSample = `fn sum(a, b) {
    a + b              // 最后一个表达式即返回值
}

let text = \`sum=\${sum(1, 2)}\`;`;

const hookSample = `fn on_open() {
    print("script started");
}

fn on_rx(conn_id, data) {
    if match_prefix(data, "01 03") {
        send_hex("01 03 00 00 00 01 84 0A");
    }
}

fn on_timer() {
    send_text("PING\\r\\n");
}`;

interface GuideLink {
  label: string;
  url: string;
}

const links: GuideLink[] = [
  {
    label: 'Rhai 官方手册（The Rhai Book）',
    url: 'https://rhai.rs/book/',
  },
  {
    label: 'Rhai 语言参考（Language Reference / Wiki）',
    url: 'https://rhai.rs/book/ref/',
  },
  {
    label: 'Rhai 语法速查表（Cheat Sheet）',
    url: 'https://github.com/rhaiscript/rhai/blob/main/RHAI-CHEATSHEET.md',
  },
  {
    label: 'Rhai API 文档（docs.rs）',
    url: 'https://docs.rs/rhai/latest/rhai/',
  },
  {
    label: 'CommBridge 脚本说明（GitHub）',
    url: 'https://github.com/ByteRK/CommBridge/blob/master/docs/scripts.md',
  },
];

type CopyState = 'idle' | 'copied' | 'failed';
const copyState = ref<CopyState>('idle');
const copiedUrl = ref('');

const copyMessage = computed(() =>
  copyState.value === 'copied'
    ? `已复制：${copiedUrl.value}`
    : '复制失败，请手动选中链接复制',
);

async function copyLink(url: string): Promise<void> {
  const copied = await copyToClipboard(url);
  copyState.value = copied ? 'copied' : 'failed';
  copiedUrl.value = url;
}
</script>

<template>
  <section class="guide" aria-label="Rhai 编写指引">
    <div class="guide-head">
      <h3>Rhai 编写指引</h3>
      <span class="muted">基本语法 · 文档入口</span>
      <span class="spacer" />
      <button type="button" class="ghost small" @click="emit('close')">返回编辑</button>
    </div>

    <div class="guide-body">
      <section class="guide-section">
        <h4>脚本如何运行</h4>
        <p>脚本只在非转发模式启用。顶层语句在脚本启动时执行一次，之后按事件调用钩子：</p>
        <table class="guide-table">
          <thead>
            <tr>
              <th>钩子</th>
              <th>触发时机</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td><code>on_open()</code></td>
              <td>通道已打开、脚本启动时执行一次</td>
            </tr>
            <tr>
              <td><code>on_rx(conn_id, data)</code></td>
              <td>每次收到合并后的接收数据；<code>data</code> 是 BLOB（字节数组）</td>
            </tr>
            <tr>
              <td><code>on_timer()</code></td>
              <td>每隔“定时间隔”执行一次；间隔为 0 时不触发</td>
            </tr>
          </tbody>
        </table>
        <p class="note">
          <code>on_rx</code> 与接收窗口使用同一份合并数据（25 ms 空闲 / 100 ms 上限），驱动按 1
          字节读取不会把一条命令拆成多次回调；函数内声明的变量只在本次回调内有效，需要跨回调保存状态时用
          <code>state_set</code> / <code>state_get</code>。
        </p>
        <p class="note">
          若设备在 25 ms 内连续发送多条命令，它们可能被合并成一次 <code>on_rx</code>；需要严格命令边界时，请在脚本里按协议长度、帧头或分隔符拆包。
        </p>
      </section>

      <section class="guide-section">
        <h4>注释、变量与数据类型</h4>
        <pre class="code"><code>{{ basicsSample }}</code></pre>
        <p class="note">
          Rhai 是动态类型。本应用关闭了浮点数、时间和模块特性：没有小数、日期时间类型，也不支持
          <code>import</code> / <code>module</code>；整数为 64 位。
        </p>
      </section>

      <section class="guide-section">
        <h4>条件、switch 与循环</h4>
        <pre class="code"><code>{{ flowSample }}</code></pre>
      </section>

      <section class="guide-section">
        <h4>数组、对象映射与字符串插值</h4>
        <pre class="code"><code>{{ collectionSample }}</code></pre>
      </section>

      <section class="guide-section">
        <h4>函数与字符串插值</h4>
        <p>
          用 <code>fn</code> 定义函数，最后一个表达式作为返回值；数组、字符串、BLOB 都支持
          <code>.len</code>、索引等常用操作。
        </p>
        <pre class="code"><code>{{ functionSample }}</code></pre>
      </section>

      <section class="guide-section">
        <h4>CommBridge 可用函数</h4>
        <table class="guide-table">
          <thead>
            <tr>
              <th>函数</th>
              <th>说明</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td><code>send(data)</code> / <code>send_to(id, data)</code></td>
              <td>发送 BLOB 到当前通道 / 指定连接</td>
            </tr>
            <tr>
              <td><code>send_hex("01 03")</code> / <code>send_hex_to(...)</code></td>
              <td>按 HEX 解析后发送；非法 HEX 会抛运行错误</td>
            </tr>
            <tr>
              <td><code>send_text("AT\r\n")</code> / <code>send_text_to(...)</code></td>
              <td>按 UTF-8 文本发送</td>
            </tr>
            <tr>
              <td><code>match_prefix(data, "01 03")</code></td>
              <td>判断 BLOB 是否以指定 HEX 开头（另有 <code>match_exact</code>、<code>contains_hex</code>）</td>
            </tr>
            <tr>
              <td><code>state_set</code> / <code>state_get</code> / <code>state_remove</code></td>
              <td>跨回调保存状态；<code>state_get</code> 未设置时返回 unit</td>
            </tr>
            <tr>
              <td><code>print("...")</code> / <code>log("...")</code> / <code>now_ms()</code></td>
              <td>界面通知 / 当前 Unix 毫秒时间戳</td>
            </tr>
          </tbody>
        </table>
        <p class="print-sample">
          常见写法：
        </p>
        <pre class="code"><code>{{ hookSample }}</code></pre>
      </section>

      <section class="guide-section">
        <h4>限制</h4>
        <ul class="limits">
          <li>源码最大 256 KiB；单次发送最大 64 KiB；发送频率上限 50 次/秒。</li>
          <li>每次回调最多 200,000 操作；RX 事件队列 256 条，满时只丢弃脚本事件。</li>
          <li>没有文件、网络或进程 API；脚本只应运行自己编写或审阅过的内容。</li>
        </ul>
      </section>

      <section class="guide-section">
        <h4>完整文档 / Wiki</h4>
        <p>
          Rhai 的完整语法以官方 The Rhai Book 为准；应用内不直接打开浏览器，点击“复制”后粘贴到浏览器即可。
        </p>
        <div class="link-list">
          <div v-for="link in links" :key="link.url" class="link-row">
            <div class="link-text">
              <span class="link-label">{{ link.label }}</span>
              <span class="link-url">{{ link.url }}</span>
            </div>
            <button type="button" class="ghost small has-icon" @click="copyLink(link.url)">
              <span class="icon icon-copy" aria-hidden="true" />
              复制
            </button>
          </div>
        </div>
        <p
          v-if="copyState !== 'idle'"
          class="copy-state"
          :class="{ 'is-failed': copyState === 'failed' }"
          role="status"
        >
          {{ copyMessage }}
        </p>
      </section>
    </div>
  </section>
</template>

<style scoped>
.guide {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
  min-height: 0;
}

.guide-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  min-height: 22px;
}

.guide-head h3 {
  margin: 0;
  font-size: var(--font-size-caption);
  font-weight: 600;
  letter-spacing: 0.02em;
}

.guide-head .muted {
  font-size: var(--font-size-small);
}

.guide-body {
  display: grid;
  flex: 1 1 auto;
  gap: var(--space-3);
  min-height: 0;
  padding-right: var(--space-1);
  overflow-y: auto;
  /* 语法示例需要可框选复制；界面其余文字仍沿用全局禁选。 */
  user-select: text;
  -webkit-user-select: text;
}

.guide-section h4 {
  margin: 0 0 var(--space-1);
  color: var(--color-text);
  font-size: var(--font-size-caption);
  font-weight: 600;
}

.guide-section p {
  margin: 0 0 var(--space-1);
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 1.6;
}

.guide-section code {
  padding: 0 3px;
  border-radius: 2px;
  background: var(--color-panel-alt);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
}

.code {
  margin: 0 0 var(--space-1);
  padding: var(--space-2);
  overflow-x: auto;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-panel-alt);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--font-size-small);
  line-height: 1.55;
}

.code code {
  padding: 0;
  background: transparent;
  font-size: inherit;
  white-space: pre;
}

.guide-table {
  width: 100%;
  margin-bottom: var(--space-1);
  border-collapse: collapse;
  font-size: var(--font-size-small);
}

.guide-table th,
.guide-table td {
  padding: 3px 6px;
  border-bottom: 1px solid var(--color-border);
  text-align: left;
  vertical-align: top;
}

.guide-table th {
  color: var(--color-text-muted);
  font-weight: 500;
}

.guide-table td {
  color: var(--color-text);
  line-height: 1.5;
}

.note {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 1.6;
}

.print-sample {
  margin: var(--space-1) 0 0;
}

.limits {
  margin: 0;
  padding-left: 18px;
  color: var(--color-text-muted);
  font-size: var(--font-size-small);
  line-height: 1.6;
}

.link-list {
  display: grid;
  gap: var(--space-1);
}

.link-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 5px var(--space-2);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-panel-alt);
}

.link-text {
  display: grid;
  flex: 1;
  gap: 1px;
  min-width: 0;
}

.link-label {
  color: var(--color-text);
  font-size: var(--font-size-small);
}

.link-url {
  overflow-wrap: anywhere;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-size-2xs);
  user-select: text;
  -webkit-user-select: text;
}

.copy-state {
  margin: var(--space-1) 0 0;
  color: var(--color-accent);
  font-size: var(--font-size-small);
  overflow-wrap: anywhere;
}

.copy-state.is-failed {
  color: var(--color-warning);
}
</style>
