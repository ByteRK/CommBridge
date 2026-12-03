// 前端常量：高频刷新间隔、配置持久化防抖、布局与字号等。

/** UI 版本号（与 package.json / Cargo.toml / tauri.conf.json 保持一致）。 */
export const APP_VERSION = '0.9.2';

/** 默认接收显示解析器名称（与后端 parser registry 保持一致）。 */
export const DEFAULT_PARSER_NAME = 'passThrough';

/** 接收缓冲批量刷新间隔；高频数据不进入 Vue 深层响应式。 */
export const FLUSH_INTERVAL_MS = 30;

/** 配置面板改动后的持久化防抖，避免每次输入都写盘。 */
export const CONFIG_PERSIST_DEBOUNCE_MS = 800;

/** 日志时间戳格式输入的防抖：避免每次按键都调用 setLogOptions。 */
export const LOG_OPTIONS_DEBOUNCE_MS = 600;

/** 日志默认时间戳格式（含年月日）。 */
export const LOG_TIMESTAMP_FORMAT_DEFAULT = '%Y-%m-%d %H:%M:%S%.3f';
/** 旧版本默认格式；加载旧配置时平滑迁移到新默认值。 */
export const LOG_TIMESTAMP_FORMAT_LEGACY = '%H:%M:%S%.3f';

/** 接收缓冲上限（MiB），对应后端 256 KiB–64 MiB。 */
export const BUFFER_LIMIT_MIB_MIN = 0.25;
export const BUFFER_LIMIT_MIB_MAX = 64;
export const BUFFER_LIMIT_MIB_STEP = 0.25;
export const MIB_BYTES = 1024 * 1024;

/** 三栏默认宽度 [左栏, 右栏]（px），双击拖拽手柄恢复该值。 */
export const DEFAULT_COLUMN_WIDTHS: readonly [number, number] = [264, 288];
export const LEFT_COLUMN_MIN_PX = 220;
export const LEFT_COLUMN_MAX_PX = 420;
export const RIGHT_COLUMN_MIN_PX = 240;
export const RIGHT_COLUMN_MAX_PX = 460;
/** 拖拽手柄的键盘步进。 */
export const COLUMN_WIDTH_STEP_PX = 8;
/** 窗口内宽低于该值时右栏折叠为抽屉。 */
export const COMPACT_BREAKPOINT_PX = 1024;

/** 常用串口波特率下拉建议（仍允许手动输入任意值）。 */
export const SERIAL_BAUD_PRESETS: readonly number[] = [
  1200, 2400, 4800, 9600, 14400, 19200, 38400, 57600, 115200, 230400, 460800,
  921600,
];

/** 数据区字号可选值与范围。 */
export const FONT_SIZE_OPTIONS: readonly number[] = [12, 13, 14, 15, 16];
export const FONT_SIZE_MIN_PX = 12;
export const FONT_SIZE_MAX_PX = 16;
export const DEFAULT_FONT_SIZE_PX = 13;
