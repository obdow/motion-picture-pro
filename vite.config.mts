import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
export default defineConfig({
  base: './',
  plugins: [react()],
  worker: { format: 'es' },
  build: { target: 'chrome140', outDir: 'dist', chunkSizeWarningLimit: 4000, assetsInlineLimit: 0 },
});
