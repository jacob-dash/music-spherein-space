// Music: the player. One page, hash routes, no framework, no external requests except cover
// thumbnails in search results and YouTube's embedded player (only while a song that isn't in the
// library yet plays). Library audio comes from /stream/<id> exactly as stored.
'use strict';
const TV = window.TV || { on: false };
const $ = (id) => document.getElementById(id);
// Two <audio> elements: `audio` plays, the other loads the next song ahead of time (see NEXT), and
// they swap when that song starts, so there is next to no gap between songs.
let audio = $('audio');
const AUDIOS = [$('audio'), $('audio2')];

// ------------------------------------------------------------------ icons ----
const ICONS = {
  home: '<path d="M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
  library: '<path d="M4 4v16M9 4v16M14 4l6 16"/>',
  heart: '<path d="M12 20s-7.5-4.6-9.2-9.3C1.7 7.5 3.8 4.5 7 4.5c2 0 3.6 1.1 5 3 1.4-1.9 3-3 5-3 3.2 0 5.3 3 4.2 6.2C19.5 15.4 12 20 12 20z"/>',
  heartFill: '<path fill="currentColor" d="M12 20s-7.5-4.6-9.2-9.3C1.7 7.5 3.8 4.5 7 4.5c2 0 3.6 1.1 5 3 1.4-1.9 3-3 5-3 3.2 0 5.3 3 4.2 6.2C19.5 15.4 12 20 12 20z"/>',
  download: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14"/>',
  downloadCircle: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5v8M8.5 12l3.5 3.5 3.5-3.5"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  checkCircle: '<circle cx="12" cy="12" r="9" fill="currentColor" stroke="none"/><path d="m8 12.3 2.7 2.7L16 9.7" stroke="#1b1a18"/>',
  play: '<path fill="currentColor" stroke="none" d="M7 4.5v15a1 1 0 0 0 1.5.86l12.4-7.5a1 1 0 0 0 0-1.72L8.5 3.64A1 1 0 0 0 7 4.5z"/>',
  pause: '<rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/>',
  next: '<path fill="currentColor" stroke="none" d="M5 5.2v13.6a.8.8 0 0 0 1.24.67L16 13v5.5a1 1 0 0 0 2 0v-13a1 1 0 0 0-2 0V11L6.24 4.53A.8.8 0 0 0 5 5.2z"/>',
  prev: '<path fill="currentColor" stroke="none" d="M19 5.2v13.6a.8.8 0 0 1-1.24.67L8 13v5.5a1 1 0 0 1-2 0v-13a1 1 0 0 1 2 0V11l9.76-6.47A.8.8 0 0 1 19 5.2z"/>',
  shuffle: '<path d="M16 4h4v4M4 20 20 4M20 16v4h-4M15 15l5 5M4 4l5 5"/>',
  repeat: '<path d="M17 2l3 3-3 3"/><path d="M4 11V9a4 4 0 0 1 4-4h12M7 22l-3-3 3-3"/><path d="M20 13v2a4 4 0 0 1-4 4H4"/>',
  repeat1: '<path d="M17 2l3 3-3 3"/><path d="M4 11V9a4 4 0 0 1 4-4h12M7 22l-3-3 3-3"/><path d="M20 13v2a4 4 0 0 1-4 4H4"/><path d="M11 10h1.5v5"/>',
  more: '<circle cx="5" cy="12" r="1.6" fill="currentColor"/><circle cx="12" cy="12" r="1.6" fill="currentColor"/><circle cx="19" cy="12" r="1.6" fill="currentColor"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  queue: '<path d="M4 6h12M4 12h12M4 18h8M18 15v6l4-3z"/>',
  volume: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12"/>',
  volumeLow: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16.5 8.5a5 5 0 0 1 0 7"/>',
  mute: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="m17 9 5 6M22 9l-5 6"/>',
  trash: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  close: '<path d="M6 6l12 12M18 6 6 18"/>',
  down: '<path d="m6 9 6 6 6-6"/>',
  upload: '<path d="M12 20V9M7 14l5-5 5 5M5 4h14"/>',
  music: '<path d="M9 18V5l11-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  album: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>',
  edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
  list: '<path d="M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01"/>',
  playNext: '<path d="M4 6h10M4 12h10M4 18h6M16 14l5 3-5 3z"/>',
  link: '<path d="M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1"/><path d="M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1"/>',
  spinner: '<path d="M12 3a9 9 0 1 0 9 9"/>',
  retry: '<path d="M20 12a8 8 0 1 1-2.34-5.66M20 4v4h-4"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>',
  radio: '<circle cx="12" cy="12" r="2"/><path d="M8.5 15.5a5 5 0 0 1 0-7M15.5 8.5a5 5 0 0 1 0 7M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  folder: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  history: '<path d="M3.5 12a8.5 8.5 0 1 0 2.5-6L3.5 8.5M3.5 4v4.5H8M12 7.5V12l3 2"/>',
};
function icon(name, cls) {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('fill', 'none'); s.setAttribute('stroke', 'currentColor');
  s.setAttribute('stroke-width', '2'); s.setAttribute('stroke-linecap', 'round'); s.setAttribute('stroke-linejoin', 'round');
  s.setAttribute('aria-hidden', 'true');
  if (cls) s.setAttribute('class', cls);
  s.innerHTML = ICONS[name] || '';
  return s;
}
function el(tag, attrs = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === 'text') n.textContent = v;
    else if (k === 'class') n.className = v;
    else if (k === 'style') for (const [p, val] of Object.entries(v)) n.style.setProperty(p, val);
    else if (k.startsWith('on')) n.addEventListener(k.slice(2), v);
    else if (k === 'value') n.value = v;
    else n.setAttribute(k, v === true ? '' : v);
  }
  // tv.js would do this once it looks around, too late for something drawn again that is to take the focus back
  if (TV.on && attrs && attrs['data-tv-focus']) n.tabIndex = 0;
  n.append(...kids.flat(Infinity).filter((k) => k != null && k !== false));
  return n;
}
const iconBtn = (name, label, onclick, cls = '') =>
  el('button', { type: 'button', class: `icon-btn ${cls}`, title: label, 'aria-label': label, onclick: (e) => { e.stopPropagation(); onclick(e); } }, icon(name));
const setIcon = (btn, name) => { btn.replaceChildren(icon(name)); };
// Where an element sits inside a box that is about to be drawn again: gives a function that finds the element drawn in
// its place. Without it a keyboard or a remote would lose its place whenever a song starts.
function placeOf(node, box) {
  if (!node || node === box || !box.contains(node)) return null;
  const path = [];
  for (let n = node; n !== box; n = n.parentElement) path.unshift([...n.parentElement.children].indexOf(n));
  return () => { const n = path.reduce((x, i) => x?.children[i], box); return n?.tagName === node.tagName ? n : null; };
}
function redraw(box, ...nodes) {
  const back = placeOf(document.activeElement, box);
  box.replaceChildren(...nodes);
  back?.()?.focus({ preventScroll: true });
}

// ---------------------------------------------------------------- helpers ----
const dur = (s) => {
  if (!s && s !== 0) return '';
  s = Math.max(0, Math.round(s));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = String(s % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${x}` : `${m}:${x}`;
};
const longDur = (s) => {
  const h = Math.floor(s / 3600), m = Math.round((s % 3600) / 60);
  return h ? `${h} h ${m} min` : `${m} min`;
};
const bytes = (n) => {
  const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i && n < 100 ? 1 : 0)} ${u[i]}`;
};
const ago = (t) => {
  if (!t) return '';
  const s = Date.now() / 1000 - t;
  if (s < 3600) return `${Math.max(1, Math.round(s / 60))} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  if (s < 86400 * 30) return `${Math.round(s / 86400)} days ago`;
  return new Date(t * 1000).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
};
const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
const norm = (s) => (s || '').toLowerCase().normalize('NFKD').replace(/[̀-ͯ]/g, '');
const store = {
  get(k, d) { try { const v = localStorage.getItem('music.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem('music.' + k, JSON.stringify(v)); } catch { /* private mode */ } },
};
const quality = (t) => {
  if (!t) return '';
  const c = (t.codec || '').toUpperCase();
  const lossless = ['FLAC', 'ALAC', 'PCM_S16LE', 'PCM_S24LE', 'WAVPACK', 'APE'].includes(c);
  const sr = t.sample_rate ? `${+(t.sample_rate / 1000).toFixed(1)} kHz` : '';
  return lossless ? `${c === 'PCM_S16LE' || c === 'PCM_S24LE' ? 'WAV' : c} ${sr}`.trim() : `${c} ${t.bitrate ? Math.round(t.bitrate / 1000) + 'k' : ''}`.trim();
};

// This browser, and this tab of it: two tabs are two players, so each is a device of its own to the shared queue.
const uuid = () => crypto.randomUUID?.() || [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('');
const Device = (() => {
  let browser = store.get('device', null), tab = null;
  if (!browser) store.set('device', browser = uuid());
  // The tab's id outlives a reload, but is only in sessionStorage while no page runs: a duplicated tab copies that
  // storage, and would be the same device.
  const lift = () => { try { tab = sessionStorage.getItem('music.tab') || tab; sessionStorage.removeItem('music.tab'); } catch { /* private mode */ } };
  lift();
  tab ||= uuid().slice(0, 8);
  addEventListener('pagehide', () => { try { sessionStorage.setItem('music.tab', tab); } catch { /* */ } });
  addEventListener('pageshow', (e) => { if (e.persisted) lift(); });
  const ua = navigator.userAgent;
  const has = (list) => (list.find(([re]) => re.test(ua)) || [null, null])[1];
  const app = has([[/Edg/, 'Edge'], [/OPR/, 'Opera'], [/Firefox/, 'Firefox'], [/Chrome/, 'Chrome'], [/Safari/, 'Safari']]) || 'Browser';
  const name = TV.on ? 'TV' : has([[/iPhone/, 'iPhone'], [/iPad/, 'iPad'], [/Android.*Mobile/, 'Android phone'], [/Android/, 'Android tablet']])
    // an iPad says it is a Mac, but no Mac has a touch screen
    || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1 ? 'iPad' : `${app} on ${has([[/Windows/, 'Windows'], [/Mac/, 'Mac'], [/CrOS/, 'ChromeOS'], [/Linux/, 'Linux']]) || 'a computer'}`);
  // where a page in a pocket may not stream from YouTube
  const pocket = !TV.on && /^(iPhone|iPad|Android)/.test(name);
  return { pocket, browser, id: `${browser}.${tab}`, name };
})();

function toast(msg) {
  const t = $('toast'); t.textContent = msg; t.classList.add('show');
  clearTimeout(toast.t); toast.t = setTimeout(() => t.classList.remove('show'), 2600);
}
async function api(path, opts = {}) {
  const init = { method: opts.method || (opts.body ? 'POST' : 'GET'), headers: {} };
  if (opts.body) { init.headers['content-type'] = 'application/json'; init.body = JSON.stringify(opts.body); }
  const r = await fetch(path, init);
  if (r.status === 401) { location.href = 'https://auth.spherein.space/?next=' + encodeURIComponent(location.href); throw new Error('signed out'); }
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}

// ------------------------------------------------------------------ state ----
const S = {
  tracks: new Map(), order: [], playlists: [], activeJobs: 0, libBytes: 0, loaded: false,
  jobs: [], search: { q: '', type: 'songs', songs: null, albums: null, loading: false, error: null },
  target: store.get('target', ''), normalize: store.get('normalize', true),
};
// The library. After the first load only what changed is fetched (?since=<rev>): the server sends
// tracks added or changed since, and the ids of tracks deleted since. Guests always get it all.
async function loadState(full = false) {
  const j = await api(!full && S.rev && !S.guest ? `/api/state?since=${S.rev}` : '/api/state');
  if (j.partial) {
    for (const id of j.deleted || []) S.tracks.delete(id);
    for (const t of j.tracks) S.tracks.set(t.id, t);
  } else S.tracks = new Map(j.tracks.map((t) => [t.id, t]));
  S.rev = j.rev;
  S.order = [...S.tracks.values()].sort((a, b) => b.added_at - a.added_at || b.id - a.id).map((t) => t.id);
  S.playlists = j.playlists;
  S.activeJobs = j.active_jobs;
  S.libBytes = j.library_bytes;
  S.libraryPath = j.library_path;
  // A guest link may listen and like songs; everything that changes the library is hidden
  // (the server refuses it anyway).
  S.guest = !!j.guest;
  document.body.classList.toggle('guest', S.guest);
  S.bySource = new Map([...S.tracks.values()].filter((t) => t.source_id).map((t) => [t.source_id, t.id]));
  S.loaded = true;
  if (S.target && !S.playlists.some((p) => String(p.id) === String(S.target))) S.target = '';
  drawSidebar();
  drawBadge();
  Q.relink();
  drawNowPlaying();
}
// Songs played from search before they're in the library: id "yt:<video id>", streamed from
// YouTube while they download (see YTP), swapped for the library track once it lands.
const previews = new Map();
const T = (id) => S.tracks.get(id) || previews.get(id);
function previewOf(s, opts = {}) {
  if (s.track_id) return s.track_id;
  const id = `yt:${s.video_id}`;
  if (S.bySource?.has(id)) return S.bySource.get(id);
  if (!previews.has(id)) {
    // radio songs only stream: they download when asked to (the button in the player bar)
    previews.set(id, { id, preview: true, video_id: s.video_id, title: s.title, artist: s.artist || '', album: s.album || opts.album || '',
      art: s.cover || opts.cover || null, duration: s.duration || 0, liked: false, radio: !!opts.radio });
  }
  return id;
}
// What makes two of them the same song: one streamed and one in the library, a "feat." or not.
function songName(id) {
  const t = T(id);
  return t ? `${norm(t.artist.split(', ')[0])}\u0001${norm(t.title.replace(/\s*[([](feat|ft\.|with )[^)\]]*[)\]]/i, ''))}` : String(id);
}
const albumKey = (t) => `${t.album_artist || t.artist}\u0001${t.album}`;
function albums() {
  const m = new Map();
  for (const id of S.order) {
    const t = T(id);
    if (!t.album) continue;
    const k = albumKey(t);
    if (!m.has(k)) m.set(k, { key: k, title: t.album, artist: t.album_artist || t.artist, year: t.year, cover: null, tracks: [], added: t.added_at });
    const a = m.get(k);
    a.tracks.push(t);
    if (!a.cover && t.cover) a.cover = t.id;
    if (!a.year && t.year) a.year = t.year;
  }
  for (const a of m.values()) a.tracks.sort((x, y) => (x.track_no ?? 999) - (y.track_no ?? 999) || x.title.localeCompare(y.title));
  return [...m.values()];
}
function artists() {
  const m = new Map();
  for (const id of S.order) {
    const t = T(id);
    for (const name of new Set([t.album_artist || t.artist, ...(t.artist || '').split(', ')].filter(Boolean))) {
      if (!m.has(name)) m.set(name, { name, tracks: [], cover: null });
      const a = m.get(name);
      a.tracks.push(t);
      if (!a.cover && t.cover) a.cover = t.id;
    }
  }
  return [...m.values()].sort((a, b) => a.name.localeCompare(b.name));
}

// ----------------------------------------------------------------- covers ----
function cover(t, cls = '') {
  if (t?.preview) return remoteCover(t.art, cls);
  const id = typeof t === 'number' ? t : t?.cover ? t.id : null;
  const box = el('div', { class: `cover ${cls}` });
  if (id) {
    const img = el('img', { src: `/cover/${id}`, alt: '', loading: 'lazy', decoding: 'async' });
    img.onerror = () => img.replaceWith(icon('music'));
    box.append(img);
  } else box.append(icon('music'));
  return box;
}
function remoteCover(url, cls = '') {
  const box = el('div', { class: `cover ${cls}` });
  if (url) box.append(el('img', { src: url.replace(/=w1200-h1200/, '=w240-h240'), alt: '', loading: 'lazy', referrerpolicy: 'no-referrer' }));
  else box.append(icon('music'));
  return box;
}
function mosaic(ids) {
  if (!ids || !ids.length) return cover(null);
  if (ids.length < 4) return cover(ids[0]);
  const box = el('div', { class: 'cover mosaic' });
  for (const id of ids.slice(0, 4)) box.append(el('img', { src: `/cover/${id}`, alt: '', loading: 'lazy' }));
  return box;
}
const likedArt = () => el('div', { class: 'cover liked-art' }, icon('heartFill'));
// Average colour of a local cover, for the header tint.
function tint(node, coverId) {
  if (!coverId) return;
  const img = new Image();
  img.onload = () => {
    try {
      const c = document.createElement('canvas'); c.width = c.height = 8;
      const g = c.getContext('2d'); g.drawImage(img, 0, 0, 8, 8);
      const d = g.getImageData(0, 0, 8, 8).data; let r = 0, gg = 0, b = 0;
      for (let i = 0; i < d.length; i += 4) { r += d[i]; gg += d[i + 1]; b += d[i + 2]; }
      const n = d.length / 4;
      node.style.setProperty('--tint', `rgb(${r / n | 0}, ${gg / n | 0}, ${b / n | 0})`);
    } catch { /* ignore */ }
  };
  img.src = `/cover/${coverId}`;
}

// ------------------------------------------------------------------- menu ----
let openMenuEl = null;
let menuFrom = null;
function closeMenu() {
  if (!openMenuEl) return;
  const inside = openMenuEl.contains(document.activeElement);
  openMenuEl.remove(); openMenuEl = null;
  if (inside && menuFrom?.isConnected) menuFrom.focus({ preventScroll: true });
}
function menu(anchor, items) {
  closeMenu();
  menuFrom = document.activeElement;
  const m = el('div', { class: 'menu tv-modal', role: 'menu' });
  for (const it of items) {
    if (!it) continue;
    if (it === '-') m.append(el('hr'));
    else if (it.title) m.append(el('div', { class: 'menu-title', text: it.title }));
    else m.append(el('button', { type: 'button', role: 'menuitem', class: it.danger ? 'danger' : '', onclick: (e) => { e.stopPropagation(); closeMenu(); it.action(); } },
      icon(it.icon || 'list'), el('span', { text: it.label })));
  }
  document.body.append(m);
  openMenuEl = m;
  let x, y;
  if (anchor instanceof MouseEvent && anchor.type === 'contextmenu') { x = anchor.clientX; y = anchor.clientY; }
  else { const r = (anchor.currentTarget || anchor.target || anchor).getBoundingClientRect(); x = r.right - m.offsetWidth; y = r.bottom + 4; }
  x = Math.max(8, Math.min(x, innerWidth - m.offsetWidth - 8));
  if (y + m.offsetHeight > innerHeight - 8) y = Math.max(8, innerHeight - m.offsetHeight - 8);
  m.style.left = x + 'px'; m.style.top = y + 'px';
  m.querySelector('button')?.focus({ preventScroll: true });
}
document.addEventListener('click', (e) => { if (openMenuEl && !openMenuEl.contains(e.target)) closeMenu(); });
// on a TV the page still glides to the row a menu was opened on, and nothing else scrolls behind it
document.addEventListener('scroll', (e) => { if (!TV.on && !(openMenuEl && openMenuEl.contains(e.target))) closeMenu(); }, true);
addEventListener('resize', closeMenu);

// ---------------------------------------------------------------- dialogs ----
function dialog(build) {
  const d = $('dialog');
  return new Promise((resolve) => {
    const done = (v) => { d.close(); resolve(v); };
    d.replaceChildren(build(done));
    d.onclose = () => resolve(undefined);
    d.showModal();
    d.querySelector('input')?.select();
  });
}
const ask = (title, label, value = '', okText = 'Save') => dialog((done) => {
  const input = el('input', { class: 'field', value, maxlength: 120 });
  return el('form', { class: 'dlg', onsubmit: (e) => { e.preventDefault(); done(input.value.trim()); } },
    el('h2', { text: title }), el('label', {}, label, input),
    el('div', { class: 'btns' }, el('button', { type: 'button', class: 'btn ghost', text: 'Cancel', onclick: () => done(undefined) }), el('button', { class: 'btn', text: okText })));
});
const confirmBox = (title, text, okText = 'Delete') => dialog((done) =>
  el('form', { class: 'dlg', onsubmit: (e) => { e.preventDefault(); done(true); } },
    el('h2', { text: title }), el('p', { class: 'hint', text }),
    el('div', { class: 'btns' }, el('button', { type: 'button', class: 'btn ghost', text: 'Cancel', onclick: () => done(false) }), el('button', { class: 'btn accent', text: okText }))));

async function editTrack(t) {
  const f = {};
  const field = (k, label, type = 'text') => { f[k] = el('input', { class: 'field', type, value: t[k] ?? '' }); return el('label', {}, label, f[k]); };
  const ok = await dialog((done) => el('form', { class: 'dlg', onsubmit: (e) => { e.preventDefault(); done(true); } },
    el('h2', { text: 'Edit details' }), field('title', 'Title'), field('artist', 'Artist'), field('album', 'Album'), field('album_artist', 'Album artist'),
    el('div', { class: 'two' }, field('track_no', 'Track', 'number'), field('year', 'Year', 'number')),
    el('div', { class: 'btns' }, el('button', { type: 'button', class: 'btn ghost', text: 'Cancel', onclick: () => done(false) }), el('button', { class: 'btn', text: 'Save' }))));
  if (!ok) return;
  const body = { title: f.title.value, artist: f.artist.value, album: f.album.value, album_artist: f.album_artist.value };
  if (f.track_no.value) body.track_no = +f.track_no.value;
  if (f.year.value) body.year = +f.year.value;
  try {
    const n = await api(`/api/tracks/${t.id}`, { method: 'PATCH', body });
    S.tracks.set(t.id, n); rerender(); drawNowPlaying(); toast('Saved');
  } catch (e) { toast(e.message); }
}

// -------------------------------------------------------------- playlists ----
async function newPlaylist(trackIds = [], go = true) {
  const name = await ask('New playlist', 'Name', `My playlist #${S.playlists.length + 1}`, 'Create');
  if (!name) return null;
  const { id } = await api('/api/playlists', { body: { name, track_ids: trackIds } });
  await loadState();
  if (go) location.hash = `#/playlist/${id}`;
  else toast(`Added to ${name}`);
  return id;
}
async function addToPlaylist(pid, ids) {
  const p = S.playlists.find((x) => x.id === pid);
  try {
    const r = await api(`/api/playlists/${pid}/tracks`, { body: { track_ids: ids } });
    toast(`Added ${r.added === 1 ? '' : plural(r.added, 'song') + ' '}to ${p?.name || 'playlist'}`.replace('  ', ' '));
    await loadState(); rerender();
  } catch (e) { toast(e.message); }
}
function playlistPicker(anchor, ids) {
  menu(anchor, [{ title: 'Add to playlist' }, { label: 'New playlist', icon: 'plus', action: () => newPlaylist(ids, false) }, '-',
    ...S.playlists.map((p) => ({ label: p.name, icon: 'list', action: () => addToPlaylist(p.id, ids) }))]);
}

// ------------------------------------------------------------ track menus ----
function trackMenu(e, t, opts = {}) {
  e.preventDefault?.();
  if (S.guest) {
    return menu(e, [
      { label: 'Play next', icon: 'playNext', action: () => { Q.playNext([t.id]); toast('Playing next'); } },
      { label: 'Add to queue', icon: 'queue', action: () => { Q.enqueue([t.id]); toast('Added to queue'); } },
      { label: 'Start radio', icon: 'radio', action: () => startRadio(t) },
      '-',
      { label: t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', icon: t.liked ? 'heartFill' : 'heart', action: () => like(t) },
      t.album && { label: 'Go to album', icon: 'album', action: () => { location.hash = `#/album/${encodeURIComponent(albumKey(t))}`; } },
      t.artist && { label: 'Go to artist', icon: 'user', action: () => { location.hash = `#/artist/${encodeURIComponent((t.album_artist || t.artist).split(', ')[0])}`; } },
    ]);
  }
  menu(e, [
    { label: 'Play next', icon: 'playNext', action: () => { Q.playNext([t.id]); toast('Playing next'); } },
    { label: 'Add to queue', icon: 'queue', action: () => { Q.enqueue([t.id]); toast('Added to queue'); } },
    { label: 'Start radio', icon: 'radio', action: () => startRadio(t) },
    { label: 'Add to playlist…', icon: 'plus', action: () => setTimeout(() => playlistPicker(e, [t.id])) },
    opts.playlistId && { label: 'Remove from this playlist', icon: 'close', action: () => removeEntry(opts.playlistId, opts.entry) },
    '-',
    { label: t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', icon: t.liked ? 'heartFill' : 'heart', action: () => like(t) },
    t.album && { label: 'Go to album', icon: 'album', action: () => { location.hash = `#/album/${encodeURIComponent(albumKey(t))}`; } },
    t.artist && { label: 'Go to artist', icon: 'user', action: () => { location.hash = `#/artist/${encodeURIComponent((t.album_artist || t.artist).split(', ')[0])}`; } },
    { label: 'Edit details', icon: 'edit', action: () => editTrack(t) },
    '-',
    { label: 'Delete from library', icon: 'trash', danger: true, action: () => deleteTrack(t) },
  ]);
}
// Songs like this one (YouTube Music's radio), queued after it. They stream from YouTube and are
// downloaded only when asked; songs already in the library play from it.
async function startRadio(t) {
  toast('Starting radio…');
  try {
    const q = new URLSearchParams();
    const vid = t.preview ? t.video_id : (t.source_id || '').startsWith('yt:') ? t.source_id.slice(3) : '';
    if (vid) q.set('video_id', vid);
    else { q.set('artist', t.artist || ''); q.set('title', t.title); q.set('duration', String(Math.round(t.duration || 0))); }
    const r = await api(`/api/radio?${q}`);
    const ids = [...new Set(r.songs.map((s) => previewOf(s, { radio: true })))].filter((id) => id !== t.id);
    if (!ids.length) return toast('No radio for this song');
    const label = `${t.title} radio`, href = `#/radio/${encodeURIComponent(t.id)}`;
    if (Q.current === t.id) Q.adopt([t.id, ...ids], label, href);
    else Q.playList([t.id, ...ids], 0, label, href);
    toast(`Radio: ${plural(ids.length, 'song')} like “${t.title}”`);
  } catch (e) { toast(e.message); }
}
async function like(t) {
  try {
    const n = await api(`/api/tracks/${t.id}`, { method: 'PATCH', body: { liked: !t.liked } });
    S.tracks.set(t.id, n);
    toast(n.liked ? 'Saved to Liked Songs' : 'Removed from Liked Songs');
    rerender(); drawNowPlaying();
  } catch (e) { toast(e.message); }
}
async function deleteTrack(t) {
  if (!await confirmBox('Delete from library?', `“${t.title}” will be removed from every playlist and its file deleted.`)) return;
  try {
    await api(`/api/tracks/${t.id}`, { method: 'DELETE' });
    Q.forget(t.id);
    await loadState(); rerender(); toast('Deleted');
  } catch (e) { toast(e.message); }
}
async function removeEntry(pid, entry) {
  try { await api(`/api/playlists/${pid}/entries/${entry}`, { method: 'DELETE' }); await loadState(); rerender(); toast('Removed from playlist'); }
  catch (e) { toast(e.message); }
}

// ------------------------------------------------------------- track rows ----
// opts: { list: [ids] (play context), label, href, number, showAlbum, showAdded, playlistId, entry, noCover, draggable, onDrop }
function trackRow(t, i, opts) {
  const playing = Q.current === t.id;
  const playThis = () => {
    if (playing && opts.href === Q.href) return Q.toggle();
    Q.playList(opts.list, opts.list.indexOf(t.id), opts.label, opts.href);
  };
  const row = el('div', {
    class: `tr ${playing ? 'playing' : ''}`, role: 'row', tabindex: '0',
    onclick: (e) => { if (e.target.closest('a,button')) return; if (matchMedia('(max-width: 760px)').matches) playThis(); else selectRow(row); },
    ondblclick: (e) => { if (!e.target.closest('a,button')) playThis(); },
    // not the Enter that presses a button inside the row
    onkeydown: (e) => { if (e.key === 'Enter' && e.target === row) { e.preventDefault(); playThis(); } },
    oncontextmenu: (e) => trackMenu(e, t, opts),
  },
    el('div', { class: 'n' }, el('span', { class: 'idx', text: opts.number ? opts.number(t, i) : i + 1 }),
      iconBtn(playing && Q.playing ? 'pause' : 'play', 'Play', playThis, 'hover-play')),
    el('div', { class: `t ${opts.noCover ? 'nocover' : ''}` }, opts.noCover ? null : cover(t),
      el('div', { class: 'tt' }, el('span', { class: 'title-text', text: t.title }),
        el('div', { class: 'sub', 'data-tv-skip': true }, artistLinks(t.artist), opts.why ? el('span', { class: 'why', text: opts.why.get(t.id) }) : null))),
    el('div', { class: 'alb', 'data-tv-skip': true }, opts.why ? opts.why.get(t.id) : opts.showAlbum !== false && t.album ? el('a', { href: `#/album/${encodeURIComponent(albumKey(t))}`, text: t.album }) : null),
    el('div', { class: 'when', text: opts.showAdded ? ago(opts.added ? opts.added(t) : t.added_at) : '' }),
    el('div', { class: 'd', text: dur(t.duration) }),
    el('div', { class: 'acts', 'data-tv-skip': true },
      iconBtn(t.liked ? 'heartFill' : 'heart', t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', () => like(t), `like ${t.liked ? 'liked' : ''}`),
      iconBtn('more', 'More', (e) => trackMenu(e, t, opts), 'more')),
  );
  if (opts.draggable !== false && !S.guest && !matchMedia('(pointer: coarse)').matches) {
    row.draggable = true;
    row.addEventListener('dragstart', (e) => {
      e.dataTransfer.setData('text/x-music-tracks', JSON.stringify([t.id]));
      if (opts.entry) e.dataTransfer.setData('text/x-music-entry', String(opts.entry));
      e.dataTransfer.effectAllowed = 'copyMove';
      row.classList.add('dragging');
    });
    row.addEventListener('dragend', () => row.classList.remove('dragging'));
    if (opts.onDrop) {
      row.addEventListener('dragover', (e) => { if (e.dataTransfer.types.includes('text/x-music-entry')) { e.preventDefault(); row.classList.add('drop-before'); } });
      row.addEventListener('dragleave', () => row.classList.remove('drop-before'));
      row.addEventListener('drop', (e) => { e.preventDefault(); row.classList.remove('drop-before'); opts.onDrop(+e.dataTransfer.getData('text/x-music-entry'), opts.entry); });
    }
  }
  return row;
}
function selectRow(row) {
  document.querySelectorAll('.tr.sel').forEach((r) => r.classList.remove('sel'));
  row.classList.add('sel');
}
function artistLinks(names) {
  const parts = (names || '').split(', ').filter(Boolean);
  if (!parts.length) return el('span', { text: 'Unknown artist' });
  return el('span', {}, parts.flatMap((a, i) => [i ? ', ' : null, el('a', { href: `#/artist/${encodeURIComponent(a)}`, text: a, onclick: (e) => e.stopPropagation() })]));
}
// Long lists are drawn ROWS at a time, the next rows when the end comes near, so a big library
// opens fast on a phone. How far a list was drawn is kept, so a redraw (a song starting) keeps it.
const ROWS = 200;
const rowsShown = new Map();
function trackList(tracks, opts) {
  const list = tracks.map((t) => t.id);
  opts = { ...opts, list };
  const head = el('div', { class: 'tr head', role: 'row' }, el('div', { class: 'n', text: '#' }), el('div', { text: 'Title' }),
    el('div', { text: opts.why ? 'Why' : opts.showAlbum === false ? '' : 'Album' }), el('div', { text: opts.showAdded ? 'Added' : '' }), el('div', { class: 'd', text: 'Time' }), el('div'));
  const row = (t, i) => trackRow(t, i, opts.entries ? { ...opts, entry: opts.entries[i] } : opts);
  let n = Math.min(tracks.length, Math.max(ROWS, rowsShown.get(opts.href) || 0));
  const box = el('div', { class: 'tracks', role: 'table' }, head, tracks.slice(0, n).map(row));
  if (n < tracks.length && 'IntersectionObserver' in window) {
    const more = el('div', { class: 'more-rows', 'aria-hidden': 'true' });
    box.append(more);
    const io = new IntersectionObserver((seen) => {
      if (!seen.some((e) => e.isIntersecting)) return;
      const to = Math.min(tracks.length, n + ROWS);
      more.before(...tracks.slice(n, to).map((t, k) => row(t, n + k)));
      n = to; rowsShown.set(opts.href, n);
      io.unobserve(more);
      if (n < tracks.length) io.observe(more); else more.remove();   // observed again: fires at once if still near
    }, { root: $('main'), rootMargin: '1500px 0px' });
    io.observe(more);
  } else if (n < tracks.length) box.append(...tracks.slice(n).map((t, k) => row(t, n + k)));
  return box;
}

// -------------------------------------------------------------- downloads ----
async function downloadSong(s, btn) {
  if (S.guest) return;
  try {
    const body = { video_id: s.video_id, title: s.title, artist: s.artist, album: s.album, cover: s.cover, duration: s.duration };
    if (S.target) body.playlist_id = +S.target;
    await api('/api/download', { body });
    s.queued = true;
    if (btn) btn.replaceWith(statePill(s));
    S.activeJobs++; drawBadge(); pollSoon();
    toast(`Downloading “${s.title}”`);
  } catch (e) { toast(e.message); }
}
// A song played before it's in the library: download it now, ahead of anything else queued.
function fetchNow(t) {
  if (t.requested || S.guest || t.radio) return;   // a guest just listens through YouTube's player
  t.requested = true;
  const body = { video_id: t.video_id, title: t.title, artist: t.artist, album: t.album || null, cover: t.art, duration: t.duration, now: true };
  if (S.target) body.playlist_id = +S.target;
  api('/api/download', { body }).then(() => {
    S.jobs.push({ status: 'queued', meta: { video_id: t.video_id } });
    S.activeJobs++; drawBadge(); refreshSearchState(); pollSoon();
  }).catch((e) => { t.requested = false; toast(e.message); });
}
async function downloadAlbum(browseId, opts = {}) {
  if (S.guest) return;
  try {
    const body = { browse_id: browseId, new_playlist: !!opts.newPlaylist };
    if (S.target && !opts.newPlaylist) body.playlist_id = +S.target;
    if (opts.videoIds) body.video_ids = opts.videoIds;
    const r = await api('/api/download/album', { body });
    S.activeJobs += r.jobs.length; drawBadge(); pollSoon();
    toast(r.jobs.length ? `Downloading ${plural(r.jobs.length, 'song')}` : 'Nothing to download');
    if (r.playlist_id) await loadState();
  } catch (e) { toast(e.message); }
}
async function downloadLink(url, newPlaylist) {
  if (S.guest) return;
  try {
    const body = { url, new_playlist: newPlaylist };
    if (S.target && !newPlaylist) body.playlist_id = +S.target;
    const r = await api('/api/download', { body });
    S.activeJobs += r.jobs.length; drawBadge(); pollSoon();
    toast(r.name ? `Importing “${r.name}”: ${plural(r.jobs.length, 'song')}` : 'Download started');
    if (r.playlist_id) await loadState();
    location.hash = '#/downloads';
  } catch (e) { toast(e.message); }
}
function statePill(s) {
  if (s.track_id) return el('span', { class: 'state-pill ok', title: 'In your library' }, icon('checkCircle'), el('span', { text: 'In library' }));
  if (s.queued) return el('span', { class: 'state-pill' }, icon('spinner', 'spin'), el('span', { text: 'Downloading' }));
  return null;
}
// Job polling: fast while anything is queued, otherwise only on the Downloads page.
let pollTimer = null, lastDone = -1;
function pollSoon() { clearTimeout(pollTimer); pollTimer = setTimeout(poll, 800); }
async function poll() {
  clearTimeout(pollTimer);
  if (S.guest) return;   // download history is the owner's (the server refuses it to guests)
  try {
    const j = await api('/api/jobs');
    S.jobs = j.jobs;
    const active = j.jobs.filter((x) => x.status === 'queued' || x.status === 'running').length;
    const done = j.jobs.filter((x) => x.status === 'done').length;
    const changed = done !== lastDone || active !== S.activeJobs;
    S.activeJobs = active; drawBadge();
    if (changed && lastDone !== -1) { await loadState(); refreshSearchState(); }
    lastDone = done;
    if (route().name === 'downloads') drawJobs();
  } catch { /* offline for a moment */ }
  if (S.activeJobs > 0 || route().name === 'downloads') pollTimer = setTimeout(poll, S.activeJobs ? 1500 : 5000);
}
function drawBadge() {
  document.querySelectorAll('[data-nav="downloads"] .badge').forEach((b) => { b.textContent = S.activeJobs || ''; });
}
async function refreshSearchState() {
  // Re-mark search results as "in library" when downloads land.
  const bySource = new Map([...S.tracks.values()].filter((t) => t.source_id).map((t) => [t.source_id, t.id]));
  const queued = new Set(S.jobs.filter((x) => x.status === 'queued' || x.status === 'running').map((x) => x.meta?.video_id).filter(Boolean));
  const mark = (s) => { s.track_id = bySource.get(`yt:${s.video_id}`) || null; s.queued = queued.has(s.video_id); };
  S.search.songs?.forEach(mark);
  remoteAlbum.data?.tracks?.forEach((t) => t.video_id && mark(t));
  if (['search', 'remote-album'].includes(route().name)) rerender();
}

// ---------------------------------------------------------------- offline ----
// Liked Songs and playlists marked "Available offline" are kept in this browser: their songs (as
// this browser plays them) and covers go into the 'music-offline' cache, which sw.js answers
// /stream and /cover from. Each sync adds what the lists gained and drops what no list needs.
// Nothing is dropped while the lists can't be read (offline, signed out).
const Offline = {
  ok: 'serviceWorker' in navigator && 'caches' in window && isSecureContext,
  lists: new Set(store.get('offline', [])),
  busy: false, again: false, progress: '',
  has(key) { return this.lists.has(key); },
  toggle(key) {
    if (this.lists.has(key)) this.lists.delete(key);
    else { this.lists.add(key); navigator.storage?.persist?.().catch(() => {}); }
    store.set('offline', [...this.lists]);
    rerender(); this.sync();
  },
  async wanted() {
    const ids = new Set();
    for (const k of [...this.lists]) {
      if (k === 'liked') { for (const t of S.tracks.values()) if (t.liked) ids.add(t.id); continue; }
      const pid = +k.replace(/^playlist:/, '');
      if (!S.playlists.some((p) => p.id === pid)) { this.lists.delete(k); store.set('offline', [...this.lists]); continue; }
      for (const t of (await api(`/api/playlists/${pid}`)).tracks) ids.add(t.id);
    }
    return ids;
  },
  async sync() {
    if (!this.ok) return;
    if (this.busy) { this.again = true; return; }
    this.busy = true;
    try {
      const want = new Map();
      for (const id of await this.wanted()) {
        const t = T(id); if (!t) continue;
        want.set(new URL(streamUrl(t), location.href).href, true);
        if (t.cover) want.set(new URL(`/cover/${t.id}`, location.href).href, false);
      }
      const cache = await caches.open('music-offline');
      for (const req of await cache.keys()) if (!want.has(req.url)) await cache.delete(req);
      const have = new Set((await cache.keys()).map((r) => r.url));
      const todo = [...want.keys()].filter((u) => !have.has(u));
      const songs = todo.filter((u) => want.get(u)).length;
      let done = 0, failed = 0;
      for (const u of todo) {
        try { await cache.add(u); } catch { if (want.get(u)) failed++; }
        if (want.get(u)) { done++; this.progress = `${done} of ${songs}`; drawOffline(); }
      }
      if (songs) toast(failed ? `Saved ${songs - failed} of ${plural(songs, 'song')} for offline; the rest next time` : `${plural(songs, 'song')} saved for offline`);
    } catch { /* offline or signed out: the next sync */ }
    this.busy = false; this.progress = ''; drawOffline();
    if (this.again) { this.again = false; this.sync(); }
  },
};
function offlineButton(key) {
  if (!Offline.ok) return null;
  return el('button', { type: 'button', class: `btn ghost offline-btn ${Offline.has(key) ? 'on' : ''}`, 'data-key': key, onclick: () => Offline.toggle(key) },
    icon(Offline.has(key) ? 'checkCircle' : 'downloadCircle'), el('span'));
}
function drawOffline() {
  for (const b of document.querySelectorAll('.offline-btn')) {
    const on = Offline.has(b.dataset.key);
    b.title = on ? 'Kept in this browser: plays without a connection. Click to stop.' : 'Keep these songs in this browser to play them offline';
    b.querySelector('span').textContent = on ? (Offline.busy && Offline.progress ? `Saving ${Offline.progress}` : 'Offline') : 'Make available offline';
  }
}

// ---------------------------------------------------------------- uploads ----
function upload(files) {
  if (S.guest) return;
  files =[...files].filter((f) => /\.(flac|mp3|m4a|opus|ogg|wav|aac|aiff?|wv|ape|webm|mka)$/i.test(f.name));
  if (!files.length) return toast('No audio files there');
  const fd = new FormData();
  for (const f of files) fd.append('file', f, f.name);
  const total = files.reduce((a, f) => a + f.size, 0);
  const xhr = new XMLHttpRequest();
  xhr.open('POST', '/api/upload');
  xhr.upload.onprogress = (e) => toast(`Uploading ${plural(files.length, 'file')}… ${Math.round((e.loaded / (e.total || total)) * 100)}%`);
  xhr.onload = async () => {
    let r = {}; try { r = JSON.parse(xhr.responseText); } catch { /* */ }
    if (xhr.status >= 400) return toast(r.error || `Upload failed (${xhr.status})`);
    await loadState(); rerender();
    toast(`Added ${plural(r.added.length, 'song')}${r.errors.length ? ` · ${r.errors.length} skipped` : ''}`);
    if (r.errors.length) console.warn(r.errors);
  };
  xhr.onerror = () => toast('Upload failed');
  xhr.send(fd);
  toast(`Uploading ${plural(files.length, 'file')}…`);
}
$('file-input').addEventListener('change', (e) => { upload(e.target.files); e.target.value = ''; });
let dragDepth = 0;
const isFileDrag = (e) => e.dataTransfer?.types?.includes('Files');
addEventListener('dragenter', (e) => { if (isFileDrag(e) && !S.guest) { dragDepth++; $('dropzone').hidden = false; } });
addEventListener('dragleave', (e) => { if (isFileDrag(e) && --dragDepth <= 0) { dragDepth = 0; $('dropzone').hidden = true; } });
addEventListener('dragover', (e) => { if (isFileDrag(e)) e.preventDefault(); });
addEventListener('drop', (e) => { if (isFileDrag(e)) { e.preventDefault(); dragDepth = 0; $('dropzone').hidden = true; upload(e.dataTransfer.files); } });

// ----------------------------------------------------------------- player ----
const canPlay = {
  opus: !!audio.canPlayType('audio/ogg; codecs="opus"'),
  vorbis: !!audio.canPlayType('audio/ogg; codecs="vorbis"'),
  flac: !!audio.canPlayType('audio/flac'),
};
function streamUrl(t, aac = false) {
  const native = { opus: canPlay.opus, vorbis: canPlay.vorbis, flac: canPlay.flac, aac: true, mp3: true, alac: !!audio.canPlayType('audio/mp4; codecs="alac"'), pcm_s16le: true, pcm_s24le: true }[t.codec];
  // Where the page can't turn a loud song down (iPhones), the server sends a copy that is quieter already. Sound sent
  // through Web Audio could be turned down here, but falls silent on some iOS versions once the phone is locked.
  const q = [aac || !native ? 'fmt=aac' : '', !volumeWorks && !S.guest && gainFor(t) < 1 ? 'level=1' : ''].filter(Boolean).join('&');
  return `/stream/${t.id}${q && '?'}${q}`;
}

// A minimal driver for YouTube's embed, talking to it with postMessage (the same messages
// YouTube's iframe_api script sends), so the page never loads a script from YouTube and the CSP
// can stay script-src 'self'. Only messages from that iframe and from www.youtube.com count.
const YT_ORIGIN = 'https://www.youtube.com';
function ytPlayer(frame, events) {
  const st = { time: 0, at: 0, duration: 0, state: -1, ready: false };
  const send = (func, args = []) => frame.contentWindow?.postMessage(JSON.stringify({ event: 'command', func, args, id: 1, channel: 'widget' }), YT_ORIGIN);
  const onMsg = (e) => {
    if (e.origin !== YT_ORIGIN || e.source !== frame.contentWindow) return;
    let m; try { m = typeof e.data === 'string' ? JSON.parse(e.data) : e.data; } catch { return; }
    if (!m || typeof m !== 'object') return;
    clearInterval(hello);
    const info = m.info && typeof m.info === 'object' ? m.info : {};
    if (typeof info.currentTime === 'number') { st.time = info.currentTime; st.at = performance.now(); }
    if (typeof info.duration === 'number') st.duration = info.duration;
    if (typeof info.playerState === 'number' && info.playerState !== st.state) { st.state = info.playerState; events.onStateChange?.({ data: st.state }); }
    if (m.event === 'onReady' && !st.ready) {
      st.ready = true;
      for (const ev of ['onStateChange', 'onError']) send('addEventListener', [ev]);
      events.onReady?.();
    } else if (m.event === 'onStateChange' && typeof m.info === 'number' && m.info !== st.state) {
      st.state = m.info; events.onStateChange?.({ data: st.state });
    } else if (m.event === 'onError') events.onError?.({ data: m.info });
  };
  window.addEventListener('message', onMsg);
  // Until the player answers, keep telling it someone is listening (as iframe_api does).
  const listen = () => frame.contentWindow?.postMessage(JSON.stringify({ event: 'listening', id: 1, channel: 'widget' }), YT_ORIGIN);
  let hello = 0;
  frame.addEventListener('load', () => { clearInterval(hello); listen(); hello = setInterval(listen, 250); });
  return {
    loadVideoById: (o) => { st.time = o.startSeconds || 0; st.at = performance.now(); send('loadVideoById', [o]); },
    cueVideoById: (o) => { st.time = o.startSeconds || 0; st.at = performance.now(); send('cueVideoById', [o]); },
    playVideo: () => send('playVideo'),
    pauseVideo: () => send('pauseVideo'),
    stopVideo: () => send('stopVideo'),
    seekTo: (t, ahead) => { st.time = t; st.at = performance.now(); send('seekTo', [t, ahead]); },
    setVolume: (v) => send('setVolume', [v]),
    getCurrentTime: () => st.time + (st.state === 1 ? (performance.now() - st.at) / 1000 : 0),
    getDuration: () => st.duration,
  };
}

// YouTube's embedded player, for songs that aren't downloaded yet. It sits invisible behind the
// page and plays while the download runs; Q.handoff then moves playback to the local file.
const YTP = {
  player: null, frame: null, ok: false, want: null, playing: false, tick: 0, guard: 0,
  async play(vid, start, autoplay) {
    this.want = { vid, start, autoplay }; this.setPlaying(false);
    clearTimeout(this.guard);
    if (autoplay) this.guard = setTimeout(() => { if (!this.playing) this.fail(vid); }, 12000);
    if (!this.player) {
      const f = el('iframe', { class: 'yt-frame', title: 'YouTube player', 'aria-hidden': 'true', tabindex: '-1',
        allow: 'autoplay; encrypted-media', referrerpolicy: 'strict-origin-when-cross-origin',
        src: `https://www.youtube.com/embed/?enablejsapi=1&playsinline=1&controls=0&disablekb=1&rel=0&origin=${encodeURIComponent(location.origin)}` });
      document.body.append(f);
      this.frame = f;
      this.player = ytPlayer(f, {
        onReady: () => { this.ok = true; applyVolume(); this.sync(); },
        onStateChange: (e) => this.state(e.data),
        onError: () => this.fail(this.want?.vid),
      });
    } else if (this.ok) this.sync();
  },
  sync() {
    const w = this.want; if (!w || !this.ok) return;
    const o = { videoId: w.vid, startSeconds: w.start || 0 };
    if (w.autoplay) this.player.loadVideoById(o); else this.player.cueVideoById(o);
  },
  state(st) {
    if (!this.want) return;
    if (st === 1) { clearTimeout(this.guard); if (P.yt) startAt = null; this.setPlaying(true); }
    else if (st === 2) this.setPlaying(false);
    else if (st === 0) { this.setPlaying(false); if (P.yt) Q.next(true); }
  },
  setPlaying(on) {
    if (this.playing === on) return;
    this.playing = on;
    clearInterval(this.tick);
    if (on) this.tick = setInterval(() => { if (P.yt) onTime(); }, 500);
    if (P.yt) { if (on) onPlay(); else onPause(); }
  },
  fail(vid) {
    if (!vid || this.want?.vid !== vid) return;
    const at = P.time;
    clearTimeout(this.guard); this.setPlaying(false);
    if (this.ok) try { this.player.stopVideo(); } catch { /* */ }
    if (P.yt) Trouble.failed(at, true);
  },
  // The connection is there and YouTube still won't play it.
  refused() {
    Q.waiting = true;
    toast('YouTube won\'t stream this one here. It plays as soon as it\'s downloaded.');
    drawNowPlaying();
  },
  // A player that never came up (no connection when it was made) is made again.
  again(vid, start, autoplay) {
    if (!this.ok) { this.frame?.remove(); this.player = this.frame = null; }
    this.play(vid, start, autoplay);
  },
  stop() {
    this.want = null; clearTimeout(this.guard); this.setPlaying(false);
    if (this.ok) try { this.player.stopVideo(); } catch { /* */ }
  },
  live() { return this.ok && !!this.want; },
  time() { return this.live() ? this.player.getCurrentTime() || 0 : 0; },
  duration() { return this.live() ? this.player.getDuration() || 0 : 0; },
  seek(t) { if (this.live()) this.player.seekTo(t, true); },
  resume() { if (Q.waiting || !this.want) return; if (this.ok) this.player.playVideo(); else this.want.autoplay = true; },
  pause() { if (!this.want) return; if (this.ok) this.player.pauseVideo(); else this.want.autoplay = false; },
  volume(v) { if (this.ok) this.player.setVolume(Math.round(v * 100)); },
};
// The place a song starts from once its file is open. Until then the element says 0, and saving that would lose the place.
let startAt = null;
// Whichever engine plays the current song: the <audio> element, or YouTube for a preview.
const P = {
  get yt() { return !!T(Q.current)?.preview; },
  get paused() { return Trouble.on ? !Trouble.want : this.yt ? !YTP.playing : audio.paused; },
  play() { if (Trouble.on) Trouble.resume(); else if (this.yt) YTP.resume(); else audio.play().catch(() => {}); },
  pause() { if (Trouble.on) Trouble.hold(); else if (this.yt) YTP.pause(); else audio.pause(); },
  get time() { return startAt ?? ((this.yt ? YTP.time() : audio.currentTime) || 0); },
  set time(v) {
    if (startAt != null || Trouble.on) {
      startAt = v;
      if (this.yt) { if (YTP.want) YTP.want.start = v; } else if (audio.readyState && !audio.error) audio.currentTime = v;   // it may come back by itself
    } else if (this.yt) YTP.seek(v); else audio.currentTime = v;
  },
  get duration() { return (this.yt ? YTP.duration() : audio.duration) || 0; },
};
function openFile(url, at, autoplay) {
  startAt = at || null;
  moved = { at: null, when: 0 };
  audio.src = url;
  if (autoplay) audio.play().catch(() => {});
}
let swapTok = 0;
// The queue (core.js has its rules) and what playing from it does to the page.
const Q = new (class extends Core.Queue {
  constructor() {
    super({ has: (id) => !!T(id), resolve: (id) => S.bySource?.get(id) || id, sure: (id) => !(Device.pocket && T(id)?.preview) });
    this.playing = false; this.waiting = false;
  }
  // Everything another page needs to go on from here, but the place in the song.
  snapshot() {
    const used = new Set([...this.ctx, ...this.upNext, this.current]);
    return { ...this.state(), previews: [...previews.values()].filter((x) => used.has(x.id)) };
  }
  // moving: only the place in the song changed
  save(moving = false) {
    store.set('queue', { ...this.snapshot(), time: P.time });
    if (!moving) Shared.soon();
  }
  restore(q = store.get('queue', null), autoplay = false) {
    if (!q) return;
    for (const x of q.previews || []) previews.set(x.id, { ...x, requested: false });
    this.setState(q);
    if (q.current && T(this.resolve(q.current))) this.load(q.current, q.time || 0, autoplay);
    else if (autoplay) this.next();   // that song is gone: the one after it
  }
  forget(id) {
    if (this.current === id) { Plays.end('stopped'); YTP.stop(); Trouble.clear(); audio.pause(); audio.removeAttribute('src'); this.current = null; }
    S.tracks.delete(id); this.clean(); drawNowPlaying(); drawQueue();
  }
  playList(ids, start, label, href) {
    const id = this.setList(ids, start, label, href);
    if (id != null) this.load(id);
  }
  // auto: the player moved on by itself (a song ended or was passed over), nobody chose this song
  load(id, time = 0, autoplay = true, auto = false) {
    id = this.resolve(id);
    const t = T(id); if (!t) return;
    Plays.end('skipped');   // unless it ended by itself, which said so already
    Trouble.newSong(auto); More.then = null;
    this.current = id; this.waiting = false; this.playing = false; swapTok++;
    if (t.preview) {
      audio.pause(); audio.removeAttribute('src'); audio.load();
      startAt = time || null;
      fetchNow(t);
      YTP.play(t.video_id, time, autoplay);
    } else {
      YTP.stop();
      if (NEXT.id === id && NEXT.el.getAttribute('src')) {
        // loaded ahead: swap the two elements instead of starting a new request
        const old = audio;
        audio = NEXT.el; NEXT.el = old; NEXT.id = null;
        old.pause(); old.removeAttribute('src'); old.load();
        startAt = null; moved = { at: null, when: 0 };
        if (time && !audio.readyState) startAt = time; else if (time || audio.currentTime) audio.currentTime = time;
        if (autoplay) audio.play().catch(() => {});
      } else openFile(streamUrl(t), time, autoplay);
    }
    applyVolume();
    drawNowPlaying(); drawQueue(); markPlaying(); this.save();
  }
  // Downloads that landed: queued previews become their library tracks.
  relink() {
    this.relinkIds();
    const cur = this.current;
    if (cur != null && this.resolve(cur) !== cur && previews.has(cur)) this.handoff(cur, this.resolve(cur));
  }
  // The song finished downloading while YouTube streamed it: carry on from the same spot in the
  // local file. YouTube keeps playing until the file is ready, so the switch is nearly seamless.
  handoff(pid, lid) {
    const tok = ++swapTok;
    audio.addEventListener('canplay', () => {
      if (tok !== swapTok || this.current !== pid) return;
      const playing = YTP.playing || this.waiting || (Trouble.on && Trouble.want), at = this.waiting ? 0 : P.time;
      this.current = lid; this.waiting = false; startAt = null;
      YTP.stop(); Trouble.newSong(true);
      if (at) audio.currentTime = at;
      applyVolume();
      if (playing) audio.play().catch(() => {}); else this.playing = false;
      drawNowPlaying(); drawQueue(); markPlaying(); this.save();
    }, { once: true });
    audio.src = streamUrl(T(lid));
  }
  toggle() {
    if (!this.current) {
      const ids = S.order; if (ids.length) this.playList(ids, 0, 'Library', '#/library');
      return;
    }
    if (P.paused) P.play(); else P.pause();
  }
  next(auto = false) {
    More.passed(auto);
    if (auto && this.repeat === 'one') { P.time = 0; P.play(); return; }
    const id = this.forward();
    if (id != null) this.load(id, 0, true, auto);
    else if (!More.now(auto) && auto) this.ended();
  }
  ended() { P.pause(); P.time = 0; this.playing = false; drawControls(); this.save(); }
  switchKeep(on) { this.setKeep(on); if (!on) More.then = null; drawControls(); drawQueue(); this.save(); }
  prev() {
    const id = P.time > 3 ? null : this.back();
    if (id == null) P.time = 0; else this.load(id);
  }
  playNext(ids) { this.upNext.unshift(...ids); this.added(); }
  enqueue(ids) { this.upNext.push(...ids); this.added(); }
  added() { if (!this.current) this.next(); drawQueue(); this.save(); }
  setShuffle(on) { this.reshuffle(on); drawControls(); drawQueue(); this.save(); }
  cycleRepeat() { this.nextRepeat(); drawControls(); drawQueue(); this.save(); }
  adopt(ids, label, href) { this.adoptList(ids, label, href); drawQueue(); drawFull(); this.save(); }
})();

// Similar songs for a list about to run out (core.js: short, extend; similar.rs picks them). Asked for while the last few
// songs still play, so that they are there, and the next one loaded, before anything falls silent. Only a page that plays
// adds them, to its own queue: the shared one has one holder, so two devices never both extend it.
const More = {
  busy: false, list: 0, after: 0, tries: 0,   // not asked for this list before `after`: each empty answer doubles the wait
  then: null,   // {id, auto, say}: the list ran out at this song before they came, and goes on when they do
  skips: new Core.Skips({ get: () => store.get('skips', []), set: (v) => store.set('skips', v) }),
  look() {
    if (this.list !== Q.list) { this.list = Q.list; this.after = this.tries = 0; }
    if (Date.now() >= this.after && Q.playing && !P.paused && Q.short(3)) this.fill();
  },
  // The list ran out. False: that is the end of it. say: what to tell when nothing comes.
  now(auto, say = '') {
    if (Q.playing === false && !auto || !Q.short(1)) return false;
    this.then = { id: Q.current, auto, say };
    this.fill();
    return true;
  },
  async fill() {
    if (this.busy) return;
    this.busy = true;
    const list = Q.list, ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 20000);
    let songs = [];
    try {
      const r = await fetch(`/api/similar?seeds=${encodeURIComponent(Q.seeds().join(','))}${Device.pocket ? '&library=1' : ''}`, { redirect: 'manual', signal: ctl.signal });
      if (r.ok) songs = (await r.json()).songs;
    } catch { /* no connection: later */ }
    clearTimeout(timer);
    this.busy = false;
    const then = this.then?.id === Q.current ? this.then : null;
    if (list !== Q.list) { if (then) this.fill(); return; }   // these were for another list
    this.then = null;
    let added = 0;
    // paused, taken by another device, or switched off meanwhile: nothing to go on with
    if (Q.short(3) && (then || (Q.playing && !P.paused))) {
      const skipped = this.skips.ids(Date.now());
      added = Q.extend(songs.map((s) => previewOf(s, { radio: true })).filter((id) => !skipped.has(songName(id))), 10, songName);
      this.tries = added ? 0 : this.tries + 1;
      this.after = added ? 0 : Date.now() + Math.min(30, 2 ** (this.tries - 2)) * 60000;
    }
    if (added) { drawQueue(); Q.save(); }
    if (then && added) Q.load(Q.forward(), 0, true, then.auto);
    else if (then?.auto) { if (then.say) toast(then.say); Q.ended(); }
  },
  // The current song is left by the next button, or ended (auto). The server hears only of the owner's library songs.
  passed(auto) {
    const t = T(Q.current);
    if (!t || !(t.preview || S.guest) || Trouble.on) return;
    const early = P.time < (P.duration || t.duration) / 2;
    if (auto || early) this.skips.note(songName(t.id), !auto, Date.now());
  },
};
addEventListener('online', () => { More.after = More.tries = 0; });
// A song that stopped with an error, or stalled. What to do is core.js's to say (Recovery); this asks the server whether
// it is there, waits, and tries again. While `on`, the song and its place are kept (startAt) and `want` says whether
// it plays once it can: the play button changes only that.
const Trouble = {
  rec: new Core.Recovery(), on: false, want: false, why: '', timer: 0, tok: 0, waited: false,
  // the song or the page moved on: whatever was being tried is off
  clear() { clearTimeout(this.timer); this.tok++; this.on = this.waited = false; this.why = ''; },
  newSong(auto) { this.clear(); this.rec.song(); if (!auto) this.rec.chosen(); },
  failed(at, want) {
    if (this.on) return;
    this.on = true; this.want = want; startAt = at || null;
    this.check();
  },
  async check() {
    clearTimeout(this.timer);
    const id = Q.current, t = T(id), tok = ++this.tok;
    // a song on YouTube: whether this server answers says as well as anything whether there is a connection
    const says = Core.verdict(await ask1(t.preview ? '/livez' : `/stream/${t.id}`));
    if (tok !== this.tok || Q.current !== id) return;
    const d = this.rec.decide(says, !S.guest && !['aac', 'mp3'].includes(t.codec));
    if (d.act === 'wait') {
      if (!this.waited && this.want) toast('No connection. Playing goes on when it\'s back.');
      this.waited = true; this.why = 'wait';
      Q.playing = this.want;
      this.timer = setTimeout(() => this.check(), d.ms);
      Q.save();
      return drawNowPlaying();
    }
    const { waited, want } = this, at = P.time;
    if (d.act === 'signin') {
      this.why = 'signin'; this.want = Q.playing = false; Q.save();
      toast('You are signed out. Press play to sign in again.');
      return drawNowPlaying();
    }
    if (t.preview) {
      this.clear();
      if (waited) YTP.again(t.video_id, at, want);
      else if (t.radio) this.passOver(t, this.rec.decide('gone').act, want);   // not downloading, so nothing to wait for
      else YTP.refused();
      return drawNowPlaying();
    }
    this.clear();
    if (d.act === 'retry') openFile(streamUrl(t, this.rec.aac), at, want);
    else if (d.act === 'aac') openFile(streamUrl(t, true), at, want);
    else this.passOver(t, d.act, want);
    drawNowPlaying();
  },
  passOver(t, act, want) {
    if (!want) return;   // it only failed to load ahead of being played
    Plays.end('stopped');
    const id = act === 'skip' ? Q.forward() : null;
    if (id != null) { toast(`Couldn't play “${t.title}”; skipped`); Q.load(id, 0, true, true); return; }
    if (act === 'skip' && More.now(true, `Couldn't play “${t.title}”`)) return;
    toast(act === 'skip' ? `Couldn't play “${t.title}”` : 'Several songs in a row wouldn\'t play, so it stopped here.');
    audio.pause(); Q.playing = false; Q.save();
  },
  resume() {
    this.want = Q.playing = true; drawControls();
    // signed out: api() leads to the sign-in page and back
    if (this.why === 'signin') { Q.save(); api('/api/playlists').then(() => this.check(), () => {}); } else this.check();
  },
  hold() { this.want = Q.playing = false; audio.pause(); drawControls(); Q.save(); },
};
// What was heard, on its way to the server (core.js: Listen, Outbox). The owner's listening only: a guest's is not kept,
// and songs streamed from YouTube are not in the library to count for.
const Plays = {
  now: null, kept: 0, sending: false,
  box: new Core.Outbox({ get: () => store.get('plays', []), set: (v) => store.set('plays', v) }),
  tick() {
    const t = T(Q.current);
    if (S.guest || !t || t.preview) return;
    this.now ||= new Core.Listen({ id: uuid(), track: t.id, duration: t.duration, now: Date.now() });
    const counted = this.now.counts;
    this.now.tick(P.time, Date.now());
    if (!counted && this.now.counts) { t.plays++; t.last_played = Date.now() / 1000 | 0; this.keep(); this.send(); }
    else if (Date.now() - this.kept > 15000) this.keep();
  },
  // As it stands, in case the page is closed without another word.
  keep() { this.kept = Date.now(); if (this.now?.heard >= 2) this.box.put(this.now.entry('stopped')); },
  end(how) {
    const n = this.now; this.now = null;
    if (!n || n.heard < 2) return;   // leafing through the queue is not listening
    this.box.put(n.entry(how)); this.send();
  },
  async send(leaving = false) {
    if (S.guest !== false || (this.sending && !leaving)) return;
    this.sending = true;
    try {
      for (let batch; (batch = this.box.batch(100)).length;) {
        const plays = batch.map(({ started, ...p }) => ({ ...p, age: Math.max(0, (Date.now() - started) / 1000) }));
        const r = await fetch('/api/plays', { method: 'POST', keepalive: leaving, redirect: 'manual', headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ device_id: Device.browser, device: Device.name, plays }) });
        // refused as nonsense: it always will be. Anything else (no sign-in, a server in trouble) waits for next time
        if (!r.ok && ![400, 422].includes(r.status)) break;
        this.box.sent(batch);
        if (batch.length < 100) break;
      }
    } catch { /* offline: next time */ }
    this.sending = false;
  },
};
addEventListener('online', () => Plays.send());

// The queue the devices share (listening.rs). This one saves its queue there while it holds it; one that starts playing
// asks for it; "Continue here" takes it, and the device it was taken from stops at its next save.
const Shared = {
  holder: new Core.Holder(Device.id), timer: 0, last: 0, busy: false, again: false, sent: '', hidden: -1,
  soon() { clearTimeout(this.timer); this.timer = setTimeout(() => this.save(), 800); },
  beat() { if (Date.now() - this.last > 10000) this.save(); },
  async save(leaving = false) {
    // a paused device that doesn't hold it has nothing to say
    if (S.guest !== false || !Q.current || !(this.holder.held || Q.playing)) return;
    if (this.busy && !leaving) { this.again = true; return; }
    this.busy = true; this.last = Date.now();
    const t = T(Q.current), text = JSON.stringify(Q.snapshot());
    const body = { device: Device.id, name: Device.name, epoch: Math.max(0, this.holder.epoch), title: t?.title || '', artist: t?.artist || '', pos: P.time, playing: Q.playing && !leaving && !Trouble.why };
    try {
      let j = await this.put(this.holder.held && text !== this.sent ? { ...body, queue: JSON.parse(text) } : body, leaving);
      if (j?.need_queue) j = await this.put({ ...body, queue: JSON.parse(text) });
      if (j?.held) this.sent = text;
      if (j) this.see(j.session);
    } catch { /* offline: the next one */ }
    this.busy = false;
    if (this.again) { this.again = false; this.soon(); }
  },
  async put(body, leaving) {
    const r = await fetch('/api/session', { method: 'PUT', keepalive: !!leaving, redirect: 'manual', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    return r.ok ? r.json() : null;
  },
  see(session) {
    if (this.holder.see(session)) {
      const was = Q.playing;
      More.then = null;
      Plays.end('stopped');
      P.pause();
      if (was) toast(`Playing on ${session.name} now`);
    }
    this.draw();
  },
  async look() {
    if (S.guest !== false) return;
    try { const r = await fetch('/api/session', { redirect: 'manual' }); if (r.ok) this.see((await r.json()).session); } catch { /* offline */ }
  },
  async take() {
    try {
      const { session } = await api('/api/session/take', { body: { device: Device.id, name: Device.name } });
      const q = session.queue || {};
      P.pause(); Plays.end('stopped');
      this.holder.see(session); this.draw();
      // songs that landed since this page last looked
      if ([q.current, ...(q.ctx || [])].some((id) => typeof id === 'number' && !T(id))) await loadState();
      Q.restore({ ...q, time: session.pos }, true);
    } catch (e) { toast(e.message); }
  },
  // Offered while nothing plays here: the other device's song, for half a day after it was last heard of. Another tab
  // of this browser is only worth a word while it plays: paused, its queue is this one's too.
  draw() {
    const o = this.holder.other, box = $('elsewhere');
    const show = o && !Q.playing && o.epoch !== this.hidden && (o.playing || (o.age < 43200 && o.device.split('.')[0] !== Device.browser));
    box.hidden = !show;
    if (!show) return;
    box.replaceChildren(el('div', {}, el('b', { text: o.title || 'A queue' }), el('small', { text: `${o.playing ? 'Playing' : 'Paused'} on ${o.name}` })),
      el('button', { type: 'button', class: 'btn', id: 'take-over', text: 'Continue here', onclick: () => this.take() }),
      iconBtn('close', 'Dismiss', () => { this.hidden = o.epoch; this.draw(); }));
  },
};
document.addEventListener('visibilitychange', () => { if (!document.hidden && !Q.playing) Shared.look(); });

// A short request that never throws: its Response, or null when there was no answer within 10 s.
async function ask1(url) {
  const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 10000);
  try {
    const r = await fetch(url, { headers: { range: 'bytes=0-1' }, cache: 'no-store', redirect: 'manual', signal: ctl.signal });
    r.body?.cancel().catch(() => {});
    return r;
  } catch { return null; } finally { clearTimeout(timer); }
}
addEventListener('online', () => { if (Trouble.on && Trouble.why === 'wait') Trouble.check(); });
// A connection that dies quietly gives no error for minutes: a song that was playing and has stood still for 15 s
// without data is in trouble too. One that has not started yet may be waiting for its AAC copy to be made.
let moved = { at: null, when: 0 };
setInterval(() => {
  if (!P.yt && !Trouble.on && Q.playing && !audio.paused && moved.at != null && audio.readyState < 3 && Date.now() - moved.when > 15000) Trouble.failed(P.time, true);
}, 3000);

// The next song, loaded ahead into the idle <audio> element once the current one is well under
// way (not at once: it would compete with the song just started). Songs still on YouTube are not.
const NEXT = { el: AUDIOS[1], id: null, after: 0 };   // after: not tried again before, once it failed
function preloadNext() {
  const id = Q.following(), t = id == null ? null : T(id);
  if (!t || t.preview) {
    if (NEXT.id != null) { NEXT.el.removeAttribute('src'); NEXT.el.load(); NEXT.id = null; }
    return;
  }
  if (NEXT.id === t.id || Date.now() < NEXT.after) return;
  NEXT.id = t.id; NEXT.el.src = streamUrl(t); NEXT.el.load();
}

// Where songs play from copies the server makes (streamUrl), the next few are asked for while this one plays: a copy takes
// seconds to make, and a locked iPhone that falls silent meanwhile puts the page to sleep.
const Copies = {
  key: '', after: 0,
  async ahead() {
    if (S.guest || Date.now() < this.after) return;
    const urls = Q.ahead(3).map(T).filter((t) => t && !t.preview).map((t) => streamUrl(t)).filter((u) => u.includes('?'));
    const key = urls.join(' ');
    if (key === this.key) return;
    this.key = key;
    for (const u of urls) {
      try {
        const r = await fetch(u, { headers: { range: 'bytes=0-1' }, cache: 'no-store', redirect: 'manual' });
        r.body?.cancel().catch(() => {});
        if (!r.ok) throw new Error(r.status);
      } catch { if (this.key === key) { this.key = ''; this.after = Date.now() + 15000; } return; }
      if (this.key !== key) return;
    }
  },
};
// WebKit lets an <audio> element play only once a tap has started or loaded it, and "Continue here" or a mix starts
// playing after the server answered, when the tap is over. So the first tap anywhere loads both.
addEventListener('click', function first(e) {
  if (!e.isTrusted) return;
  removeEventListener('click', first, true);
  for (const a of AUDIOS) {
    if (!a.getAttribute('src')) { a.load(); continue; }
    if (a !== audio || !a.paused || P.yt || Trouble.on) continue;
    const at = P.time;
    a.load();
    startAt = at || null;   // load() goes back to the beginning
  }
}, true);

// volume: perceptual curve, and loudness levelling towards -14 LUFS (only ever turns down)
// iPhones ignore audio.volume (the side buttons set the loudness): there the slider isn't shown, and the server does the
// levelling (streamUrl). WebKit says so with a selector since iOS 15.4. Without it the volume reads back as set at first,
// and is 1 again in the next task: volumeKnown is the wait for that, before the first song is opened.
let volumeWorks = true;
const fixedVolume = () => { volumeWorks = false; document.documentElement.classList.add('fixed-volume'); };
const volumeKnown = (async () => {
  const a = document.createElement('audio');
  try { if (a.matches(':volume-locked')) return fixedVolume(); } catch { /* a browser without it */ }
  a.volume = 0.5;
  await new Promise((r) => setTimeout(r, 100));
  if (a.volume !== 0.5) fixedVolume();
})();
let volume = store.get('volume', 0.8), muted = false;
function gainFor(t) {
  if (!S.normalize || !t || t.loudness == null) return 1;
  return Math.min(1, Math.pow(10, (-14 - t.loudness) / 20));
}
function applyVolume() {
  const v = muted ? 0 : Math.min(1, volume * volume * gainFor(T(Q.current)));
  audio.volume = v; YTP.volume(v);
  const r = $('volume'); r.value = Math.round(volume * 100); r.style.setProperty('--p', `${muted ? 0 : volume * 100}%`);
  setIcon($('mute'), muted || volume === 0 ? 'mute' : volume < 0.5 ? 'volumeLow' : 'volume');
}
$('volume').addEventListener('input', (e) => { volume = e.target.value / 100; muted = false; applyVolume(); store.set('volume', volume); });
$('mute').addEventListener('click', () => { muted = !muted; applyVolume(); });

function onPlay() { Q.playing = true; More.then = null; drawControls(); markPlaying(); Shared.soon(); Shared.draw(); }
function onPause() { Q.playing = false; if (!More.then?.auto) More.then = null; drawControls(); markPlaying(); Q.save(); Shared.draw(); }
// Both elements get every listener; only the one playing (`audio`) counts.
const onAudio = (type, fn) => AUDIOS.forEach((a) => a.addEventListener(type, (e) => { if (e.currentTarget === audio) fn(e); }));
// Jumps, pauses and stalls: nothing is heard until the next tick, and the wait for data starts anew.
for (const type of ['seeking', 'pause', 'waiting']) onAudio(type, () => Plays.now?.broke());
for (const type of ['play', 'seeked']) onAudio(type, () => { moved.when = Date.now(); });
onAudio('seeked', () => { if (!P.yt && Q.playing) Shared.soon(); });   // "Continue here" elsewhere starts from the new place
onAudio('play', () => { if (!P.yt) onPlay(); });
onAudio('pause', () => {
  if (P.yt) return;
  if (!Trouble.on) onPause();
  else if (Trouble.want && !audio.error && !audio.ended) Trouble.hold();   // the system's (headphones pulled out), not ours
});
onAudio('ended', () => { if (!P.yt) { Plays.end('finished'); Q.next(true); } });
// a song loaded ahead that fails is simply not used
AUDIOS.forEach((a) => a.addEventListener('error', () => { if (a === NEXT.el) { NEXT.id = null; NEXT.after = Date.now() + 15000; } }));
onAudio('error', () => {
  if (!T(Q.current) || P.yt || !audio.getAttribute('src')) return;
  Trouble.failed(P.time, Q.playing || !audio.paused);
});
onAudio('loadedmetadata', () => { if (!P.yt && startAt != null) { audio.currentTime = startAt; startAt = null; } });
let lastSave = 0;
function onTime() {
  drawProgress();
  const t = T(Q.current);
  if (Date.now() - lastSave > 5000) { lastSave = Date.now(); Q.save(true); }
  Shared.beat();
  if (t && !t.preview && P.time > 15) preloadNext();
  if (t && P.time > 1) { More.look(); Copies.ahead(); }
  syncLyrics();
}
onAudio('timeupdate', () => {
  if (P.yt) return;
  const at = audio.currentTime;
  if (!audio.paused && !audio.seeking && audio.readyState > 2 && at !== moved.at) {
    moved = { at, when: Date.now() };
    Trouble.rec.playing(at);
    Plays.tick();
    // it stood still, and came back by itself while the server was being asked
    if (Trouble.on && !audio.error) { Trouble.clear(); startAt = null; drawNowPlaying(); }
  }
  onTime();
});
onAudio('durationchange', () => { if (!P.yt) drawProgress(); });
addEventListener('pagehide', () => { Q.save(true); Plays.keep(); Plays.send(true); Shared.save(true); });

let seeking = false;
for (const id of ['seek', 'full-seek']) {
  const r = $(id);
  r.addEventListener('input', () => { seeking = true; const d = P.duration || T(Q.current)?.duration || 0; r.style.setProperty('--p', `${r.value / 10}%`); $(id === 'seek' ? 't-now' : 'full-now').textContent = dur((r.value / 1000) * d); });
  r.addEventListener('change', () => { const d = P.duration; if (d) P.time = (r.value / 1000) * d; seeking = false; });
}
function drawProgress() {
  const d = P.duration || T(Q.current)?.duration || 0, c = P.time;
  const p = d ? (c / d) * 100 : 0;
  if (!seeking) {
    for (const id of ['seek', 'full-seek']) { const r = $(id); r.value = Math.round(p * 10); r.style.setProperty('--p', `${p}%`); }
    $('t-now').textContent = $('full-now').textContent = dur(c);
  }
  $('t-total').textContent = $('full-total').textContent = dur(d);
  $('mini-progress').style.width = `${p}%`;
  if ('mediaSession' in navigator && d && navigator.mediaSession.setPositionState) {
    try { navigator.mediaSession.setPositionState({ duration: d, position: Math.min(c, d), playbackRate: 1 }); } catch { /* */ }
  }
}
function drawControls() {
  for (const p of ['', 'full-']) {
    const pp = $(p + 'pp'); setIcon(pp, Q.playing ? 'pause' : 'play'); pp.title = Q.playing ? 'Pause' : 'Play';
    const sh = $(p + 'shuffle'); setIcon(sh, 'shuffle'); sh.classList.toggle('on', Q.shuffle);
    const rp = $(p + 'repeat'); setIcon(rp, Q.repeat === 'one' ? 'repeat1' : 'repeat'); rp.classList.toggle('on', Q.repeat !== 'off');
    rp.title = { off: 'Repeat', all: 'Repeat all', one: 'Repeat one' }[Q.repeat];
    setIcon($(p + 'prev'), 'prev'); setIcon($(p + 'next'), 'next');
  }
  $('keep').checked = Q.keep;
  if ('mediaSession' in navigator) navigator.mediaSession.playbackState = Q.playing ? 'playing' : 'paused';
}
function drawNowPlaying() {
  const t = T(Q.current);
  const np = $('np');
  $('player').classList.toggle('idle', !t);
  document.body.classList.toggle('idle', !t);
  if (!t) {
    np.replaceChildren(); $('quality').hidden = true;
    document.title = 'Music'; drawControls(); return;
  }
  const openFull = () => { if (TV.on || matchMedia('(max-width: 760px)').matches) openFullPlayer(); else if (t.album && !t.preview) location.hash = `#/album/${encodeURIComponent(albumKey(t))}`; };
  redraw(np,
    el('div', { onclick: openFull, 'data-tv-focus': true }, cover(t)),
    el('div', { class: 'np-text', 'data-tv-skip': true, onclick: (e) => { if (!e.target.closest('a')) openFull(); } },
      el('b', {}, t.album && !t.preview ? el('a', { href: `#/album/${encodeURIComponent(albumKey(t))}`, text: t.title }) : t.title),
      Trouble.why === 'wait' ? el('small', { text: 'Waiting for the connection' }) : el('small', {}, artistLinks(t.artist))),
    t.preview ? (t.radio && !S.guest ? iconBtn('download', 'Download to your library', () => { t.radio = false; fetchNow(t); drawNowPlaying(); toast(`Downloading “${t.title}”`); }) : null)
      : iconBtn(t.liked ? 'heartFill' : 'heart', t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', () => like(t), t.liked ? 'liked' : ''),
  );
  const q = $('quality'); q.hidden = false;
  if (Trouble.why === 'wait') { q.textContent = 'No connection'; q.title = 'Carries on from the same spot when the connection is back'; }
  else if (t.preview) {
    q.textContent = Q.waiting ? 'Downloading…' : 'YouTube';
    q.title = Q.waiting ? 'Plays as soon as the download finishes' : t.radio ? 'Streaming from YouTube; download it to keep it'
      : 'Streaming from YouTube while it downloads; switches to your copy when it lands';
  } else { q.textContent = quality(t); q.title = `Stored as ${quality(t)}${t.loudness != null ? ` · ${t.loudness} LUFS` : ''}`; }
  drawLyrics();
  $('full-quality').textContent = q.textContent;
  document.title = `${t.title} · ${t.artist || 'Music'}`;
  const player = $('player'); player.style.removeProperty('--tint'); tint(player, t.cover ? t.id : null);
  drawFull();
  drawControls();
  if ('mediaSession' in navigator) {
    navigator.mediaSession.metadata = new MediaMetadata({
      title: t.title, artist: t.artist, album: t.album,
      artwork: t.preview ? (t.art ? [{ src: t.art }] : []) : t.cover ? [{ src: `/cover/${t.id}`, sizes: '1200x1200', type: 'image/jpeg' }] : [],
    });
  }
}
function drawFull() {
  const t = T(Q.current); if (!t) return;
  $('full-art').replaceChildren(cover(t));
  $('full-title').replaceChildren(el('b', { text: t.title }), el('small', { text: t.artist }));
  const lk = $('full-like'); setIcon(lk, t.liked ? 'heartFill' : 'heart'); lk.classList.toggle('liked', t.liked); lk.hidden = !!t.preview;
  $('full-context').textContent = (Q.index >= Q.own && Q.ctx[Q.index] === Q.current ? 'Similar songs' : Q.label) || 'Now playing';
  const f = $('full'); f.style.removeProperty('--tint'); tint(f, t.cover ? t.id : null);
}
function openFullPlayer() { drawFull(); $('full').hidden = false; history.pushState({ full: true }, ''); if (TV.on) $('full-pp').focus(); }
function closeFullPlayer() { if (!$('full').hidden) { $('full').hidden = true; if (history.state?.full) history.back(); } }
addEventListener('popstate', () => {
  if ($('full').hidden) return;
  $('full').hidden = true;
  if (TV.on) $('np').firstElementChild?.focus();
});
$('full-close').append(icon('down')); $('full-close').onclick = closeFullPlayer;
$('full-more').append(icon('more')); $('full-more').onclick = (e) => { const t = T(Q.current); if (t && !t.preview) trackMenu(e, t); };
$('full-like').onclick = () => { const t = T(Q.current); if (t && !t.preview) like(t).then(drawFull); };
$('full-queue').append(icon('queue')); $('full-queue').onclick = () => { closeFullPlayer(); toggleQueue(true); };
$('full-lyrics').append(icon('mic')); $('full-lyrics').onclick = () => { closeFullPlayer(); toggleLyrics(true); };
for (const p of ['', 'full-']) {
  $(p + 'pp').onclick = () => Q.toggle();
  $(p + 'next').onclick = () => Q.next();
  $(p + 'prev').onclick = () => Q.prev();
  $(p + 'shuffle').onclick = () => Q.setShuffle(!Q.shuffle);
  $(p + 'repeat').onclick = () => Q.cycleRepeat();
}
if ('mediaSession' in navigator) {
  const ms = navigator.mediaSession;
  ms.setActionHandler('play', () => P.play());
  ms.setActionHandler('pause', () => P.pause());
  ms.setActionHandler('nexttrack', () => Q.next());
  ms.setActionHandler('previoustrack', () => Q.prev());
  try { ms.setActionHandler('seekto', (d) => { P.time = d.seekTime; }); } catch { /* */ }
}
function markPlaying() {
  if (['library', 'liked', 'playlist', 'album', 'artist', 'home', 'search', 'remote-album', 'mix', 'history'].includes(route().name)) rerender(true);
}

// queue panel (it and the lyrics panel share the place beside the page: one at a time)
function toggleQueue(force) {
  const q = $('queue'); q.hidden = force === undefined ? !q.hidden : !force;
  $('queue-btn').classList.toggle('on', !q.hidden);
  if (!q.hidden && !$('lyrics').hidden) toggleLyrics(false);
  drawQueue();
}

// lyrics panel: LRCLIB's lyrics for the song playing, through the server (/api/lyrics), the
// current line lit and kept in view when they are time-synced; a click on a line seeks to it.
const L = { key: null, data: null, lines: [], at: -1, loading: false, error: null };
function toggleLyrics(force) {
  const p = $('lyrics'); p.hidden = force === undefined ? !p.hidden : !force;
  $('lyrics-btn').classList.toggle('on', !p.hidden);
  if (!p.hidden && !$('queue').hidden) toggleQueue(false);
  drawLyrics();
}
$('lyrics-btn').append(icon('mic')); $('lyrics-btn').onclick = () => toggleLyrics();
$('lyrics-close').append(icon('close')); $('lyrics-close').onclick = () => toggleLyrics(false);
// "[01:02.50]line" (a line may carry several times) -> [{ t: seconds, text }], in time order
function parseLrc(text) {
  const out = [];
  for (const line of (text || '').split(/\r?\n/)) {
    const stamps = [...line.matchAll(/\[(\d+):(\d+(?:\.\d+)?)\]/g)];
    const words = line.replace(/\[[^\]]*\]/g, '').trim();
    for (const s of stamps) out.push({ t: Number(s[1]) * 60 + Number(s[2]), text: words });
  }
  return out.sort((a, b) => a.t - b.t);
}
async function loadLyrics(t) {
  const key = `${t.artist}\n${t.title}\n${Math.round(t.duration || 0)}`;
  if (L.key === key) return;
  Object.assign(L, { key, data: null, lines: [], at: -1, loading: true, error: null });
  try {
    const q = new URLSearchParams({ artist: t.artist || '', title: t.title, album: t.album || '', duration: String(Math.round(t.duration || 0)) });
    const d = await api(`/api/lyrics?${q}`);
    if (L.key !== key) return;
    L.data = d; L.lines = parseLrc(d.synced);
  } catch (e) { if (L.key === key) L.error = e.message; }
  if (L.key === key) { L.loading = false; drawLyrics(); }
}
function drawLyrics() {
  if ($('lyrics').hidden) return;
  const body = $('lyrics-body'), t = T(Q.current);
  if (!t) return body.replaceChildren(el('p', { class: 'hint', text: 'Nothing playing' }));
  loadLyrics(t);
  if (L.loading) return body.replaceChildren(el('div', { class: 'empty' }, icon('spinner', 'spin')));
  if (L.error) return body.replaceChildren(el('p', { class: 'hint', text: `Couldn't load lyrics: ${L.error}` }));
  const d = L.data; if (!d) return;
  if (!d.found) return body.replaceChildren(el('p', { class: 'hint', text: 'No lyrics found for this song.' }));
  if (L.lines.length) {
    L.at = -1;
    body.replaceChildren(...L.lines.map((l) => el('p', { class: 'ly', 'data-tv-focus': true, text: l.text || '…', onclick: () => { P.time = l.t; } })));
    syncLyrics();
  } else if (d.plain) body.replaceChildren(el('p', { class: 'ly-plain', text: d.plain }));
  else body.replaceChildren(el('p', { class: 'hint', text: 'Instrumental' }));
}
function syncLyrics() {
  if (!L.lines.length || $('lyrics').hidden) return;
  const now = P.time + 0.3;
  let i = -1;
  while (i + 1 < L.lines.length && L.lines[i + 1].t <= now) i++;
  if (i === L.at) return;
  const body = $('lyrics-body');
  body.children[L.at]?.classList.remove('on');
  L.at = i;
  const line = body.children[i];
  if (!line) return;
  line.classList.add('on');
  body.scrollTo({ top: line.offsetTop - body.clientHeight / 2 + line.offsetHeight / 2, behavior: 'smooth' });
}
$('queue-btn').append(icon('queue')); $('queue-btn').onclick = () => toggleQueue();
$('queue-close').append(icon('close')); $('queue-close').onclick = () => toggleQueue(false);
$('keep').onchange = (e) => Q.switchKeep(e.target.checked);
function drawQueue() {
  if ($('queue').hidden) return;
  const list = $('queue-list');
  const item = (id, onplay, onremove, now) => {
    const t = T(id); if (!t) return null;
    return el('div', { class: `qi ${now ? 'now' : ''}`, 'data-tv-focus': true, onclick: onplay, oncontextmenu: (e) => { if (!t.preview) trackMenu(e, t); } }, cover(t),
      el('div', {}, el('b', { text: t.title }), el('small', { text: t.artist })),
      onremove ? el('div', { class: 'acts', 'data-tv-skip': true }, iconBtn('close', 'Remove from queue', onremove)) : el('span'));
  };
  const from = Q.index + 1, rest = Q.ctx.slice(from, Math.min(from + 60, Q.end)), own = Math.max(0, Q.own - from);
  const row = (id, i) => item(id, () => Q.load(Q.jumpList(i)), () => { Q.dropList(i); drawQueue(); Q.save(); });
  redraw(list, ...[
    el('h3', { text: 'Now playing' }), Q.current ? item(Q.current, () => Q.toggle(), null, true) : el('p', { class: 'hint', text: 'Nothing playing' }),
    Q.upNext.length ? [el('h3', { text: 'Next in queue' }), Q.upNext.map((id, i) => item(id, () => Q.load(Q.jumpNext(i)), () => { Q.dropNext(i); drawQueue(); Q.save(); }))] : null,
    rest.length && own ? [el('h3', { text: `Next from ${Q.label || 'list'}` }), rest.slice(0, own).map(row)] : null,
    rest.length > own ? [el('h3', { text: 'Similar songs' }), rest.slice(own).map((id, i) => row(id, own + i))] : null,
  ].flat(3).filter(Boolean));
}

// keyboard
addEventListener('keydown', (e) => {
  if (e.target.closest('input, textarea, select, dialog') || e.ctrlKey && !['ArrowRight', 'ArrowLeft'].includes(e.key) || e.metaKey) return;
  if (e.key === ' ') { e.preventDefault(); Q.toggle(); }
  else if (e.key === 'ArrowRight' && (e.ctrlKey || e.altKey)) Q.next();
  else if (e.key === 'ArrowLeft' && (e.ctrlKey || e.altKey)) Q.prev();
  else if (e.key === 'ArrowRight' && e.shiftKey) P.time += 10;
  else if (e.key === 'ArrowLeft' && e.shiftKey) P.time = Math.max(0, P.time - 10);
  else if (e.key === '/') { e.preventDefault(); location.hash = '#/search'; setTimeout(() => searchInput?.focus()); }
  else if (e.key === 'Escape') { closeMenu(); closeFullPlayer(); }
  else if (e.key === 'l' && !e.altKey) toggleLyrics();
});

// A TV's remote. tv.js moves between things and handles Back; here: a row's own buttons (right from the row, left back
// to it), the seek bar in steps of 10 s, and the media keys (tv.js only knows about video).
if (TV.on) {
  TV.noAutoFocus = true;   // the first focus is placed when the view is drawn
  const first = TV.focusFirst;
  // the view's own play button or first card, not the first link of the sidebar
  TV.focusFirst = () => {
    if ($('full').hidden && !openMenuEl && !$('dialog').open) {
      const n = $('view').querySelector('.play-big:not(.card-play):not(:disabled), .search-box input, [data-tv-focus], .tr[tabindex], button');
      if (n) { n.focus({ preventScroll: true }); return; }
    }
    first();
  };
  const KEYS = { MediaPlayPause: 'toggle', 179: 'toggle', 10252: 'toggle', MediaPlay: 'play', 415: 'play', MediaPause: 'pause', 19: 'pause', MediaStop: 'pause', 413: 'pause',
    MediaTrackNext: 'next', 176: 'next', 10233: 'next', MediaTrackPrevious: 'prev', 177: 'prev', 10232: 'prev', MediaFastForward: 'ahead', 417: 'ahead', MediaRewind: 'back', 412: 'back' };
  const seekBy = (d) => { P.time = Math.max(0, Math.min((P.duration || 0) - 1, P.time + d)); drawProgress(); };
  const DO = { toggle: () => Q.toggle(), play: () => P.play(), pause: () => P.pause(), next: () => Q.next(), prev: () => Q.prev(), ahead: () => seekBy(10), back: () => seekBy(-10) };
  document.addEventListener('keydown', (e) => {
    const act = KEYS[e.key] || KEYS[e.keyCode];
    if (act) { e.preventDefault(); if (Q.current) DO[act](); return; }
    const right = e.key === 'ArrowRight', left = e.key === 'ArrowLeft';
    if (['seek', 'full-seek'].includes(e.target.id)) { if (right || left) { e.preventDefault(); seekBy(right ? 10 : -10); } return; }
    const row = e.target.closest?.('.tr[tabindex], .qi[tabindex]');
    if (!row || !e.key.startsWith('Arrow')) return;
    const own = [...row.querySelectorAll('.acts button')], i = own.indexOf(e.target);
    const to = right ? own[i + 1] : left && i >= 0 ? own[i - 1] || row : null;
    if (to) { e.preventDefault(); to.focus({ preventScroll: true }); } else if (i >= 0) row.focus({ preventScroll: true });   // tv.js goes on from the row
  });
}

// ---------------------------------------------------------------- sidebar ----
const NAV = { home: ['home', 'Home'], search: ['search', 'Search'], library: ['library', 'Your Library'], liked: ['heart', 'Liked Songs'], downloads: ['download', 'Downloads'] };
for (const a of document.querySelectorAll('[data-nav]')) {
  const [ic, label] = NAV[a.dataset.nav];
  const short = { library: 'Library' }[a.dataset.nav] || label;
  a.append(icon(ic), el('span', { text: a.closest('.tabbar') ? short : label }));
  if (a.dataset.nav === 'downloads') a.append(el('span', { class: 'badge' }));
}
$('new-playlist').append(icon('plus'));
$('new-playlist').onclick = () => newPlaylist();
function drawSidebar() {
  const r = route();
  const liked = [...S.tracks.values()].filter((t) => t.liked).length;
  const links = [
    el('a', { href: '#/liked', class: r.name === 'liked' ? 'on' : '' }, likedArt(), el('div', {}, el('b', { text: 'Liked Songs' }), el('small', { text: plural(liked, 'song') }))),
    ...S.playlists.map((p) => {
      const a = el('a', { href: `#/playlist/${p.id}`, class: r.name === 'playlist' && +r.arg === p.id ? 'on' : '' }, mosaic(p.covers),
        el('div', {}, el('b', { text: p.name }), el('small', { text: `Playlist · ${plural(p.count, 'song')}` })));
      a.addEventListener('dragover', (e) => { if (!S.guest && e.dataTransfer.types.includes('text/x-music-tracks')) { e.preventDefault(); a.classList.add('drop'); } });
      a.addEventListener('dragleave', () => a.classList.remove('drop'));
      a.addEventListener('drop', (e) => { e.preventDefault(); a.classList.remove('drop'); try { addToPlaylist(p.id, JSON.parse(e.dataTransfer.getData('text/x-music-tracks'))); } catch { /* */ } });
      return a;
    }),
  ];
  redraw($('playlist-links'), ...links);
  for (const a of document.querySelectorAll('[data-nav]')) a.classList.toggle('on', a.dataset.nav === r.name || (a.dataset.nav === 'search' && r.name === 'remote-album'));
}

// ----------------------------------------------------------------- routes ----
function route() {
  const h = location.hash.replace(/^#\/?/, '');
  const [path, query] = h.split('?');
  const [name, ...rest] = path.split('/');
  return { name: name || 'home', arg: rest.length ? decodeURIComponent(rest.join('/')) : '', params: new URLSearchParams(query || '') };
}
const scrolls = new Map(), places = new Map();
let currentHash = null;
function render(soft = false) {
  if (!S.loaded) return;
  const r = route();
  const main = $('main');
  if (!soft && currentHash !== null) {
    scrolls.set(currentHash, main.scrollTop);
    if (TV.on) places.set(currentHash, placeOf(document.activeElement, $('view')));   // Back returns to the same card
  }
  const view = { home: viewHome, search: viewSearch, library: viewLibrary, liked: viewLiked, downloads: viewDownloads, playlist: viewPlaylist,
    album: viewAlbum, artist: viewArtist, 'remote-album': viewRemoteAlbum, scan: viewScan, duplicates: viewDuplicates, mix: viewMix, history: viewHistory }[r.name] || viewHome;
  const v = $('view');
  const top = main.scrollTop;
  const active = document.activeElement;
  const sel = active && 'selectionStart' in active ? [active.selectionStart, active.selectionEnd] : null;
  const node = view(r);
  if (node) {
    const back = soft ? placeOf(active, v) : places.get(location.hash);
    v.className = 'view'; v.replaceChildren(...[node].flat());
    if (v.querySelector('.hero')) v.classList.add('has-hero');
    back?.()?.focus({ preventScroll: true });
    if (TV.on && !soft && document.activeElement === document.body) TV.focusFirst();
  }
  if (active && active !== document.body && active.isConnected && document.activeElement !== active) {
    active.focus({ preventScroll: true });
    if (sel) try { active.setSelectionRange(sel[0], sel[1]); } catch { /* */ }
  }
  if (soft) main.scrollTop = top;
  else if (currentHash !== location.hash) main.scrollTop = scrolls.get(location.hash) || 0;
  currentHash = location.hash;
  drawSidebar();
  drawOffline();
}
const rerender = (soft = true) => render(soft);
addEventListener('hashchange', () => {
  closeMenu();
  if (window.innerWidth <= 1100) { toggleQueue(false); toggleLyrics(false); }
  if (route().name === 'scan') scanState.loaded = false;   // the latest report each time the page opens
  render();
  if (route().name === 'downloads') poll();
  if (route().name === 'history') loadHistory();
});

// ----------------------------------------------------------------- views -----
function greeting() {
  const h = new Date().getHours();
  return h < 5 ? 'Good night' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
}
function albumCard(a) {
  const ids = a.tracks.map((t) => t.id);
  return el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = `#/album/${encodeURIComponent(a.key)}`; } }, cover(a.cover),
    el('button', { type: 'button', class: 'play-big card-play', 'aria-label': `Play ${a.title}`, onclick: (e) => { e.stopPropagation(); Q.playList(ids, 0, a.title, `#/album/${encodeURIComponent(a.key)}`); } }, icon('play')),
    el('div', {}, el('b', { text: a.title }), el('small', { text: [a.year, a.artist].filter(Boolean).join(' · ') })));
}
function playlistCard(p) {
  return el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = `#/playlist/${p.id}`; } }, mosaic(p.covers),
    el('div', {}, el('b', { text: p.name }), el('small', { text: plural(p.count, 'song') })));
}
function emptyLibrary() {
  return el('div', { class: 'empty' }, icon('music'), el('h2', { text: 'Your library is empty' }),
    el('p', { text: 'Search for songs and albums, paste a YouTube, SoundCloud, Bandcamp, Spotify or Deezer link, or drop your own files here.' }),
    el('div', { class: 'row-flex' }, el('a', { class: 'btn accent', href: '#/search' }, icon('search'), 'Find music'),
      el('button', { class: 'btn ghost owner-only', type: 'button', onclick: () => $('file-input').click() }, icon('upload'), 'Upload files')));
}
function viewHome() {
  const all = [...S.tracks.values()];
  const out = [el('div', { class: 'section-head' }, el('h1', { text: greeting(), style: { 'font-size': '1.8em' } }))];
  if (!all.length) return [...out, emptyLibrary()];
  const tiles = [el('div', { class: 'tile', 'data-tv-focus': true, onclick: () => { location.hash = '#/liked'; } }, likedArt(), el('span', { text: 'Liked Songs' })),
    ...S.playlists.slice(0, 7).map((p) => el('div', { class: 'tile', 'data-tv-focus': true, onclick: () => { location.hash = `#/playlist/${p.id}`; } }, mosaic(p.covers), el('span', { text: p.name })))];
  out.push(el('div', { class: 'tiles' }, tiles));
  const recentAlbums = albums().sort((a, b) => b.added - a.added).slice(0, 12);
  if (recentAlbums.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Recently added' }), el('a', { href: '#/library?tab=albums', text: 'Show all' })), el('div', { class: 'cards' }, recentAlbums.map(albumCard)));
  const recent = all.filter((t) => t.last_played).sort((a, b) => b.last_played - a.last_played).slice(0, 8);
  const mixes = S.guest ? [] : Mixes.list();
  if (mixes.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Your mixes' })), el('div', { class: 'cards' }, mixes.map(mixCard)));
  if (recent.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Recently played' }), S.guest ? null : el('a', { href: '#/history', text: 'Listening history' })), trackList(recent, { label: 'Recently played', href: '#/home', showAdded: false }));
  const top = all.filter((t) => t.plays > 0).sort((a, b) => b.plays - a.plays).slice(0, 8);
  if (top.length >= 3) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Your most played' })), trackList(top, { label: 'Most played', href: '#/home#top' }));
  const singles = all.filter((t) => !t.album).slice(0, 8);
  if (singles.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Singles' })), trackList(singles, { label: 'Singles', href: '#/home#singles', showAlbum: false }));
  const secs = all.reduce((a, t) => a + t.duration, 0);
  out.push(el('div', { class: 'stats' }, el('span', {}, el('b', { text: all.length }), ' songs'), el('span', {}, el('b', { text: albums().length }), ' albums'),
    el('span', {}, el('b', { text: longDur(secs) })), el('span', {}, el('b', { text: bytes(S.libBytes) }), ' on disk'),
    el('span', { title: S.libraryPath, text: 'Stored as the original stream, never re-encoded' })));
  return out;
}

// mixes: made by the server from what was really played (mixes.rs has the rules); each song says why it is there
const Mixes = {
  data: null, at: 0,
  // What is known now; asks again when that is over half an hour old.
  list() {
    if (Date.now() - this.at > 1800000) {
      this.at = Date.now();
      api('/api/mixes').then((j) => { this.data = j.mixes; if (['home', 'mix'].includes(route().name)) rerender(); }).catch(() => { this.data ||= []; });
    }
    return (this.data || []).map((m) => ({ ...m, songs: m.songs.filter((x) => T(x.id)) })).filter((m) => m.songs.length);
  },
};
const mixHref = (m) => `#/mix/${encodeURIComponent(m.key)}`;
const mixArt = (m) => mosaic(m.songs.map((x) => x.id).filter((id) => T(id).cover).slice(0, 4));
function mixCard(m) {
  return el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = mixHref(m); } }, mixArt(m),
    el('button', { type: 'button', class: 'play-big card-play', 'aria-label': `Play ${m.name}`, onclick: (e) => { e.stopPropagation(); Q.playList(m.songs.map((x) => x.id), 0, m.name, mixHref(m)); } }, icon('play')),
    el('div', {}, el('b', { text: m.name }), el('small', { text: m.note, title: m.note })));
}
function viewMix(r) {
  if (S.guest) return el('p', { class: 'hint', text: 'Mix not found.' });
  const m = Mixes.list().find((x) => x.key === r.arg);
  if (!m) return Mixes.data ? el('p', { class: 'hint', text: 'This mix has too few songs at the moment.' }) : el('div', { class: 'empty' }, icon('spinner', 'spin'));
  const list = m.songs.map((x) => T(x.id)), ids = list.map((t) => t.id), href = mixHref(m);
  return [hero({ art: mixArt(m), kind: 'Mix', title: m.name, tintId: ids.find((id) => T(id).cover),
    meta: [el('span', { text: `${m.note} · ${plural(list.length, 'song')}, ${longDur(list.reduce((a, t) => a + t.duration, 0))}` })] }),
  playActions(ids, m.name, href),
  trackList(list, { label: m.name, href, why: new Map(m.songs.map((x) => [x.id, x.why])) })];
}

// listening history: a look back over a period, and every play, newest first
const H = { days: 30, look: null, plays: [], more: false, error: null, seq: 0 };
async function loadHistory() {
  const seq = ++H.seq;
  Object.assign(H, { look: null, error: null });
  await Plays.send();   // what was just heard here belongs in it
  try {
    const [look, first] = await Promise.all([api(`/api/lookback?days=${H.days}`), api('/api/history')]);
    if (seq === H.seq) Object.assign(H, { look, plays: first.plays, more: first.more });
  } catch (e) { if (seq === H.seq) H.error = e.message; }
  if (seq === H.seq && route().name === 'history') rerender();
}
async function moreHistory(e) {
  e.currentTarget.disabled = true;
  const last = H.plays[H.plays.length - 1], seq = H.seq;
  try {
    const j = await api(`/api/history?before=${last.started_at}&before_id=${encodeURIComponent(last.id)}`);
    if (seq === H.seq) { H.plays.push(...j.plays); H.more = j.more; }
  } catch (err) { toast(err.message); }
  rerender();
}
function viewHistory() {
  if (S.guest) return el('p', { class: 'hint', text: 'Guest links have no listening history.' });
  const out = [el('div', { class: 'row-flex' }, el('h1', { text: 'Listening history', style: { 'font-size': '1.5em' } }), el('span', { class: 'spacer' }),
    el('div', { class: 'seg' }, [[7, 'Week'], [30, 'Month'], [365, 'Year'], [0, 'All']].map(([d, label]) =>
      el('button', { type: 'button', class: H.days === d ? 'on' : '', text: label, onclick: () => { H.days = d; loadHistory(); rerender(); } }))))];
  if (H.error) return [...out, el('p', { class: 'hint', text: `Couldn't load it: ${H.error}` })];
  const l = H.look;
  if (!l) return [...out, el('div', { class: 'empty' }, icon('spinner', 'spin'))];
  if (!l.since) return [...out, el('p', { class: 'hint', text: 'Nothing here yet: songs played from now on are listed with when, where and how long.' })];
  const day = (at) => new Date(at * 1000).toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
  out.push(el('div', { class: 'stats' }, el('span', {}, el('b', { text: longDur(l.seconds) }), ' listened'), el('span', {}, el('b', { text: l.plays }), l.plays === 1 ? ' play' : ' plays'),
    el('span', {}, el('b', { text: l.songs }), l.songs === 1 ? ' song' : ' different songs'), el('span', {}, el('b', { text: l.skipped }), ' skipped'), el('span', { text: `kept since ${day(l.since)}` })));
  const row = (o) => {
    const t = T(o.track_id);
    const play = () => { if (t) Q.playList([t.id], 0, t.title, '#/history'); };
    return el('div', { class: `tr ${t && Q.current === t.id ? 'playing' : ''} ${t ? '' : 'unavailable'}`, tabindex: t ? '0' : null, title: t ? null : 'No longer in your library', ondblclick: play,
      onclick: (e) => { if (matchMedia('(max-width: 760px)').matches && !e.target.closest('a,button')) play(); }, onkeydown: (e) => { if (e.key === 'Enter' && e.target === e.currentTarget) { e.preventDefault(); play(); } }, oncontextmenu: (e) => { if (t) trackMenu(e, t); } },
    el('div', { class: 'n' }, el('span', { class: 'idx', text: o.n }), t ? iconBtn('play', 'Play', play, 'hover-play') : null),
    el('div', { class: 't' }, cover(t), el('div', { class: 'tt' }, el('span', { class: 'title-text', text: o.title }), el('div', { class: 'sub', 'data-tv-skip': true }, artistLinks(o.artist)))),
    el('div', { class: 'heard', text: o.note }));
  };
  if (l.top_songs.length) {
    out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Most played' })), el('div', { class: 'tracks heard-list' },
      l.top_songs.slice(0, 10).map((x, i) => row({ ...x, n: i + 1, note: `${plural(x.plays, 'play')} · ${longDur(x.seconds)}` }))));
    const top = l.top_artists[0]?.seconds || 1;   // none: songs without an artist
    if (l.top_artists.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Artists' })), el('div', { class: 'bars' }, l.top_artists.map((a) =>
      el('a', { href: `#/artist/${encodeURIComponent(a.name)}` }, el('span', { text: a.name }), el('i', { style: { '--w': `${Math.max(1, (a.seconds / top) * 100)}%` } }), el('small', { text: longDur(a.seconds) })))));
  } else out.push(el('p', { class: 'hint', text: 'Nothing played in this period.' }));
  out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Every play' })));
  let last = '', list = null;
  for (const p of H.plays) {
    const d = day(p.started_at);
    if (d !== last) { last = d; list = el('div', { class: 'tracks heard-list' }); out.push(el('h3', { class: 'day', text: d }), list); }
    const how = p.outcome === 'finished' ? dur(p.listened) : `${p.outcome === 'skipped' ? 'skipped after' : 'stopped after'} ${dur(p.listened)}`;
    list.append(row({ ...p, n: new Date(p.started_at * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }), note: `${how} · ${p.device}` }));
  }
  if (H.more) out.push(el('div', {}, el('button', { class: 'btn ghost', type: 'button', text: 'Show older', onclick: moreHistory })));
  return out;
}

// search
let searchInput = null, searchTimer = null, searchSeq = 0;
const isUrl = (q) => /^https?:\/\/\S+$/i.test(q.trim());
function viewSearch(r) {
  const q = r.params.get('q') ?? S.search.q;
  const type = r.params.get('type') || S.search.type;
  if (!searchInput) {
    searchInput = el('input', { class: 'field', type: 'search', placeholder: 'Songs, albums, artists, or paste a link', autocomplete: 'off', enterkeyhint: 'search', 'aria-label': 'Search' });
    searchInput.addEventListener('input', () => { clearTimeout(searchTimer); searchTimer = setTimeout(() => setSearch(searchInput.value, S.search.type), 350); });
    searchInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') { clearTimeout(searchTimer); setSearch(searchInput.value, S.search.type, true); searchInput.blur(); } });
  }
  if (searchInput.value !== q && document.activeElement !== searchInput) searchInput.value = q;
  if (q !== S.search.q || type !== S.search.type) setTimeout(() => setSearch(q, type));
  const targetSel = el('select', { class: 'field', 'aria-label': 'Save downloads to', onchange: (e) => { S.target = e.target.value; store.set('target', S.target); } },
    el('option', { value: '', text: 'Library only' }), S.playlists.map((p) => el('option', { value: String(p.id), text: `Playlist: ${p.name}`, selected: String(p.id) === String(S.target) })));
  const box = el('div', { class: 'search-box' }, icon('search'), searchInput);
  const seg = el('div', { class: 'seg' }, ['songs', 'albums'].map((k) => el('button', { type: 'button', class: S.search.type === k ? 'on' : '', text: k === 'songs' ? 'Songs' : 'Albums', onclick: () => setSearch(searchInput.value, k, true) })));
  const out = [box, el('div', { class: 'row-flex' }, isUrl(q) ? null : seg, el('span', { class: 'spacer' }), el('span', { class: 'hint', text: 'Downloads go to' }), targetSel)];
  out.push(...searchResults(q));
  if (!searchInput.isConnected) setTimeout(() => { if (route().name === 'search' && !q) searchInput.focus(); });
  return out;
}
function setSearch(q, type, push) {
  q = q.trim();
  const same = q === S.search.q && type === S.search.type && (S.search.songs || S.search.albums || S.search.loading);
  S.search.q = q; S.search.type = type;
  const h = `#/search${q ? `?q=${encodeURIComponent(q)}${type !== 'songs' ? `&type=${type}` : ''}` : ''}`;
  if (location.hash !== h) { push ? history.pushState(null, '', h) : history.replaceState(null, '', h); currentHash = h; }
  if (same) return rerender();
  S.search.songs = S.search.albums = null; S.search.error = null;
  if (!q || isUrl(q)) { S.search.loading = false; return rerender(); }
  S.search.loading = true; rerender();
  const seq = ++searchSeq;
  api(`/api/search?type=${type}&q=${encodeURIComponent(q)}`).then((j) => {
    if (seq !== searchSeq) return;
    S.search.songs = j.songs || null; S.search.albums = j.albums || null; S.search.loading = false; rerender();
  }).catch((e) => { if (seq === searchSeq) { S.search.error = e.message; S.search.loading = false; rerender(); } });
}
function searchResults(q) {
  if (!q) {
    const out = [el('p', { class: 'hint', text: 'Search YouTube Music\'s catalogue. Play any song right away: it streams from YouTube while it downloads to your library. Downloads keep the original audio stream (Opus, about 130–160 kbit/s from YouTube Music), untouched. Upload FLAC or other files for lossless.' })];
    if (S.playlists.length || S.tracks.size) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Browse your library' })), el('div', { class: 'cards' }, albums().slice(0, 6).map(albumCard)));
    return out;
  }
  if (isUrl(q) && S.guest) return [el('p', { class: 'hint', text: 'Guest links can listen, not download.' })];
  if (isUrl(q)) {
    // Spotify and Deezer lists are matched song by song on YouTube Music
    const service = /open\.spotify\.com\/(?:intl-[a-z-]+\/)?(playlist|album|track)/.test(q) ? 'Spotify'
      : /deezer\.com\/(?:[a-z]{2}\/)?(playlist|album|track)\//.test(q) ? 'Deezer' : null;
    const check = el('input', { type: 'checkbox', checked: !/track|watch\?v=[^&]+$/.test(q) && !S.target });
    return [el('div', { class: 'link-card' },
      el('div', { class: 'row-flex' }, icon('link'), el('b', { text: service ? `Import from ${service}` : 'Download from link' })),
      el('code', { text: q }),
      el('p', { class: 'hint', text: service ? `Each song is matched on YouTube Music by artist, title and length, then downloaded.${service === 'Spotify' ? ' Spotify\'s page lists up to 100 songs of a playlist.' : ''}`
        : 'YouTube and YouTube Music videos, playlists and albums, SoundCloud and Bandcamp links.' }),
      el('label', { class: 'check' }, check, 'Make a playlist from it (for playlists and albums)'),
      el('div', {}, el('button', { class: 'btn accent', type: 'button', onclick: (e) => { e.target.disabled = true; downloadLink(q, check.checked); } }, icon('download'), service ? 'Import' : 'Download')))];
  }
  const out = [];
  const nq = norm(q);
  const local = [...S.tracks.values()].filter((t) => norm(`${t.title} ${t.artist} ${t.album}`).includes(nq)).slice(0, 5);
  if (local.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'In your library' })), trackList(local, { label: `Search: ${q}`, href: '#/search' }));
  out.push(el('div', { class: 'section-head' }, el('h2', { text: S.search.type === 'albums' ? 'Albums on YouTube Music' : 'Songs on YouTube Music' })));
  if (S.search.loading) out.push(el('div', { class: 'empty' }, icon('spinner', 'spin')));
  else if (S.search.error) out.push(el('p', { class: 'hint', text: `Search failed: ${S.search.error}` }));
  else if (S.search.type === 'albums') {
    const a = S.search.albums || [];
    out.push(a.length ? el('div', { class: 'cards' }, a.map((x) => el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = `#/remote-album/${x.browse_id}`; } }, remoteCover(x.cover),
      el('div', {}, el('b', { text: x.title }), el('small', { text: [x.kind, x.year, x.artist].filter(Boolean).join(' · ') }))))) : el('p', { class: 'hint', text: 'No albums found.' }));
  } else {
    const songs = S.search.songs || [];
    out.push(songs.length ? remoteList(songs, { showAlbum: true }) : el('p', { class: 'hint', text: 'No songs found.' }));
  }
  return out;
}
function remoteList(songs, opts = {}) {
  const pids = songs.map((s) => (s.track_id || s.video_id ? previewOf(s, opts) : null));
  const ids = pids.filter((x) => x != null);
  const rows = songs.map((s, i) => {
    const unavailable = !s.video_id && !s.track_id, pid = pids[i];
    const action = s.track_id || s.queued ? statePill(s) : unavailable ? el('span', { class: 'state-pill', text: 'Unavailable' }) : null;
    const dl = !action && !S.guest ? iconBtn('download', 'Download', (e) => downloadSong({ ...s, album: s.album || opts.album, cover: s.cover || opts.cover }, e.currentTarget)) : null;
    const play = () => { if (pid != null) Q.playList(ids, ids.indexOf(pid), opts.label || 'Search', location.hash); };
    return el('div', { class: `tr ${unavailable ? 'unavailable' : ''} ${pid != null && Q.current === pid ? 'playing' : ''}`, 'data-tv-focus': true, onclick: (e) => { if (!e.target.closest('a,button')) play(); } },
      el('div', { class: 'n' }, el('span', { class: 'idx', text: s.track_no || i + 1 }), pid != null ? iconBtn('play', 'Play', play, 'hover-play') : el('span')),
      el('div', { class: `t ${opts.noCover ? 'nocover' : ''}` }, opts.noCover ? null : remoteCover(s.cover),
        el('div', { class: 'tt' }, el('span', { class: 'title-text', text: s.title }), el('div', { class: 'sub' }, s.explicit ? el('span', { class: 'explicit', text: 'E' }) : null, el('span', { text: s.artist })))),
      el('div', { class: 'alb' }, opts.showAlbum && s.album ? (s.album_id ? el('a', { href: `#/remote-album/${s.album_id}`, text: s.album }) : s.album) : null),
      el('div', { class: 'd', text: dur(s.duration) }),
      el('div', { class: 'acts', 'data-tv-skip': true }, action || dl));
  });
  return el('div', { class: 'tracks remote' }, rows);
}

// remote album (YouTube Music)
const remoteAlbum = { id: null, data: null, error: null };
function viewRemoteAlbum(r) {
  if (remoteAlbum.id !== r.arg) {
    remoteAlbum.id = r.arg; remoteAlbum.data = null; remoteAlbum.error = null;
    api(`/api/album/${encodeURIComponent(r.arg)}`).then((d) => { if (remoteAlbum.id === r.arg) { remoteAlbum.data = d; rerender(); } })
      .catch((e) => { remoteAlbum.error = e.message; rerender(); });
  }
  const a = remoteAlbum.data;
  if (remoteAlbum.error) return el('p', { class: 'hint', text: `Couldn't load the album: ${remoteAlbum.error}` });
  if (!a) return el('div', { class: 'empty' }, icon('spinner', 'spin'));
  const avail = a.tracks.filter((t) => t.video_id);
  const missing = avail.filter((t) => !t.track_id && !t.queued);
  const have = avail.filter((t) => t.track_id).map((t) => t.track_id);
  const total = a.tracks.reduce((s, t) => s + t.duration, 0);
  const check = el('input', { type: 'checkbox' });
  return [
    el('header', { class: 'hero' }, remoteCover(a.cover && a.cover.replace(/=w240-h240/, '=w1200-h1200')),
      el('div', { class: 'hero-text' }, el('span', { class: 'hero-kind', text: `${a.kind || 'Album'} · YouTube Music` }), el('h1', { text: a.title }),
        el('div', { class: 'hero-meta' }, el('b', { text: a.artist }), a.year ? el('span', { text: `· ${a.year}` }) : null, el('span', { text: `· ${plural(a.tracks.length, 'song')}, ${longDur(total)}` })))),
    el('div', { class: 'actions' },
      avail.length ? el('button', { class: 'play-big', type: 'button', 'aria-label': 'Play', onclick: () => Q.playList(avail.map((t) => previewOf(t, { album: a.title, cover: a.cover })), 0, a.title, location.hash) }, icon('play')) : null,
      S.guest ? null : missing.length ? el('button', { class: 'btn accent', type: 'button', onclick: (e) => { e.currentTarget.disabled = true; downloadAlbum(a.browse_id, { newPlaylist: check.checked }).then(() => { missing.forEach((t) => { t.queued = true; }); rerender(); }); } },
        icon('download'), missing.length === avail.length ? 'Download album' : `Download ${plural(missing.length, 'missing song')}`) : el('span', { class: 'state-pill ok' }, icon('checkCircle'), have.length === avail.length ? 'All in your library' : 'Downloading'),
      missing.length && !S.guest ? el('label', { class: 'check' }, check, 'Also make it a playlist') : null),
    remoteList(a.tracks.map((t) => ({ ...t })), { noCover: true, album: a.title, cover: a.cover, label: a.title }),
  ];
}

// library
let libFilter = '';
function viewLibrary(r) {
  const tab = r.params.get('tab') || store.get('libtab', 'songs');
  store.set('libtab', tab);
  const sort = store.get('sort', 'added');
  const filterVal = libFilter;
  const tabs = el('div', { class: 'seg' }, [['songs', 'Songs'], ['albums', 'Albums'], ['artists', 'Artists'], ['playlists', 'Playlists']].map(([k, label]) =>
    el('button', { type: 'button', class: tab === k ? 'on' : '', text: label, onclick: () => { location.hash = `#/library?tab=${k}`; } })));
  const filter = el('input', { class: 'field', type: 'search', placeholder: 'Filter', value: filterVal, style: { 'max-width': '260px' }, 'aria-label': 'Filter library' });
  const head = el('div', { class: 'row-flex' }, el('h1', { text: 'Your Library', style: { 'font-size': '1.5em' } }), el('span', { class: 'spacer' }),
    el('button', { class: 'btn ghost owner-only', type: 'button', onclick: () => $('file-input').click(), title: 'Add FLAC, MP3, M4A… files. Kept byte-for-byte.' }, icon('upload'), 'Upload'),
    S.guest ? null : iconBtn('history', 'Listening history', () => { location.hash = '#/history'; }),
    S.guest ? null : iconBtn('more', 'Library upkeep', (e) => menu(e, [
      { label: 'Rescan the library folder', icon: 'folder', action: () => { location.hash = '#/scan'; } },
      { label: 'Find duplicates', icon: 'copy', action: () => { location.hash = '#/duplicates'; } }])));
  const body = el('div', { style: { display: 'grid', gap: '16px' } });
  const draw = () => {
    const f = norm(filter.value);
    if (!S.tracks.size) return body.replaceChildren(emptyLibrary());
    if (tab === 'albums') {
      const list = albums().filter((a) => !f || norm(`${a.title} ${a.artist}`).includes(f)).sort((a, b) => sort === 'added' ? b.added - a.added : a.title.localeCompare(b.title));
      body.replaceChildren(list.length ? el('div', { class: 'cards' }, list.map(albumCard)) : el('p', { class: 'hint', text: 'No albums.' }));
    } else if (tab === 'artists') {
      const list = artists().filter((a) => !f || norm(a.name).includes(f));
      body.replaceChildren(el('div', { class: 'cards' }, list.map((a) => el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = `#/artist/${encodeURIComponent(a.name)}`; } }, cover(a.cover, 'round'),
        el('div', {}, el('b', { text: a.name }), el('small', { text: plural(a.tracks.length, 'song') }))))));
    } else if (tab === 'playlists') {
      body.replaceChildren(el('div', { class: 'cards' },
        el('div', { class: 'card', 'data-tv-focus': true, onclick: () => { location.hash = '#/liked'; } }, likedArt(), el('div', {}, el('b', { text: 'Liked Songs' }), el('small', { text: plural([...S.tracks.values()].filter((t) => t.liked).length, 'song') }))),
        S.playlists.filter((p) => !f || norm(p.name).includes(f)).map(playlistCard),
        el('div', { class: 'card owner-only', onclick: () => newPlaylist() }, el('div', { class: 'cover' }, icon('plus')), el('div', {}, el('b', { text: 'New playlist' })))));
    } else {
      const cmp = { added: (a, b) => b.added_at - a.added_at, title: (a, b) => a.title.localeCompare(b.title), artist: (a, b) => a.artist.localeCompare(b.artist) || a.album.localeCompare(b.album) || (a.track_no ?? 0) - (b.track_no ?? 0),
        album: (a, b) => a.album.localeCompare(b.album) || (a.track_no ?? 0) - (b.track_no ?? 0), plays: (a, b) => b.plays - a.plays }[sort];
      const list = [...S.tracks.values()].filter((t) => !f || norm(`${t.title} ${t.artist} ${t.album}`).includes(f)).sort(cmp);
      body.replaceChildren(list.length ? trackList(list, { label: 'Your Library', href: '#/library', showAdded: true }) : el('p', { class: 'hint', text: 'Nothing matches.' }));
    }
  };
  filter.addEventListener('input', () => { libFilter = filter.value; draw(); });
  const sortSel = el('select', { class: 'field', 'aria-label': 'Sort', onchange: (e) => { store.set('sort', e.target.value); draw(); } },
    [['added', 'Recently added'], ['title', 'Title'], ['artist', 'Artist'], ['album', 'Album'], ['plays', 'Most played']].map(([v, t]) => el('option', { value: v, text: t, selected: v === sort })));
  draw();
  return [head, el('div', { class: 'row-flex' }, tabs, el('span', { class: 'spacer' }), filter, tab === 'songs' || tab === 'albums' ? sortSel : null), body];
}

function hero({ art, kind, title, meta, editable, onRename, tintId }) {
  const h1 = el('h1', { text: title, class: editable ? 'editable' : '', title: editable ? 'Rename' : null, onclick: editable ? onRename : null });
  const h = el('header', { class: 'hero' }, art, el('div', { class: 'hero-text' }, el('span', { class: 'hero-kind', text: kind }), h1, el('div', { class: 'hero-meta' }, meta)));
  if (tintId) tint(h, tintId);
  return h;
}
function playActions(ids, label, href, extra = []) {
  const playingThis = Q.href === href && Q.playing;
  return el('div', { class: 'actions' },
    el('button', { class: 'play-big', type: 'button', 'aria-label': playingThis ? 'Pause' : 'Play', disabled: !ids.length,
      onclick: () => (Q.href === href && Q.current ? Q.toggle() : Q.playList(ids, 0, label, href)) }, icon(playingThis ? 'pause' : 'play')),
    iconBtn('shuffle', 'Shuffle play', () => { if (!Q.shuffle) Q.setShuffle(true); Q.playList(ids, Math.floor(Math.random() * ids.length), label, href); }),
    extra);
}

function viewLiked() {
  const list = [...S.tracks.values()].filter((t) => t.liked).sort((a, b) => b.liked_at - a.liked_at);
  const ids = list.map((t) => t.id);
  return [hero({ art: likedArt(), kind: 'Playlist', title: 'Liked Songs', meta: [el('span', { text: `${plural(list.length, 'song')}${list.length ? `, ${longDur(list.reduce((a, t) => a + t.duration, 0))}` : ''}` })] }),
    playActions(ids, 'Liked Songs', '#/liked', [offlineButton('liked')]),
    list.length ? trackList(list, { label: 'Liked Songs', href: '#/liked', showAdded: true, added: (t) => t.liked_at }) : el('p', { class: 'hint', text: 'Songs you like will appear here. Tap the heart on any song.' })];
}

const playlistCache = new Map();
function viewPlaylist(r) {
  const id = +r.arg;
  const p = S.playlists.find((x) => x.id === id);
  if (!p) return el('p', { class: 'hint', text: 'Playlist not found.' });
  const cached = playlistCache.get(id);
  if (!cached || cached.stamp !== p.updated_at + ':' + p.count) {
    api(`/api/playlists/${id}`).then((j) => { playlistCache.set(id, { stamp: p.updated_at + ':' + p.count, tracks: j.tracks }); if (route().name === 'playlist' && +route().arg === id) rerender(); }).catch((e) => toast(e.message));
    if (!cached) return el('div', { class: 'empty' }, icon('spinner', 'spin'));
  }
  const rows = cached.tracks.map((x) => ({ ...(T(x.id) || x), entry: x.entry, entry_added: x.entry_added }));
  const ids = rows.map((t) => t.id);
  const href = `#/playlist/${id}`;
  const rename = async () => {
    const name = await ask('Rename playlist', 'Name', p.name);
    if (name) { await api(`/api/playlists/${id}`, { method: 'PATCH', body: { name } }); await loadState(); rerender(); }
  };
  const del = async () => {
    if (!await confirmBox('Delete playlist?', `“${p.name}” will be deleted. The songs stay in your library.`)) return;
    await api(`/api/playlists/${id}`, { method: 'DELETE' }); await loadState(); location.hash = '#/library?tab=playlists';
  };
  const move = async (entry, before) => {
    if (!entry || entry === before) return;
    await api(`/api/playlists/${id}/move`, { body: { entry, before } });
    playlistCache.delete(id); await loadState(); rerender();
  };
  const firstCover = rows.find((t) => t.cover)?.id;
  // A playlist imported from a link can take the songs added there since.
  const sync = async (e) => {
    const b = e.currentTarget; b.disabled = true;
    try {
      const r = await api(`/api/playlists/${id}/sync`, { body: {} });
      if (r.checking) toast('Checking the playlist for new songs');
      else toast(r.jobs.length ? `${plural(r.jobs.length, 'new song')} queued` : 'No new songs');
      if (r.jobs.length) { S.activeJobs += r.jobs.length; drawBadge(); pollSoon(); }
      await loadState(); rerender();
    } catch (err) { toast(err.message); }
    b.disabled = false;
  };
  const source = p.source_url ? (() => { try { return new URL(p.source_url).hostname.replace(/^(www|open|music)\./, ''); } catch { return 'the link'; } })() : null;
  return [
    hero({ art: mosaic(p.covers), kind: 'Playlist', title: p.name, editable: !S.guest, onRename: rename, tintId: firstCover,
      meta: [el('span', { text: `${plural(rows.length, 'song')}${rows.length ? `, ${longDur(rows.reduce((a, t) => a + t.duration, 0))}` : ''}` }),
        source && !S.guest ? el('span', { class: 'hint', text: `· from ${source}${p.synced_at ? `, synced ${ago(p.synced_at)}` : ''}` }) : null] }),
    playActions(ids, p.name, href, [
      offlineButton(`playlist:${id}`),
      source && !S.guest ? el('button', { class: 'btn ghost', type: 'button', title: `Queue the songs added on ${source} since the last sync`, onclick: sync }, icon('retry'), 'Sync') : null,
      S.guest ? null : el('button', { class: 'btn ghost', type: 'button', onclick: () => { S.target = String(id); store.set('target', S.target); location.hash = '#/search'; } }, icon('plus'), 'Find songs'),
      iconBtn('more', 'More', (e) => menu(e, S.guest ? [{ label: 'Add all to queue', icon: 'queue', action: () => { Q.enqueue(ids); toast('Added to queue'); } }] : [
        { label: 'Rename', icon: 'edit', action: rename },
        { label: 'Add all to queue', icon: 'queue', action: () => { Q.enqueue(ids); toast('Added to queue'); } },
        { label: 'Download songs into this playlist', icon: 'download', action: () => { S.target = String(id); store.set('target', S.target); location.hash = '#/search'; } },
        '-', { label: 'Delete playlist', icon: 'trash', danger: true, action: del }])),
    ]),
    rows.length ? trackList(rows, { label: p.name, href, showAdded: true, added: (t) => t.entry_added, playlistId: S.guest ? null : id, entries: rows.map((t) => t.entry), onDrop: S.guest ? null : move })
      : el('div', { class: 'empty' }, el('p', { text: 'This playlist is empty.' }), el('p', { class: 'hint', text: 'Drag songs onto it in the sidebar, use “Add to playlist” in any song\'s menu, or download straight into it from Search.' })),
    rows.length || S.guest ? null : addSongsPanel(id),
  ];
}
function addSongsPanel(pid) {
  const input = el('input', { class: 'field', type: 'search', placeholder: 'Find songs in your library', style: { 'max-width': '360px' } });
  const out = el('div', { class: 'tracks compact' });
  const draw = () => {
    const f = norm(input.value);
    const list = [...S.tracks.values()].filter((t) => !f || norm(`${t.title} ${t.artist} ${t.album}`).includes(f)).slice(0, 12);
    out.replaceChildren(...list.map((t, i) => el('div', { class: 'tr' }, el('div', { class: 'n', text: i + 1 }),
      el('div', { class: 't' }, cover(t), el('div', { class: 'tt' }, el('span', { class: 'title-text', text: t.title }), el('div', { class: 'sub' }, el('span', { text: t.artist })))),
      el('div', { class: 'd', text: dur(t.duration) }), el('div', { class: 'acts' }, el('button', { class: 'btn ghost', type: 'button', text: 'Add', onclick: () => addToPlaylist(pid, [t.id]) })))));
  };
  input.addEventListener('input', draw); draw();
  return S.tracks.size ? el('div', { style: { display: 'grid', gap: '12px' } }, el('h2', { text: 'Add from your library' }), input, out) : null;
}

function viewAlbum(r) {
  const a = albums().find((x) => x.key === r.arg);
  if (!a) return el('p', { class: 'hint', text: 'Album not found in your library.' });
  const ids = a.tracks.map((t) => t.id);
  const href = `#/album/${encodeURIComponent(a.key)}`;
  const total = a.tracks.reduce((s, t) => s + t.duration, 0);
  const q = quality(a.tracks[0]);
  return [
    hero({ art: cover(a.cover), kind: 'Album', title: a.title, tintId: a.cover,
      meta: [el('a', { href: `#/artist/${encodeURIComponent(a.artist)}`, text: a.artist, style: { 'font-weight': '600' } }), a.year ? el('span', { text: `· ${a.year}` }) : null,
        el('span', { text: `· ${plural(a.tracks.length, 'song')}, ${longDur(total)}` }), q ? el('span', { class: 'tag', text: q }) : null] }),
    playActions(ids, a.title, href, [
      S.guest ? null : iconBtn('plus', 'Add album to playlist', (e) => playlistPicker(e, ids)),
      iconBtn('globe', 'Find the full album on YouTube Music', () => { S.search.q = ''; location.hash = `#/search?q=${encodeURIComponent(`${a.artist} ${a.title}`)}&type=albums`; }),
    ]),
    trackList(a.tracks, { label: a.title, href, noCover: true, showAlbum: false, number: (t, i) => t.track_no || i + 1 }),
  ];
}

function viewArtist(r) {
  const name = r.arg;
  const tracks = [...S.tracks.values()].filter((t) => (t.album_artist === name) || (t.artist || '').split(', ').includes(name));
  const mine = albums().filter((a) => a.artist === name || a.tracks.some((t) => (t.artist || '').split(', ').includes(name)));
  const top = tracks.slice().sort((a, b) => b.plays - a.plays || b.added_at - a.added_at);
  const href = `#/artist/${encodeURIComponent(name)}`;
  const coverId = tracks.find((t) => t.cover)?.id;
  return [
    hero({ art: cover(coverId, 'round'), kind: 'Artist', title: name, tintId: coverId, meta: [el('span', { text: `${plural(tracks.length, 'song')} in your library` })] }),
    playActions(top.map((t) => t.id), name, href, [el('a', { class: 'btn ghost', href: `#/search?q=${encodeURIComponent(name)}` }, icon('search'), 'More from this artist')]),
    tracks.length ? [el('div', { class: 'section-head' }, el('h2', { text: 'Songs' })), trackList(top.slice(0, 10), { label: name, href })] : null,
    mine.length ? [el('div', { class: 'section-head' }, el('h2', { text: 'Albums' })), el('div', { class: 'cards' }, mine.map(albumCard))] : null,
  ];
}

// library rescan: files added, changed or deleted in the library folder outside this page
const scanState = { report: null, timer: 0, loaded: false };
async function loadScan() {
  clearTimeout(scanState.timer);
  try { scanState.report = await api('/api/library/scan'); } catch (e) { toast(e.message); }
  scanState.loaded = true;
  if (route().name !== 'scan') return;
  rerender();
  if (scanState.report?.running) { scanState.wasRunning = true; scanState.timer = setTimeout(loadScan, 1500); }
  else if (scanState.wasRunning) { scanState.wasRunning = false; loadState().then(() => rerender()).catch(() => {}); }
}
function viewScan() {
  if (!scanState.loaded) { loadScan(); return el('div', { class: 'empty' }, icon('spinner', 'spin')); }
  const r = scanState.report || {};
  const start = async (e) => {
    e.currentTarget.disabled = true;
    try { await api('/api/library/scan', { body: {} }); scanState.wasRunning = true; } catch (err) { toast(err.message); }
    loadScan();
  };
  const out = [el('div', { class: 'row-flex' }, el('h1', { text: 'Rescan library folder', style: { 'font-size': '1.5em' } }), el('span', { class: 'spacer' }),
    el('button', { class: 'btn accent', type: 'button', disabled: !!r.running, onclick: start }, icon(r.running ? 'spinner' : 'folder', r.running ? 'spin' : ''), r.running ? 'Scanning…' : 'Scan now')),
  el('p', { class: 'hint', text: 'Adds audio files put into the library folder by hand, re-reads files that changed, and lists songs whose file is gone. Files changed in the last 15 minutes wait for the next scan.' })];
  if (!r.started_at) return out;
  out.push(el('div', { class: 'stats' },
    el('span', {}, el('b', { text: r.files }), ' files'), el('span', {}, el('b', { text: r.added }), ' added'),
    el('span', {}, el('b', { text: r.updated }), ' updated'), r.recent ? el('span', {}, el('b', { text: r.recent }), ' left for later') : null,
    el('span', { text: r.running ? `${r.checked} of ${r.files} checked` : `finished ${ago(r.finished_at)}` })));
  if (r.refused) out.push(el('p', { class: 'hint err', text: r.refused }));
  if (r.errors?.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: `Could not read ${plural(r.errors.length, 'file')}` })),
    el('div', { class: 'scan-errors' }, r.errors.map((x) => el('code', { text: x }))));
  if (r.missing?.length) {
    const checks = new Map();
    const removeMissing = async (e) => {
      const ids = [...checks].filter(([, c]) => c.checked).map(([id]) => id);
      if (!ids.length) return;
      if (!await confirmBox(`Remove ${plural(ids.length, 'song')}?`, 'Their files are already gone; this removes them from the library and from every playlist.', 'Remove')) return;
      e.target.disabled = true;
      try {
        const x = await api('/api/library/missing', { body: { ids } });
        toast(`Removed ${plural(x.removed.length, 'song')}${x.kept.length ? `; ${x.kept.length} came back and stay` : ''}`);
        x.removed.forEach((id) => Q.forget(id));
        await loadState(); await loadScan();
      } catch (err) { toast(err.message); e.target.disabled = false; }
    };
    out.push(el('div', { class: 'section-head' }, el('h2', { text: `${plural(r.missing.length, 'song')} without a file` }), el('span', { class: 'spacer' }),
      el('button', { class: 'btn ghost', type: 'button', disabled: !!r.running, onclick: removeMissing }, icon('trash'), 'Remove checked')),
    el('div', { class: 'tracks compact' }, r.missing.map((m) => {
      const c = el('input', { type: 'checkbox', checked: true, 'aria-label': `Remove ${m.title}` }); checks.set(m.id, c);
      return el('label', { class: 'tr missing' }, el('div', { class: 'n' }, c),
        el('div', { class: 't nocover' }, el('div', { class: 'tt' }, el('span', { class: 'title-text', text: m.title }), el('div', { class: 'sub' }, el('span', { text: [m.artist, m.album].filter(Boolean).join(' · ') })))));
    })));
  } else if (!r.running && !r.refused) out.push(el('p', { class: 'hint', text: 'Every song in the library has its file.' }));
  return out;
}

// duplicates: the same song stored more than once; keep one, the others fold into it
const dupState = { groups: null, loading: false };
function loadDuplicates() {
  dupState.loading = true;
  api('/api/duplicates').then((j) => { dupState.groups = j.groups; }).catch((e) => toast(e.message))
    .finally(() => { dupState.loading = false; if (route().name === 'duplicates') rerender(); });
}
function viewDuplicates() {
  if (!dupState.groups && !dupState.loading) loadDuplicates();
  const head = [el('div', { class: 'row-flex' }, el('h1', { text: 'Duplicates', style: { 'font-size': '1.5em' } }), el('span', { class: 'spacer' }),
    iconBtn('retry', 'Look again', () => { dupState.groups = null; loadDuplicates(); rerender(); })),
  el('p', { class: 'hint', text: 'Songs with the same artist, title and length. Keep the copy you want; the others are deleted, and their playlist places, plays and likes move to it.' })];
  if (!dupState.groups) return [...head, el('div', { class: 'empty' }, icon('spinner', 'spin'))];
  if (!dupState.groups.length) return [...head, el('div', { class: 'empty' }, icon('checkCircle'), el('p', { text: 'No duplicates.' }))];
  return [...head, ...dupState.groups.map((g, gi) => {
    let keep = g[0].id;
    const merge = async (e) => {
      const remove = g.map((t) => t.id).filter((id) => id !== keep);
      const kept = g.find((t) => t.id === keep);
      const others = remove.length === 1 ? 'The other copy and its file' : `The ${remove.length} other copies and their files`;
      if (!await confirmBox(`Keep one copy of “${kept.title}”?`, `${others} will be deleted.`, 'Keep this one')) return;
      e.target.disabled = true;
      try {
        const r = await api('/api/duplicates/merge', { body: { keep, remove } });
        r.removed.forEach((id) => Q.forget(id));
        dupState.groups.splice(gi, 1);
        await loadState(); rerender(); toast('Merged');
      } catch (err) { toast(err.message); e.target.disabled = false; }
    };
    return el('div', { class: 'dup' },
      g.map((t, i) => {
        const radio = el('input', { type: 'radio', name: `dup-${gi}`, checked: i === 0, onchange: () => { keep = t.id; } });
        const local = T(t.id) || t;
        return el('label', { class: 'dup-row' }, radio, cover(local),
          el('div', { class: 'tt' }, el('b', { text: t.title }), el('small', { text: [t.artist, t.album, t.source === 'upload' || t.source === 'file' ? 'your file' : t.source].filter(Boolean).join(' · ') })),
          el('span', { class: 'tag', text: quality(t) }), el('small', { class: 'muted', text: `${dur(t.duration)} · ${plural(t.plays, 'play')}` }),
          iconBtn('play', 'Play this copy', () => Q.playList([t.id], 0, t.title, '#/duplicates')));
      }),
      el('div', { class: 'dup-acts' }, el('button', { class: 'btn ghost', type: 'button', onclick: merge }, icon('check'), 'Keep the selected copy')));
  })];
}

function viewDownloads() {
  const wrap = el('div', { class: 'jobs', id: 'jobs' });
  setTimeout(drawJobs);
  return [el('div', { class: 'row-flex' }, el('h1', { text: 'Downloads', style: { 'font-size': '1.5em' } }), el('span', { class: 'spacer' }),
    el('button', { class: 'btn ghost owner-only', type: 'button', onclick: async () => { await api('/api/jobs/clear', { body: {} }); poll(); } }, 'Clear finished')),
  el('p', { class: 'hint', text: 'Each download keeps the source\'s best audio stream as-is (no re-encoding), adds the cover and tags, and measures loudness so songs play at an even level.' }),
  wrap];
}
function drawJobs() {
  const wrap = $('jobs'); if (!wrap) return;
  if (!S.jobs.length) return wrap.replaceChildren(el('div', { class: 'empty' }, icon('download'), el('p', { text: 'Nothing downloading.' }), el('a', { class: 'btn accent', href: '#/search' }, icon('search'), 'Find music')));
  wrap.replaceChildren(...S.jobs.map((j) => {
    const m = j.meta || {};
    const t = j.track_id && T(j.track_id);
    const title = t?.title || m.title || m.url || 'Download';
    const who = t?.artist || m.artist || '';
    let status, bar = null;
    if (j.status === 'queued') status = 'Waiting';
    else if (j.status === 'running') {
      status = j.progress < 0.01 ? (m.kind === 'match' ? 'Finding it on YouTube Music…' : 'Finding the audio stream…') : j.progress < 0.86 ? `Downloading ${Math.round(j.progress / 0.85 * 100)}%` : 'Tagging and measuring loudness…';
      bar = el('div', { class: `bar ${j.progress < 0.01 ? 'indeterminate' : ''}` }, el('i', { style: { width: `${Math.round(j.progress * 100)}%` } }));
    } else if (j.status === 'done') status = t ? `Added · ${quality(t)}` : 'Added';
    else if (j.status === 'expanded') status = j.error || 'Queued its songs';
    else status = j.error || 'Failed';
    const pl = m.playlist_id && S.playlists.find((p) => p.id === m.playlist_id);
    return el('div', { class: 'job' },
      t ? cover(t) : remoteCover(m.cover),
      el('div', { style: { 'min-width': 0 } }, el('b', { text: title }), el('small', { text: [who, pl ? `→ ${pl.name}` : ''].filter(Boolean).join(' ') }),
        el('small', { class: j.status === 'failed' ? 'err' : '', text: status }), bar),
      el('div', { class: 'job-acts' },
        t ? iconBtn('play', 'Play', () => Q.playList([t.id], 0, t.title, '#/downloads')) : null,
        j.status === 'failed' && !S.guest ? iconBtn('retry', 'Try again', async () => { await api(`/api/jobs/${j.id}/retry`, { body: {} }); S.activeJobs++; poll(); }) : null,
        j.status !== 'running' && !S.guest ? iconBtn('close', j.status === 'queued' ? 'Cancel' : 'Remove', async () => { await api(`/api/jobs/${j.id}`, { method: 'DELETE' }); poll(); }) : null));
  }));
}

// ------------------------------------------------------------------ start ----
(async function start() {
  drawControls();
  applyVolume();
  try { await Promise.all([loadState(), volumeKnown]); } catch (e) { $('view').replaceChildren(el('div', { class: 'empty' }, el('p', { text: `Couldn't load your library: ${e.message}` }))); return; }
  Q.restore();
  render();
  poll();
  if (route().name === 'history') loadHistory();
  Plays.send(); Shared.look();
  if (Offline.ok) {
    navigator.serviceWorker.register('/sw.js').catch(() => {});
    setTimeout(() => Offline.sync(), 3000);
  }
  setInterval(() => {
    Plays.send();
    if (!document.hidden && !Q.playing) Shared.look();
    if (document.hidden || S.activeJobs) return;
    loadState().then(() => { if (route().name !== 'search') rerender(); if (Offline.lists.size) Offline.sync(); }).catch(() => {});
  }, 60000);
})();
