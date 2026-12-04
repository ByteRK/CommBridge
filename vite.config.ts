import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

// Vite 配置：Tauri devUrl 固定 1420，构建产物给 Tauri 作为前端资源。
// 编辑器依赖拆成独立 vendor chunk：主包保持小体积，也避免单个 chunk 过大。
const editorDependencies =
  /[\\/]node_modules[\\/](?:@codemirror[\\/]|@lezer[\\/]|style-mod|crelt|@marijn[\\/])/;

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    target: 'es2021',
    rollupOptions: {
      output: {
        manualChunks(id: string) {
          return editorDependencies.test(id) ? 'editor' : undefined;
        },
      },
    },
  },
});
