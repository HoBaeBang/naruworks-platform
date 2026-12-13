import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    port: 5173,
    proxy: {
      '/api': {
        ws: true,
        target: 'http://127.0.0.1:8080',
        changeOrigin: false,
      },
      '/oidc': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: false,
      },
      '/livez': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: false,
      },
      '/readyz': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: false,
      },
    },
  },
});
