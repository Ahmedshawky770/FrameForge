import { defineConfig } from 'vite'

export default defineConfig({
  root: '.',
  css: {
    postcss: { plugins: [] },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
  server: {
    port: 5173,
    hmr: true,
    watch: {
      usePolling: true,
      interval: 1000,
    },
  },
})
