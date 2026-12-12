import { defineConfig } from '@playwright/test';

const baseURL = 'http://127.0.0.1:5292';
export default defineConfig({
  testDir: 'tests',
  outputDir: 'node_modules/.cache/playwright',
  use: { baseURL, locale: 'ko-KR', colorScheme: 'light', browserName: 'chromium' },
  webServer: { command: 'npm run dev -- --host 127.0.0.1 --port 5292 --strictPort', url: baseURL },
});
