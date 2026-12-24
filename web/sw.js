// Music's service worker: playlists marked "Available offline" play without a connection.
// The page fills the MEDIA cache with those songs and covers (see Offline in app.js); this answers
// /stream/<id> from it, ranges included, so seeking works offline too. The page itself (index,
// script, style) and the last full library list are kept from the last visit, used only when the
// network fails. Everything else goes to the network untouched.
'use strict';
const SHELL = 'music-shell-v1';
const MEDIA = 'music-offline';
const SHELL_PATHS = new Set(['/', '/app.js', '/core.js', '/tv.js', '/sphere-ui.css', '/style.css', '/manifest.json', '/icon.svg', '/icon-192.png', '/api/state']);

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil((async () => {
  for (const k of await caches.keys()) if (k !== SHELL && k !== MEDIA) await caches.delete(k);
  await self.clients.claim();
  // The page that brought this worker was loaded past the old one, which didn't know today's files: fetch the ones it
  // didn't keep, or the page wouldn't open offline until its next visit.
  const cache = await caches.open(SHELL);
  await Promise.all([...SHELL_PATHS].filter((p) => /\.(js|css)$/.test(p)).map(async (p) => {
    try {
      if (await cache.match(p)) return;
      const res = await fetch(p);
      if (res.ok && res.type === 'basic' && !res.redirected) await cache.put(p, res);
    } catch { /* next visit */ }
  }));
})()));

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  const p = url.pathname;
  if (p.startsWith('/stream/')) e.respondWith(media(req));
  else if (p.startsWith('/cover/')) e.respondWith(offlineFirst(req));
  // only the full library list: a partial one (?since=) is no use offline
  else if (req.mode === 'navigate' || (SHELL_PATHS.has(p) && !(p === '/api/state' && url.search))) e.respondWith(networkFirst(req, url));
});

// The key a shell file is kept under: one copy per path (the newest build's), the page as '/'.
const shellKey = (req, url) => (req.mode === 'navigate' ? '/' : url.pathname);

async function networkFirst(req, url) {
  const cache = await caches.open(SHELL);
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), 10000);
  try {
    const res = await fetch(req, req.mode === 'navigate' ? undefined : { signal: ctl.signal });
    // only real answers are kept: never a sign-in redirect or an error page
    if (res.ok && res.type === 'basic') await cache.put(shellKey(req, url), res.clone());
    return res;
  } catch (err) {
    const hit = await cache.match(shellKey(req, url));
    if (hit) return hit;
    throw err;
  } finally {
    clearTimeout(timer);
  }
}

async function offlineFirst(req) {
  const hit = await (await caches.open(MEDIA)).match(req.url, { ignoreVary: true });
  return hit || fetch(req);
}

// A stored song, as the server would send it: the whole file, or the byte range asked for.
async function media(req) {
  const hit = await (await caches.open(MEDIA)).match(req.url, { ignoreVary: true });
  if (!hit) return fetch(req);
  const blob = await hit.blob();
  const type = hit.headers.get('content-type') || 'application/octet-stream';
  const size = blob.size;
  const m = /^bytes=(\d*)-(\d*)$/.exec(req.headers.get('range') || '');
  if (!m || (m[1] === '' && m[2] === '')) {
    return new Response(blob, { status: 200, headers: { 'content-type': type, 'content-length': String(size), 'accept-ranges': 'bytes' } });
  }
  let start, end;
  if (m[1] === '') { start = Math.max(0, size - Number(m[2])); end = size - 1; }   // the last N bytes
  else { start = Number(m[1]); end = m[2] === '' ? size - 1 : Math.min(Number(m[2]), size - 1); }
  if (start >= size || start > end) return new Response(null, { status: 416, headers: { 'content-range': `bytes */${size}` } });
  return new Response(blob.slice(start, end + 1, type), { status: 206, headers: {
    'content-type': type, 'content-length': String(end - start + 1), 'content-range': `bytes ${start}-${end}/${size}`, 'accept-ranges': 'bytes' } });
}
