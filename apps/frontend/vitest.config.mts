import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  // `tsconfig.json` keeps JSX for Next; tests that load editor code need it compiled.
  oxc: { jsx: { runtime: 'automatic' } },
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  test: {
    // jsdom gives the browser APIs the helpers and the headless editor touch; nothing renders here.
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
  },
});
