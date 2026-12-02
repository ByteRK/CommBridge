import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

// Vite 配置：Tauri devUrl 固定 1420，构建产物给 Tauri 作为前端资源。
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    target: 'es2021',
  },
});
