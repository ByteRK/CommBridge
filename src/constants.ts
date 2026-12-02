// 前端常量：高频刷新间隔、配置持久化防抖、界面版本号等。

/** 阶段 4 UI 版本号（与发布版本保持一致）。 */
export const APP_VERSION = '0.4.0';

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
