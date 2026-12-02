# Parser 管道与新增协议解析器

> 阶段 6 交付：可插拔 Parser 管道 + 示例 STX/ETX 帧解析器。
> 结论：**新增解析器只改后端 `parser/` 注册表，不改传输层、Manager 路由逻辑与 UI 组件。**

## 1. 数据流

```text
transport I/O task
  -> TransportEvent::Data（原始字节 chunk）
  -> Manager.handle_rx
       -> Session.ring（保留原始 chunk，供缓冲区丢弃与重放）
       -> Parser.feed(chunk) -> Frame[]（可跨 chunk 缓存半帧）
       -> Formatter（ASCII / UTF-8 / HEX + 偏移开关）
       -> IPC Entry 帧 -> UI 接收窗口
       -> LogWriter（同一份 payload 文本 + 日志前缀）
```

- `Parser` 只影响显示与日志；串口转发仍然直接透传原始字节，不经过 Parser。
- 缓冲上限/丢弃最旧仍按原始 chunk 计算；重放时（切换格式/解析器、IPC 重连）会用当前 Parser 重新解析保留的原始 chunk，并重新分配显示 seq，保证丢段提示仍正确。
- Parser 切换或缓冲区丢段时 Parser 会 `reset()`，不会向自定义 Parser 注入半帧。

## 2. 接口

`src-tauri/src/parser/mod.rs`：

```rust
pub struct ChunkView<'a> {
    pub connection_id: u32,
    pub received_at_ms: u64,
    pub start_offset: u64,
    pub payload: &'a [u8],
}

pub struct Frame {
    pub offset: u64,      // 相对本次 chunk 起点
    pub payload: Bytes,
}

pub trait Parser: Send {
    fn name(&self) -> &'static str;   // 稳定 id，用于配置/IPC
    fn label(&self) -> &'static str;  // UI 选择器文案
    fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>);
    fn reset(&mut self);
}
```

## 3. 已注册解析器

| name | 说明 |
| --- | --- |
| `passThrough` | 默认透传：每个 chunk 产出一个 frame（与阶段 5 行为一致） |
| `frameDelimiterExample` | 示例：STX(0x02) … ETX(0x03) 帧，跨 chunk 缓存半帧，最大缓冲 1 MiB 后强制 flush |

新增解析器后无需修改 UI：解析器列表通过 `list_parsers` 命令动态获取，工具栏选择器自动出现。

## 4. 新增一个协议解析器（步骤）

以新增 Modbus RTU 帧解析为例：

1. 在 `src-tauri/src/parser/` 下新增 `modbus_rtu.rs`：
   ```rust
   use bytes::Bytes;
   use super::{ChunkView, Frame, Parser};

   pub struct ModbusRtuParser { buffer: Vec<u8> }

   impl Parser for ModbusRtuParser {
       fn name(&self) -> &'static str { "modbusRtu" }
       fn label(&self) -> &'static str { "Modbus RTU" }
       fn feed(&mut self, chunk: ChunkView<'_>, frames: &mut Vec<Frame>) {
           self.buffer.extend_from_slice(chunk.payload);
           // 按功能码/长度字段切帧；不够一帧就返回，等下一次 feed。
           // 完整帧：frames.push(Frame { offset: 0, payload: Bytes::copy_from_slice(..) });
       }
       fn reset(&mut self) { self.buffer.clear(); }
   }
   ```
   要点：
   - 跨 chunk 状态放 Parser 自身，并遵守 `MAX_PARSER_BUFFER_BYTES` 上限；
   - 未成帧数据不要 emit；`reset()` 必须丢弃半帧；
   - `offset` 表示 frame 在当前 chunk 内的相对位置（跨 chunk 帧可用 0，display 偏移为近似值）。
2. 在 `parser/mod.rs`：
   - `pub const MODBUS_RTU: &str = "modbusRtu";`
   - `pub mod modbus_rtu;` 与 `pub use modbus_rtu::ModbusRtuParser;`
   - `build_parser` 增加分支；
   - 把名字加入 `available_parsers()` 的候选列表（`[PASS_THROUGH, FRAME_DELIMITER_EXAMPLE, MODBUS_RTU]`）。
3. 补单元测试（参考 `frame_delimiter.rs`：单帧、跨 chunk、多帧、半帧保留、reset、超限 flush）。
4. 运行：
   ```powershell
   cargo test --manifest-path src-tauri/Cargo.toml
   npm run build
   ```
   启动应用后工具栏“解析器”下拉即出现新项；切换后接收窗口会按新 Parser 重放当前缓冲。

**不需要改动**：`transport/*`、`channel/manager/*`（解析调用点已通用）、`ipc/data_frame.rs`、任何 Vue 组件与 IPC 契约。

## 5. 验收对应

- 示例解析器 `frameDelimiterExample` 可在 UI 选择，STX/ETX 帧在跨 TCP/USB chunk 时能正确拼帧显示。
- 自动化测试覆盖：Parser trait/注册表、STX/ETX 单帧/跨 chunk/多帧/半帧保留/reset、以及 Session 管线（Parser -> Formatter 跨 chunk 输出）。
- 说明文档即本文件；传输层与 UI 未因新增解析器而改动。
