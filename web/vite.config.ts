import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { VitePWA } from 'vite-plugin-pwa';

export default defineConfig({
  plugins: [
    svelte(),
    VitePWA({
      registerType: 'autoUpdate',
      includeAssets: ['icon.svg', 'fonts/*.woff2'],
      manifest: {
        name: 'Cairn',
        short_name: 'Cairn',
        description: 'Take a note, find it later.',
        lang: 'en',
        start_url: '/',
        scope: '/',
        display: 'standalone',
        theme_color: '#1e2b30',
        background_color: '#e6e9e6',
        icons: [
          { src: 'pwa-192x192.png', sizes: '192x192', type: 'image/png' },
          { src: 'pwa-512x512.png', sizes: '512x512', type: 'image/png' },
          { src: 'maskable-icon-512x512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
        ],
        // Android: "Share" from any app → Cairn opens with the text/link filled in.
        share_target: {
          action: '/share',
          method: 'GET',
          params: { title: 'title', text: 'text', url: 'url' },
        },
        shortcuts: [
          { name: 'New note', url: '/#/new', icons: [{ src: 'pwa-192x192.png', sizes: '192x192' }] },
          { name: 'Study point', url: '/#/new?as=point', icons: [{ src: 'pwa-192x192.png', sizes: '192x192' }] },
        ],
      },
      workbox: {
        // Sends what was saved offline once there's a connection, even with Cairn closed.
        importScripts: ['/send-later.js'],
        // Precache the app shell and the editor, so both work offline from the
        // start; graph and code-highlighting chunks are cached the first time
        // they're used.
        globPatterns: ['index.html', 'assets/index-*.{js,css}', 'assets/Editor-*.{js,css}', 'assets/*.wasm', '*.{svg,png,ico}', 'fonts/*.woff2'],
        runtimeCaching: [
          {
            urlPattern: ({ url }) => url.pathname.startsWith('/assets/'),
            handler: 'CacheFirst',
            options: { cacheName: 'cairn-chunks', expiration: { maxEntries: 200 } },
          },
        ],
        navigateFallback: '/index.html',
        navigateFallbackDenylist: [/^\/api\//],
      },
    }),
  ],
  server: {
    // `npm run dev` talks to a local `cairn-hub` on port 8080.
    proxy: { '/api': 'http://127.0.0.1:8080' },
  },
  build: { target: 'es2022' },
});
