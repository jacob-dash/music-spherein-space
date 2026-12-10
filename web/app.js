// Music: the player. One page, hash routes, no framework, no external requests except cover
// thumbnails in search results and YouTube's embedded player (only while a song that isn't in the
// library yet plays). Library audio comes from /stream/<id> exactly as stored.
'use strict';
const $ = (id) => document.getElementById(id);
const audio = $('audio');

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
  grip: '<circle cx="9" cy="6" r="1.3" fill="currentColor"/><circle cx="15" cy="6" r="1.3" fill="currentColor"/><circle cx="9" cy="12" r="1.3" fill="currentColor"/><circle cx="15" cy="12" r="1.3" fill="currentColor"/><circle cx="9" cy="18" r="1.3" fill="currentColor"/><circle cx="15" cy="18" r="1.3" fill="currentColor"/>',
  globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>',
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
  n.append(...kids.flat(Infinity).filter((k) => k != null && k !== false));
  return n;
}
const iconBtn = (name, label, onclick, cls = '') =>
  el('button', { type: 'button', class: `icon-btn ${cls}`, title: label, 'aria-label': label, onclick: (e) => { e.stopPropagation(); onclick(e); } }, icon(name));
const setIcon = (btn, name) => { btn.replaceChildren(icon(name)); };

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
function shuffled(a) {
  a = a.slice();
  for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; }
  return a;
}
const quality = (t) => {
  if (!t) return '';
  const c = (t.codec || '').toUpperCase();
  const lossless = ['FLAC', 'ALAC', 'PCM_S16LE', 'PCM_S24LE', 'WAVPACK', 'APE'].includes(c);
  const sr = t.sample_rate ? `${+(t.sample_rate / 1000).toFixed(1)} kHz` : '';
  return lossless ? `${c === 'PCM_S16LE' || c === 'PCM_S24LE' ? 'WAV' : c} ${sr}`.trim() : `${c} ${t.bitrate ? Math.round(t.bitrate / 1000) + 'k' : ''}`.trim();
};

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
async function loadState() {
  const j = await api('/api/state');
  S.tracks = new Map(j.tracks.map((t) => [t.id, t]));
  S.order = j.tracks.map((t) => t.id);
  S.playlists = j.playlists;
  S.activeJobs = j.active_jobs;
  S.libBytes = j.library_bytes;
  S.libraryPath = j.library_path;
  // A guest link may listen and like songs; everything that changes the library is hidden
  // (the server refuses it anyway).
  S.guest = !!j.guest;
  document.body.classList.toggle('guest', S.guest);
  S.bySource = new Map(j.tracks.filter((t) => t.source_id).map((t) => [t.source_id, t.id]));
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
    previews.set(id, { id, preview: true, video_id: s.video_id, title: s.title, artist: s.artist || '', album: s.album || opts.album || '',
      art: s.cover || opts.cover || null, duration: s.duration || 0, liked: false });
  }
  return id;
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
function closeMenu() { openMenuEl?.remove(); openMenuEl = null; }
function menu(anchor, items) {
  closeMenu();
  const m = el('div', { class: 'menu', role: 'menu' });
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
document.addEventListener('scroll', closeMenu, true);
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
      '-',
      { label: t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', icon: t.liked ? 'heartFill' : 'heart', action: () => like(t) },
      t.album && { label: 'Go to album', icon: 'album', action: () => { location.hash = `#/album/${encodeURIComponent(albumKey(t))}`; } },
      t.artist && { label: 'Go to artist', icon: 'user', action: () => { location.hash = `#/artist/${encodeURIComponent((t.album_artist || t.artist).split(', ')[0])}`; } },
    ]);
  }
  menu(e, [
    { label: 'Play next', icon: 'playNext', action: () => { Q.playNext([t.id]); toast('Playing next'); } },
    { label: 'Add to queue', icon: 'queue', action: () => { Q.enqueue([t.id]); toast('Added to queue'); } },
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
    onkeydown: (e) => { if (e.key === 'Enter') playThis(); },
    oncontextmenu: (e) => trackMenu(e, t, opts),
  },
    el('div', { class: 'n' }, el('span', { class: 'idx', text: opts.number ? opts.number(t, i) : i + 1 }),
      iconBtn(playing && Q.playing ? 'pause' : 'play', 'Play', playThis, 'hover-play')),
    el('div', { class: `t ${opts.noCover ? 'nocover' : ''}` }, opts.noCover ? null : cover(t),
      el('div', { class: 'tt' }, el('span', { class: 'title-text', text: t.title }),
        el('div', { class: 'sub' }, artistLinks(t.artist)))),
    el('div', { class: 'alb' }, opts.showAlbum !== false && t.album ? el('a', { href: `#/album/${encodeURIComponent(albumKey(t))}`, text: t.album }) : null),
    el('div', { class: 'when', text: opts.showAdded ? ago(opts.added ? opts.added(t) : t.added_at) : '' }),
    el('div', { class: 'd', text: dur(t.duration) }),
    el('div', { class: 'acts' },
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
function trackList(tracks, opts) {
  const list = tracks.map((t) => t.id);
  opts = { ...opts, list };
  const head = el('div', { class: 'tr head', role: 'row' }, el('div', { class: 'n', text: '#' }), el('div', { text: 'Title' }),
    el('div', { text: opts.showAlbum === false ? '' : 'Album' }), el('div', { text: opts.showAdded ? 'Added' : '' }), el('div', { class: 'd', text: 'Time' }), el('div'));
  return el('div', { class: 'tracks', role: 'table' }, head, tracks.map((t, i) => trackRow(t, i, opts.entries ? { ...opts, entry: opts.entries[i] } : opts)));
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
  if (t.requested || S.guest) return;   // a guest just listens through YouTube's player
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
function streamUrl(t) {
  const native = { opus: canPlay.opus, vorbis: canPlay.vorbis, flac: canPlay.flac, aac: true, mp3: true, alac: !!audio.canPlayType('audio/mp4; codecs="alac"'), pcm_s16le: true, pcm_s24le: true }[t.codec];
  return `/stream/${t.id}${native ? '' : '?fmt=aac'}`;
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
  player: null, ok: false, want: null, playing: false, tick: 0, guard: 0,
  async play(vid, start, autoplay) {
    this.want = { vid, start, autoplay }; this.setPlaying(false);
    clearTimeout(this.guard);
    if (autoplay) this.guard = setTimeout(() => { if (!this.playing) this.fail(vid); }, 12000);
    if (!this.player) {
      const f = el('iframe', { class: 'yt-frame', title: 'YouTube player', 'aria-hidden': 'true', tabindex: '-1',
        allow: 'autoplay; encrypted-media', referrerpolicy: 'strict-origin-when-cross-origin',
        src: `https://www.youtube.com/embed/?enablejsapi=1&playsinline=1&controls=0&disablekb=1&rel=0&origin=${encodeURIComponent(location.origin)}` });
      document.body.append(f);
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
    if (st === 1) { clearTimeout(this.guard); this.setPlaying(true); }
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
    clearTimeout(this.guard); this.setPlaying(false);
    if (this.ok) try { this.player.stopVideo(); } catch { /* */ }
    if (!P.yt) return;
    Q.waiting = true;
    toast('YouTube won\'t stream this one here. It plays as soon as it\'s downloaded.');
    drawNowPlaying();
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
// Whichever engine plays the current song: the <audio> element, or YouTube for a preview.
const P = {
  get yt() { return !!T(Q.current)?.preview; },
  get paused() { return this.yt ? !YTP.playing : audio.paused; },
  play() { if (this.yt) YTP.resume(); else audio.play().catch(() => {}); },
  pause() { if (this.yt) YTP.pause(); else audio.pause(); },
  get time() { return this.yt ? YTP.time() : audio.currentTime || 0; },
  set time(v) { if (this.yt) YTP.seek(v); else audio.currentTime = v; },
  get duration() { return (this.yt ? YTP.duration() : audio.duration) || 0; },
};
let swapTok = 0;
const Q = {
  ctx: [], orig: [], index: -1, upNext: [], current: null, label: '', href: '', shuffle: false, repeat: 'off', playing: false, counted: false, waiting: false,
  save() {
    const used = new Set([...this.ctx, ...this.upNext, this.current]);
    store.set('queue', { ctx: this.ctx, orig: this.orig, index: this.index, upNext: this.upNext, current: this.current, label: this.label,
      href: this.href, shuffle: this.shuffle, repeat: this.repeat, time: P.time, previews: [...previews.values()].filter((x) => used.has(x.id)) });
  },
  restore() {
    const q = store.get('queue', null);
    if (!q) return;
    for (const x of q.previews || []) previews.set(x.id, { ...x, requested: false });
    this.relink();
    Object.assign(this, { ctx: q.ctx || [], orig: q.orig || [], index: q.index ?? -1, upNext: q.upNext || [], label: q.label || '', href: q.href || '', shuffle: !!q.shuffle, repeat: q.repeat || 'off' });
    this.clean();
    if (q.current && T(q.current)) this.load(q.current, q.time || 0, false);
  },
  clean() {
    const ok = (id) => !!T(id);
    const cur = this.ctx[this.index];
    this.ctx = this.ctx.filter(ok); this.orig = this.orig.filter(ok); this.upNext = this.upNext.filter(ok);
    this.index = Math.max(-1, this.ctx.indexOf(cur));
  },
  forget(id) {
    if (this.current === id) { YTP.stop(); audio.pause(); audio.removeAttribute('src'); this.current = null; }
    S.tracks.delete(id); this.clean(); drawNowPlaying(); drawQueue();
  },
  playList(ids, start, label, href) {
    if (!ids.length) return;
    start = Math.max(0, start);
    this.orig = ids.slice(); this.label = label || ''; this.href = href || '';
    if (this.shuffle) { this.ctx = [ids[start], ...shuffled(ids.filter((_, i) => i !== start))]; this.index = 0; }
    else { this.ctx = ids.slice(); this.index = start; }
    this.load(this.ctx[this.index], 0, true);
  },
  load(id, time = 0, autoplay = true) {
    id = S.bySource?.get(id) || id;
    const t = T(id); if (!t) return;
    this.current = id; this.counted = false; this.waiting = false; this.playing = false; swapTok++;
    if (t.preview) {
      audio.pause(); audio.removeAttribute('src'); audio.load();
      fetchNow(t);
      YTP.play(t.video_id, time, autoplay);
    } else {
      YTP.stop();
      audio.src = streamUrl(t);
      if (time) audio.addEventListener('loadedmetadata', () => { audio.currentTime = time; }, { once: true });
      if (autoplay) audio.play().catch(() => {});
    }
    applyVolume();
    drawNowPlaying(); drawQueue(); markPlaying(); this.save();
  },
  // Downloads that landed: queued previews become their library tracks.
  relink() {
    const m = (id) => S.bySource?.get(id) || id;
    this.ctx = this.ctx.map(m); this.orig = this.orig.map(m); this.upNext = this.upNext.map(m);
    const cur = this.current;
    if (cur != null && m(cur) !== cur && previews.has(cur)) this.handoff(cur, m(cur));
  },
  // The song finished downloading while YouTube streamed it: carry on from the same spot in the
  // local file. YouTube keeps playing until the file is ready, so the switch is nearly seamless.
  handoff(pid, lid) {
    const tok = ++swapTok;
    audio.addEventListener('canplay', () => {
      if (tok !== swapTok || this.current !== pid) return;
      const playing = YTP.playing || this.waiting, at = this.waiting ? 0 : YTP.time();
      this.current = lid; this.waiting = false;
      YTP.stop();
      if (at) audio.currentTime = at;
      applyVolume();
      if (playing) audio.play().catch(() => {}); else this.playing = false;
      drawNowPlaying(); drawQueue(); markPlaying(); this.save();
    }, { once: true });
    audio.src = streamUrl(T(lid));
  },
  toggle() {
    if (!this.current) {
      const ids = S.order; if (ids.length) this.playList(ids, 0, 'Library', '#/library');
      return;
    }
    if (P.paused) P.play(); else P.pause();
  },
  next(auto = false) {
    if (auto && this.repeat === 'one') { P.time = 0; P.play(); return; }
    if (this.upNext.length) return this.load(this.upNext.shift());
    if (this.index + 1 < this.ctx.length) { this.index++; return this.load(this.ctx[this.index]); }
    if (this.repeat === 'all' && this.ctx.length) {
      if (this.shuffle) this.ctx = shuffled(this.orig);
      this.index = 0; return this.load(this.ctx[0]);
    }
    if (auto) { P.pause(); P.time = 0; this.index = Math.max(0, this.index); }
  },
  prev() {
    if (P.time > 3 || this.index <= 0) { P.time = 0; return; }
    this.index--; this.load(this.ctx[this.index]);
  },
  playNext(ids) { this.upNext.unshift(...ids); if (!this.current) this.next(); drawQueue(); this.save(); },
  enqueue(ids) { this.upNext.push(...ids); if (!this.current) this.next(); drawQueue(); this.save(); },
  setShuffle(on) {
    this.shuffle = on;
    const cur = this.ctx[this.index];
    if (on) { const rest = this.orig.filter((id) => id !== cur); this.ctx = cur != null ? [cur, ...shuffled(rest)] : shuffled(rest); this.index = cur != null ? 0 : -1; }
    else { this.ctx = this.orig.slice(); this.index = this.ctx.indexOf(cur); }
    drawControls(); drawQueue(); this.save();
  },
  cycleRepeat() { this.repeat = { off: 'all', all: 'one', one: 'off' }[this.repeat]; drawControls(); this.save(); },
};

// volume: perceptual curve, and loudness levelling towards -14 LUFS (only ever turns down)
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

function onPlay() { Q.playing = true; drawControls(); markPlaying(); }
function onPause() { Q.playing = false; drawControls(); markPlaying(); Q.save(); }
audio.addEventListener('play', () => { if (!P.yt) onPlay(); });
audio.addEventListener('pause', () => { if (!P.yt) onPause(); });
audio.addEventListener('ended', () => { if (!P.yt) Q.next(true); });
audio.addEventListener('error', () => {
  if (!Q.current || P.yt || !audio.getAttribute('src')) return;
  const t = T(Q.current);
  // A browser that claims Opus/FLAC support but fails: try the AAC copy once.
  if (t && !audio.src.includes('fmt=aac')) { const at = audio.currentTime; audio.src = `/stream/${t.id}?fmt=aac`; if (at) audio.currentTime = at; audio.play().catch(() => {}); return; }
  toast('Could not play this track'); setTimeout(() => Q.next(true), 1000);
});
let lastSave = 0;
function onTime() {
  drawProgress();
  const t = T(Q.current);
  if (t && !t.preview && !Q.counted && (P.time > 30 || P.time > t.duration / 2)) {
    Q.counted = true;
    api(`/api/tracks/${t.id}/play`, { body: {} }).then(() => { t.plays++; t.last_played = Date.now() / 1000 | 0; }).catch(() => {});
  }
  if (Date.now() - lastSave > 5000) { lastSave = Date.now(); Q.save(); }
}
audio.addEventListener('timeupdate', () => { if (!P.yt) onTime(); });
audio.addEventListener('durationchange', () => { if (!P.yt) drawProgress(); });
addEventListener('pagehide', () => Q.save());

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
  const openFull = () => { if (matchMedia('(max-width: 760px)').matches) openFullPlayer(); else if (t.album && !t.preview) location.hash = `#/album/${encodeURIComponent(albumKey(t))}`; };
  np.replaceChildren(
    el('div', { onclick: openFull }, cover(t)),
    el('div', { class: 'np-text', onclick: (e) => { if (!e.target.closest('a')) openFull(); } },
      el('b', {}, t.album && !t.preview ? el('a', { href: `#/album/${encodeURIComponent(albumKey(t))}`, text: t.title }) : t.title),
      el('small', {}, artistLinks(t.artist))),
    t.preview ? null : iconBtn(t.liked ? 'heartFill' : 'heart', t.liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', () => like(t), t.liked ? 'liked' : ''),
  );
  const q = $('quality'); q.hidden = false;
  if (t.preview) {
    q.textContent = Q.waiting ? 'Downloading…' : 'YouTube';
    q.title = Q.waiting ? 'Plays as soon as the download finishes' : 'Streaming from YouTube while it downloads; switches to your copy when it lands';
  } else { q.textContent = quality(t); q.title = `Stored as ${quality(t)}${t.loudness != null ? ` · ${t.loudness} LUFS` : ''}`; }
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
  $('full-context').textContent = Q.label || 'Now playing';
  const f = $('full'); f.style.removeProperty('--tint'); tint(f, t.cover ? t.id : null);
}
function openFullPlayer() { drawFull(); $('full').hidden = false; history.pushState({ full: true }, ''); }
function closeFullPlayer() { if (!$('full').hidden) { $('full').hidden = true; if (history.state?.full) history.back(); } }
addEventListener('popstate', () => { $('full').hidden = true; });
$('full-close').append(icon('down')); $('full-close').onclick = closeFullPlayer;
$('full-more').append(icon('more')); $('full-more').onclick = (e) => { const t = T(Q.current); if (t && !t.preview) trackMenu(e, t); };
$('full-like').onclick = () => { const t = T(Q.current); if (t && !t.preview) like(t).then(drawFull); };
$('full-queue').append(icon('queue')); $('full-queue').onclick = () => { closeFullPlayer(); toggleQueue(true); };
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
  if (['library', 'liked', 'playlist', 'album', 'artist', 'home', 'search', 'remote-album'].includes(route().name)) rerender(true);
}

// queue panel
function toggleQueue(force) {
  const q = $('queue'); q.hidden = force === undefined ? !q.hidden : !force;
  $('queue-btn').classList.toggle('on', !q.hidden);
  drawQueue();
}
$('queue-btn').append(icon('queue')); $('queue-btn').onclick = () => toggleQueue();
$('queue-close').append(icon('close')); $('queue-close').onclick = () => toggleQueue(false);
function drawQueue() {
  if ($('queue').hidden) return;
  const list = $('queue-list');
  const item = (id, onplay, onremove, now) => {
    const t = T(id); if (!t) return null;
    return el('div', { class: `qi ${now ? 'now' : ''}`, onclick: onplay, oncontextmenu: (e) => { if (!t.preview) trackMenu(e, t); } }, cover(t),
      el('div', {}, el('b', { text: t.title }), el('small', { text: t.artist })),
      onremove ? iconBtn('close', 'Remove from queue', onremove) : el('span'));
  };
  const rest = Q.ctx.slice(Q.index + 1, Q.index + 61);
  list.replaceChildren(...[
    el('h3', { text: 'Now playing' }), Q.current ? item(Q.current, () => Q.toggle(), null, true) : el('p', { class: 'hint', text: 'Nothing playing' }),
    Q.upNext.length ? [el('h3', { text: 'Next in queue' }), Q.upNext.map((id, i) => item(id, () => { Q.upNext.splice(0, i); Q.next(); }, () => { Q.upNext.splice(i, 1); drawQueue(); Q.save(); }))] : null,
    rest.length ? [el('h3', { text: `Next from ${Q.label || 'list'}` }), rest.map((id, i) => item(id, () => { Q.index += i + 1; Q.load(Q.ctx[Q.index]); }, () => {
      const at = Q.index + 1 + i; const [rm] = Q.ctx.splice(at, 1); const oi = Q.orig.indexOf(rm); if (oi >= 0) Q.orig.splice(oi, 1); drawQueue(); Q.save();
    }))] : null,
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
});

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
  $('playlist-links').replaceChildren(...links);
  for (const a of document.querySelectorAll('[data-nav]')) a.classList.toggle('on', a.dataset.nav === r.name || (a.dataset.nav === 'search' && r.name === 'remote-album'));
}

// ----------------------------------------------------------------- routes ----
function route() {
  const h = location.hash.replace(/^#\/?/, '');
  const [path, query] = h.split('?');
  const [name, ...rest] = path.split('/');
  return { name: name || 'home', arg: rest.length ? decodeURIComponent(rest.join('/')) : '', params: new URLSearchParams(query || '') };
}
const scrolls = new Map();
let currentHash = null;
function render(soft = false) {
  if (!S.loaded) return;
  const r = route();
  const main = $('main');
  if (!soft && currentHash !== null) scrolls.set(currentHash, main.scrollTop);
  const view = { home: viewHome, search: viewSearch, library: viewLibrary, liked: viewLiked, downloads: viewDownloads, playlist: viewPlaylist,
    album: viewAlbum, artist: viewArtist, 'remote-album': viewRemoteAlbum }[r.name] || viewHome;
  const v = $('view');
  const top = main.scrollTop;
  const active = document.activeElement;
  const sel = active && 'selectionStart' in active ? [active.selectionStart, active.selectionEnd] : null;
  const node = view(r);
  if (node) {
    v.className = 'view'; v.replaceChildren(...[node].flat());
    if (v.querySelector('.hero')) v.classList.add('has-hero');
  }
  if (active && active !== document.body && active.isConnected && document.activeElement !== active) {
    active.focus({ preventScroll: true });
    if (sel) try { active.setSelectionRange(sel[0], sel[1]); } catch { /* */ }
  }
  if (soft) main.scrollTop = top;
  else if (currentHash !== location.hash) main.scrollTop = scrolls.get(location.hash) || 0;
  currentHash = location.hash;
  drawSidebar();
}
const rerender = (soft = true) => render(soft);
addEventListener('hashchange', () => { closeMenu(); if (window.innerWidth <= 1100) toggleQueue(false); render(); if (route().name === 'downloads') poll(); });

// ----------------------------------------------------------------- views -----
function greeting() {
  const h = new Date().getHours();
  return h < 5 ? 'Good night' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
}
function albumCard(a) {
  const ids = a.tracks.map((t) => t.id);
  return el('div', { class: 'card', onclick: () => { location.hash = `#/album/${encodeURIComponent(a.key)}`; } }, cover(a.cover),
    el('button', { type: 'button', class: 'play-big card-play', 'aria-label': `Play ${a.title}`, onclick: (e) => { e.stopPropagation(); Q.playList(ids, 0, a.title, `#/album/${encodeURIComponent(a.key)}`); } }, icon('play')),
    el('div', {}, el('b', { text: a.title }), el('small', { text: [a.year, a.artist].filter(Boolean).join(' · ') })));
}
function playlistCard(p) {
  return el('div', { class: 'card', onclick: () => { location.hash = `#/playlist/${p.id}`; } }, mosaic(p.covers),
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
  const tiles = [el('div', { class: 'tile', onclick: () => { location.hash = '#/liked'; } }, likedArt(), el('span', { text: 'Liked Songs' })),
    ...S.playlists.slice(0, 7).map((p) => el('div', { class: 'tile', onclick: () => { location.hash = `#/playlist/${p.id}`; } }, mosaic(p.covers), el('span', { text: p.name })))];
  out.push(el('div', { class: 'tiles' }, tiles));
  const recentAlbums = albums().sort((a, b) => b.added - a.added).slice(0, 12);
  if (recentAlbums.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Recently added' }), el('a', { href: '#/library?tab=albums', text: 'Show all' })), el('div', { class: 'cards' }, recentAlbums.map(albumCard)));
  const recent = all.filter((t) => t.last_played).sort((a, b) => b.last_played - a.last_played).slice(0, 8);
  if (recent.length) out.push(el('div', { class: 'section-head' }, el('h2', { text: 'Recently played' })), trackList(recent, { label: 'Recently played', href: '#/home', showAdded: false }));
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
    out.push(a.length ? el('div', { class: 'cards' }, a.map((x) => el('div', { class: 'card', onclick: () => { location.hash = `#/remote-album/${x.browse_id}`; } }, remoteCover(x.cover),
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
    return el('div', { class: `tr ${unavailable ? 'unavailable' : ''} ${pid != null && Q.current === pid ? 'playing' : ''}`, onclick: (e) => { if (!e.target.closest('a,button')) play(); } },
      el('div', { class: 'n' }, el('span', { class: 'idx', text: s.track_no || i + 1 }), pid != null ? iconBtn('play', 'Play', play, 'hover-play') : el('span')),
      el('div', { class: `t ${opts.noCover ? 'nocover' : ''}` }, opts.noCover ? null : remoteCover(s.cover),
        el('div', { class: 'tt' }, el('span', { class: 'title-text', text: s.title }), el('div', { class: 'sub' }, s.explicit ? el('span', { class: 'explicit', text: 'E' }) : null, el('span', { text: s.artist })))),
      el('div', { class: 'alb' }, opts.showAlbum && s.album ? (s.album_id ? el('a', { href: `#/remote-album/${s.album_id}`, text: s.album }) : s.album) : null),
      el('div', { class: 'd', text: dur(s.duration) }),
      el('div', { class: 'acts' }, action || dl));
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
    el('button', { class: 'btn ghost owner-only', type: 'button', onclick: () => $('file-input').click(), title: 'Add FLAC, MP3, M4A… files. Kept byte-for-byte.' }, icon('upload'), 'Upload'));
  const body = el('div', { style: { display: 'grid', gap: '16px' } });
  const draw = () => {
    const f = norm(filter.value);
    if (!S.tracks.size) return body.replaceChildren(emptyLibrary());
    if (tab === 'albums') {
      const list = albums().filter((a) => !f || norm(`${a.title} ${a.artist}`).includes(f)).sort((a, b) => sort === 'added' ? b.added - a.added : a.title.localeCompare(b.title));
      body.replaceChildren(list.length ? el('div', { class: 'cards' }, list.map(albumCard)) : el('p', { class: 'hint', text: 'No albums.' }));
    } else if (tab === 'artists') {
      const list = artists().filter((a) => !f || norm(a.name).includes(f));
      body.replaceChildren(el('div', { class: 'cards' }, list.map((a) => el('div', { class: 'card', onclick: () => { location.hash = `#/artist/${encodeURIComponent(a.name)}`; } }, cover(a.cover, 'round'),
        el('div', {}, el('b', { text: a.name }), el('small', { text: plural(a.tracks.length, 'song') }))))));
    } else if (tab === 'playlists') {
      body.replaceChildren(el('div', { class: 'cards' },
        el('div', { class: 'card', onclick: () => { location.hash = '#/liked'; } }, likedArt(), el('div', {}, el('b', { text: 'Liked Songs' }), el('small', { text: plural([...S.tracks.values()].filter((t) => t.liked).length, 'song') }))),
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
    playActions(ids, 'Liked Songs', '#/liked'),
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
  return [
    hero({ art: mosaic(p.covers), kind: 'Playlist', title: p.name, editable: !S.guest, onRename: rename, tintId: firstCover,
      meta: [el('span', { text: `${plural(rows.length, 'song')}${rows.length ? `, ${longDur(rows.reduce((a, t) => a + t.duration, 0))}` : ''}` })] }),
    playActions(ids, p.name, href, [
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
  try { await loadState(); } catch (e) { $('view').replaceChildren(el('div', { class: 'empty' }, el('p', { text: `Couldn't load your library: ${e.message}` }))); return; }
  Q.restore();
  render();
  poll();
  setInterval(() => { if (!document.hidden && !S.activeJobs) loadState().then(() => { if (route().name !== 'search') rerender(); }).catch(() => {}); }, 60000);
})();
