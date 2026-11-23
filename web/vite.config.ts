import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath } from 'node:url';
import { resolve, dirname } from 'node:path';
const root = dirname(fileURLToPath(import.meta.url));
export default defineConfig({
  root: resolve(root, 'ui'),
  plugins: [react(), tailwindcss()],
  resolve: { alias: { '@core': resolve(root, 'src'), '@renderer': resolve(root, 'ui') } },
  build: { outDir: resolve(root, 'dist'), emptyOutDir: true, sourcemap: false },
});
