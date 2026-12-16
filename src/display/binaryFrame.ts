// 解析 Rust 侧 36 字节头 + UTF-8 payload 的原始 Channel 帧。

export const DATA_FRAME_HEADER_BYTES = 36;
const MAGIC = [0x43, 0x42, 0x52, 0x49]; // "CBRI"
const FRAME_VERSION = 1;

export const FRAME_KIND_ENTRY = 1;
export const FRAME_KIND_DROP = 2;
export const FRAME_KIND_RESET = 3;
export const FRAME_KIND_REPLAY_DONE = 4;

/**
 * Entry 帧标志位（帧头 10..12 字节）。
 * 转发服务端（源为串口或 TCP 客户端）的 RX 是每客户端互斥开关：未开启 RX
 * 的设备数据只显示、不写主通道，后端用这两个标志告诉前端该块数据的真实去向。
 */
export const FRAME_FLAG_RX_FORWARDED = 1 << 0;
export const FRAME_FLAG_RX_FORWARD_SERVER = 1 << 1;

export type FrameKind =
  | typeof FRAME_KIND_ENTRY
  | typeof FRAME_KIND_DROP
  | typeof FRAME_KIND_RESET
  | typeof FRAME_KIND_REPLAY_DONE;

export interface DecodedFrame {
  kind: FrameKind;
  roleIndex: number;
  directionIndex: number;
  /** `FRAME_FLAG_*` 位；无标注的帧为 0。 */
  flags: number;
  seq: number;
  receivedAtMs: number;
  connectionId: number;
  text: string;
}

function readMagic(view: DataView): boolean {
  return MAGIC.every((byte, index) => view.getUint8(index) === byte);
}

function readUint64(view: DataView, offset: number): number {
  const value = view.getBigUint64(offset, true);
  if (value > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw new Error('帧序号超出 JavaScript 安全整数范围');
  }
  return Number(value);
}

/** 解码一帧；格式不合法时抛出 Error，由调用方转成行内提示。 */
export function decodeDataFrame(buffer: ArrayBuffer): DecodedFrame {
  if (buffer.byteLength < DATA_FRAME_HEADER_BYTES) {
    throw new Error('数据帧长度不足');
  }
  const view = new DataView(buffer);
  if (!readMagic(view)) {
    throw new Error('数据帧 magic 不匹配');
  }
  const version = view.getUint16(4, true);
  if (version !== FRAME_VERSION) {
    throw new Error(`不支持的数据帧版本: ${version}`);
  }
  const kind = view.getUint16(6, true) as FrameKind;
  const payloadLength = view.getUint32(32, true);
  if (buffer.byteLength < DATA_FRAME_HEADER_BYTES + payloadLength) {
    throw new Error('数据帧 payload 长度不足');
  }
  const payload = new Uint8Array(buffer, DATA_FRAME_HEADER_BYTES, payloadLength);
  return {
    kind,
    roleIndex: view.getUint8(8),
    directionIndex: view.getUint8(9),
    flags: view.getUint16(10, true),
    seq: readUint64(view, 12),
    receivedAtMs: readUint64(view, 20),
    connectionId: view.getUint32(28, true),
    text: new TextDecoder().decode(payload),
  };
}
