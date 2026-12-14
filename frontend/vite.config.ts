import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import tailwindcss from '@tailwindcss/vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [
    svelte(),
    tailwindcss(),
  ],
  build: {
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            {
              name: 'leaflet-vendor',
              test: /[\\/]node_modules[\\/]leaflet[\\/]/,
            },
          ],
        },
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: true,
        timeout: 300000,
        proxyTimeout: 300000,
      },
      '/manifest.webmanifest': {
        target: 'http://127.0.0.1:8080',
        changeOrigin: true,
        rewrite: () => '/api/branding/manifest.webmanifest',
      },
    },
  },
})
