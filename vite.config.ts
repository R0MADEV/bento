import { defineConfig } from 'vite'
import { coverageConfigDefaults } from 'vitest/config'

export default defineConfig({
  build: {
    target: 'esnext',
    minify: 'esbuild',
  },
  server: {
    host: '0.0.0.0',
    port: 5280,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/target/**'],
    },
  },
  test: {
    include: ['tests/**/*.test.ts'],
    setupFiles: ['tests/setup.ts'],
    coverage: {
      provider: 'v8',
      reporter: ['text', 'json-summary'],
      reportsDirectory: 'coverage',
      include: ['src/core/**/*.ts'],
      // `all: true` walks the project to list what no test touches, and it
      // went into target/: 80 GB of cargo artifacts as soon as you have
      // built the Rust side. It blew up with a 6 GB heap. CI did not show it
      // because target/ is empty there.
      exclude: [...coverageConfigDefaults.exclude, '**/target/**'],
      thresholds: { lines: 85, functions: 80, statements: 85, branches: 75 },
    },
  },
})
