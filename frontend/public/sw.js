const CACHE_NAME = 'ordexa-pwa-icons-v2';
const PUBLIC_ICON_PATHS = new Set([
  '/ordexa-icon-192.png',
  '/ordexa-icon-512.png',
  '/ordexa-icon-maskable-512.png',
]);

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) => cache.addAll(Array.from(PUBLIC_ICON_PATHS)))
      .catch(() => {})
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((key) => key !== CACHE_NAME).map((oldKey) => caches.delete(oldKey)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;

  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;

  // Regla de seguridad ORDEXA / JANTRAR: nunca interceptar ni cachear rutas de API ni módulos Vite de desarrollo
  if (
    url.pathname.startsWith('/api/') ||
    url.pathname === '/api' ||
    url.pathname === '/manifest.webmanifest' ||
    url.pathname.startsWith('/@') ||
    url.pathname.startsWith('/src/') ||
    url.pathname.startsWith('/node_modules/')
  ) {
    return;
  }

  if (PUBLIC_ICON_PATHS.has(url.pathname)) {
    event.respondWith(
      caches.match(req).then((cached) => cached || fetch(req))
    );
    return;
  }

  if (req.mode === 'navigate') {
    event.respondWith(fetch(req));
  }
});
