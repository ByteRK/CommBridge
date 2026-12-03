// 前端常量：高频刷新间隔、配置持久化防抖、布局与字号等。

/** 阶段 6+ UI 版本号（与发布版本保持一致）。 */
export const APP_VERSION = '0.7.0';

/** 默认接收显示解析器名称（与后端 parser registry 保持一致）。 */
export const DEFAULT_PARSER_NAME = 'passThrough';

/** 接收缓冲批量刷新间隔；高频数据不进入 Vue 深层响应式。 */
export const FLUSH_INTERVAL_MS = 30;

/** 配置面板改动后的持久化防抖，避免每次输入都写盘。 */
export const CONFIG_PERSIST_DEBOUNCE_MS = 800;

/** 日志时间戳格式输入的防抖：避免每次按键都调用 setLogOptions。 */
export const LOG_OPTIONS_DEBOUNCE_MS = 600;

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

/** 数据区字号可选值与范围。 */
export const FONT_SIZE_OPTIONS: readonly number[] = [12, 13, 14, 15, 16];
export const FONT_SIZE_MIN_PX = 12;
export const FONT_SIZE_MAX_PX = 16;
export const DEFAULT_FONT_SIZE_PX = 13;
