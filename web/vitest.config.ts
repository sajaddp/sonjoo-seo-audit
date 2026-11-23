import { defineConfig } from 'vitest/config';
import { fileURLToPath } from 'node:url';
export default defineConfig({ resolve: { alias: { '@core': fileURLToPath(new URL('./src', import.meta.url)) } }, test: { include: ['ui/**/*.test.ts'] } });
