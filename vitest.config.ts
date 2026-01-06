import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: { include: ['tests/engine/**/*.test.ts', 'tests/cli/**/*.test.ts'], testTimeout: 60_000 },
});
