// 前端常量：高频刷新间隔、配置持久化防抖、界面版本号等。

/** 阶段 2 UI 版本号（与发布版本保持一致）。 */
export const APP_VERSION = '0.2.0';

/** 接收缓冲批量刷新间隔；高频数据不进入 Vue 深层响应式。 */
export const FLUSH_INTERVAL_MS = 30;

/** 配置面板改动后的持久化防抖，避免每次输入都写盘。 */
export const CONFIG_PERSIST_DEBOUNCE_MS = 800;

/** 阶段 2 发送历史仅内存；阶段 4 改为固定项持久化 + 非固定项内存。 */
export const MAX_SEND_HISTORY_ITEMS = 500;
