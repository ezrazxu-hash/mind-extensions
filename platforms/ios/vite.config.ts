import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import path from 'node:path'

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      '@shared-ui': path.resolve(__dirname, '../../ui'),
      '@shared-icons': path.resolve(__dirname, '../../icons'),
      '@tauri-apps/api': path.resolve(__dirname, 'node_modules/@tauri-apps/api'),
      'markdown-it': path.resolve(__dirname, 'node_modules/markdown-it'),
    },
  },
  server: {
    port: 5175,
    strictPort: true,
    fs: {
      allow: [path.resolve(__dirname, '../..')],
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
})
