// The player in a real browser against the real server: node tests/browser/run.mjs [words of a run's name]
// Needs a scratch database (see harness.mjs), ffmpeg on PATH, and the HEAVY rule of the PC: one browser at a time.
// SHOTS=<folder> keeps a screenshot of each layout.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { sleep, startBrowser, startProxy, startServer } from './harness.mjs';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const only = process.argv.slice(2).join(' ');
const runs = [];
const run = (name, fn, chromiumOnly = '') => runs.push([name, fn, chromiumOnly]);   // chromiumOnly: why

// The first songs of the album, from the first; the player's state.
const PLAY = "Q.playList(S.order.slice().sort((a, b) => T(a).track_no - T(b).track_no), 0, 'Tones', '#/library')";
const now = (page) => page.eval("({ title: T(Q.current)?.title, time: P.time, moving: !audio.paused && audio.readyState > 2 })");
const playing = (page, title, past = 1) => page.until(`${title} plays`, `T(Q.current)?.title === '${title}' && !audio.paused && audio.readyState > 2 && audio.currentTime > ${past}`);

run('a lost connection keeps the song and its place, then carries on', async ({ open, proxy }) => {
  const page = await open();
  await page.eval(PLAY);
  await playing(page, 'Song 1');
  await page.eval('P.time = 60');
  await playing(page, 'Song 1', 60.5);
  proxy.drop();
  await page.eval('P.time = 90');   // not loaded yet: the browser has to ask for it now
  await sleep(45000);   // Chromium itself tries for half a minute before it says the song failed
  const lost = await now(page);
  assert.equal(lost.title, 'Song 1', 'still the same song');
  assert.ok(Math.abs(lost.time - 90) < 3, `kept its place (${lost.time})`);
  proxy.restore();
  await page.until('it carries on', "T(Q.current).title === 'Song 1' && !audio.paused && audio.readyState > 2 && audio.currentTime > 90.5 && audio.currentTime < 110", 40000);
});

run('the next song is waited for too, not skipped over', async ({ open, proxy }) => {
  const page = await open();
  await page.eval(PLAY);
  await playing(page, 'Song 1');
  proxy.drop();
  await page.eval('Q.next()');
  await sleep(12000);
  assert.equal((await now(page)).title, 'Song 2', 'still the song that was asked for');
  proxy.restore();
  await page.until('it plays', "T(Q.current).title === 'Song 2' && !audio.paused && audio.readyState > 2 && audio.currentTime > 1", 40000);
});

run('a browser that knows it is offline waits too', async ({ open, proxy }) => {
  const page = await open();
  await page.eval(PLAY);
  await playing(page, 'Song 1');
  await page.offline(true);   // tells the page; audio still gets through, so the connection is cut as well
  proxy.drop();
  await page.eval('Q.next()');
  await sleep(6000);
  assert.equal((await now(page)).title, 'Song 2');
  assert.match(await page.eval("$('np').textContent"), /Waiting for the connection/);
  proxy.restore();
  await page.offline(false);
  await playing(page, 'Song 2');
});

run('songs that are gone are passed over, but not the whole queue', async ({ open, proxy }) => {
  const page = await open();
  proxy.answer = (req) => (/^\/stream\//.test(req.url) ? { status: 404 } : null);
  await page.eval(PLAY);
  await page.until('it gives up', "/Several songs/.test($('toast').textContent)", 30000);
  assert.deepEqual(await page.eval('({ title: T(Q.current).title, playing: Q.playing })'), { title: 'Song 4', playing: false });
});

run('a server in trouble is waited for, not skipped over', async ({ open, proxy }) => {
  const page = await open();
  proxy.answer = (req) => (/^\/stream\//.test(req.url) ? { status: 503 } : null);
  await page.eval(PLAY);
  await sleep(5000);
  assert.equal((await now(page)).title, 'Song 1');
  proxy.answer = null;
  await playing(page, 'Song 1');
});

run('songs kept offline play without a connection, and their plays arrive later', async ({ open, proxy }) => {
  const page = await open();
  await page.eval("Promise.all([...S.tracks.values()].filter((t) => ['Song 7', 'Song 8'].includes(t.title) && !t.liked).map(like))");
  await page.until('the service worker', 'navigator.serviceWorker.controller', 15000);
  await page.eval("Offline.toggle('liked')");
  await page.until('both songs saved', "caches.open('music-offline').then((c) => c.keys()).then((k) => k.filter((r) => /stream/.test(r.url)).length === 2)", 30000);
  await page.go();   // so that the worker keeps the library list
  const before = await page.eval("api('/api/history').then((j) => j.plays.length)");
  proxy.drop();
  await page.go();
  await page.eval("Q.playList([...S.tracks.values()].filter((t) => t.liked).sort((a, b) => a.track_no - b.track_no).map((t) => t.id), 0, 'Liked Songs', '#/liked')");
  await playing(page, 'Song 7');
  await playing(page, 'Song 8', 3);
  assert.ok(await page.eval("store.get('plays', []).length >= 1"), 'the play waits here');
  await sleep(4000);
  proxy.restore();
  await page.eval("dispatchEvent(new Event('online'))");
  await page.until('the server has both', `api('/api/history').then((j) => j.plays.length === ${before} + 2)`);
  const plays = await page.eval("api('/api/history').then((j) => j.plays.slice(0, 2).map((p) => [p.title, p.outcome, p.listened > 4]))");
  assert.deepEqual(plays, [['Song 8', 'finished', true], ['Song 7', 'finished', true]]);
  assert.deepEqual(await page.eval("store.get('plays', [])"), []);
}, 'Playwright\'s WebKit has no service worker here');

run('the queue moves to another device by the button only', async ({ open }) => {
  const desk = await open();
  await desk.eval(PLAY);
  await playing(desk, 'Song 1');
  await desk.eval('P.time = 40');
  await desk.until('the desk holds the queue', 'Shared.holder.held');
  await sleep(1500);
  const phone = await open({ size: { width: 390, height: 844, mobile: true } });
  await phone.until('the offer', "!$('elsewhere').hidden && /Song 1/.test($('elsewhere').textContent) && /Playing on/.test($('elsewhere').textContent)");
  if (process.env.SHOTS) await phone.shot(path.join(process.env.SHOTS, 'phone-offer.png'));
  // something of its own started on the phone leaves the desk alone
  await phone.eval("Q.playList([S.order.find((id) => T(id).title === 'Song 5')], 0, 'x', '#/library')");
  await playing(phone, 'Song 5', 2);
  assert.equal(await phone.eval('Shared.holder.held'), false);
  await sleep(11000);
  assert.deepEqual([(await now(desk)).title, (await now(desk)).moving], ['Song 1', true]);
  await phone.eval('P.pause()');
  await phone.until('the offer again', "!$('elsewhere').hidden");
  await phone.eval("$('take-over').click()");
  await phone.until('it goes on there', "T(Q.current).title === 'Song 1' && !audio.paused && audio.currentTime > 50 && Q.ctx.length === 8");
  await desk.until('the desk stops', '!Q.playing && audio.paused', 15000);
  await sleep(11000);
  assert.deepEqual([(await now(desk)).moving, (await now(phone)).moving], [false, true], 'and stays so');
  // and back
  await desk.until('the desk offers it', "Shared.look().then(() => !$('elsewhere').hidden)");
  await desk.eval("$('take-over').click()");
  await playing(desk, 'Song 1', 55);
  await phone.until('the phone stops', '!Q.playing && audio.paused', 15000);
  // paused, it is free: pressing play on the phone is enough
  await desk.eval('P.pause()');
  await sleep(1500);
  await phone.eval('Q.toggle()');
  await phone.until('the phone holds it', 'Q.playing && Shared.holder.held');
  await sleep(1000);
  assert.equal((await now(desk)).moving, false);
});

// Four days of listening, sent as a device would that was offline: songs 1 to 6 through, song 2 skipped once.
const SEED = `api('/api/plays', { body: { device_id: 'seeded-device', device: 'Phone', plays: [0, 1, 2, 3].flatMap((d) => [1, 2, 3, 4, 5, 6].map((n) => ({
  id: 'seed-play-' + d + '-' + n, track_id: S.order.find((id) => T(id).title === 'Song ' + n), age: d * 86400 + (7 - n) * 130 + 60,
  listened: d === 0 && n === 2 ? 12 : 118, outcome: d === 0 && n === 2 ? 'skipped' : 'finished' }))) } }).then(() => loadState())`;

run('mixes and the history show what was played, and why', async ({ open }) => {
  const page = await open();
  await page.eval(SEED);
  await page.eval('Mixes.at = 0; rerender()');
  await page.until('the mixes', "[...document.querySelectorAll('.card b')].some((b) => b.textContent === 'On repeat')");
  await page.eval("location.hash = '#/mix/repeat'");
  await page.until('why each song is there', "/Heard 4 times in the last 30 days/.test($('view').textContent) && /Heard 3 times/.test($('view').textContent)");
  if (process.env.SHOTS) { await sleep(300); await page.shot(path.join(process.env.SHOTS, 'mix.png')); }
  await page.eval("location.hash = '#/history'");
  await page.until('the history', "/Most played/.test($('view').textContent) && /skipped after 0:12/.test($('view').textContent) && document.querySelectorAll('.day').length >= 4");
  if (process.env.SHOTS) { await sleep(300); await page.shot(path.join(process.env.SHOTS, 'history.png')); }
});

run('nothing sticks out on a phone', async ({ open }) => {
  const page = await open({ size: { width: 390, height: 844, mobile: true } });
  await page.eval(SEED);
  await page.eval(PLAY);
  await playing(page, 'Song 1');
  for (const hash of ['#/home', '#/history', '#/mix/repeat', '#/library', '#/album/x']) {
    await page.eval(`location.hash = '${hash}'`);
    await sleep(1200);
    if (process.env.SHOTS) await page.shot(path.join(process.env.SHOTS, `phone-${hash.slice(2).replace(/\W/g, '-')}.png`));
    assert.deepEqual(await page.eval("[document.documentElement.scrollWidth, $('main').scrollWidth - $('main').clientWidth]"), [390, 0], hash);
  }
  await page.eval("$('np').firstElementChild.click()");
  await page.until('the full player', "!$('full').hidden");
  await page.eval("$('full-close').click()");
  await page.until('closed again', "$('full').hidden");
});

const IPHONE = { size: { width: 390, height: 844, mobile: true }, script: fs.readFileSync(path.join(repo, 'tests/browser/iphone.js'), 'utf8') };
const OLD_IPHONE = { ...IPHONE, script: `window.OLD_IPHONE = true;\n${IPHONE.script}` };

run('an iPhone gets levelled songs, others the stored file', async ({ open }) => {
  for (const [name, device] of [['new', IPHONE], ['before iOS 15.4', OLD_IPHONE]]) {
    const phone = await open(device);
    await phone.eval("location.hash = '#/library'");
    await phone.until('the songs', "document.querySelector('.tr')");
    assert.equal(await phone.eval("getComputedStyle($('volume')).display"), 'none', `${name}: no slider`);
    await phone.eval(`addEventListener('click', () => { ${PLAY}; }, { once: true })`);
    await phone.tap('#view h1');
    await phone.until('it plays', "T(Q.current).title === 'Song 1' && !audio.paused && audio.currentTime > 1", 60000);
    assert.match(await phone.eval('audio.currentSrc'), /\/stream\/\d+\?level=1$/, name);
    await phone.eval('P.time = 60');
    await playing(phone, 'Song 1', 61);
    await phone.eval('P.pause()');
  }
  const desk = await open();
  await desk.eval(PLAY);
  await playing(desk, 'Song 1');
  assert.match(await desk.eval('audio.currentSrc'), /\/stream\/\d+$/);
});

// Each song's copy takes 8 s to make, from when it is first asked for. In a pocket nothing can be tapped, and a page that
// falls silent is put to sleep: every next song has to be there already.
run('a locked iPhone goes from song to song without a silence', async ({ open, proxy }) => {
  const made = new Map();
  proxy.before = (req) => {
    const id = /^\/stream\/(\d+)\?/.exec(req.url)?.[1];
    if (!id) return null;
    if (!made.has(id)) made.set(id, sleep(8000));
    return made.get(id);
  };
  const phone = await open(IPHONE);
  await phone.eval(`addEventListener('click', () => { ${PLAY}; }, { once: true })`);
  await phone.tap('#view h1');
  await phone.until('it plays', "T(Q.current).title === 'Song 1' && !audio.paused && audio.currentTime > 1", 60000);
  await sleep(25000);
  // the longest silence from here on, looked at 20 times a second
  await phone.eval("(() => { window.QUIET = 0; let at = -1, since = performance.now(); setInterval(() => { const now = performance.now(); if (!audio.paused && audio.currentTime !== at) { at = audio.currentTime; since = now; } QUIET = Math.max(QUIET, now - since); }, 50); })()");
  await phone.eval('P.time = 117');
  await playing(phone, 'Song 2', 2);
  await phone.eval('LOCK_SCREEN.nexttrack()');
  await playing(phone, 'Song 3', 2);
  await phone.eval('LOCK_SCREEN.pause()');
  await phone.until('paused', '!Q.playing');
  const quiet = await phone.eval('QUIET');
  assert.ok(quiet < 2000, `silent for ${Math.round(quiet)} ms`);
  await phone.eval('LOCK_SCREEN.play()');
  await playing(phone, 'Song 3', 3);
  assert.equal(await phone.eval('navigator.mediaSession.metadata.title'), 'Song 3');
  await phone.eval('P.pause()');   // so that the queue is free for the next run
  await sleep(1500);
});

run('one tap on "Continue here" is enough on an iPhone', async ({ open }) => {
  const desk = await open();
  await desk.eval(PLAY);
  await playing(desk, 'Song 1');
  await desk.eval('P.time = 40');
  await desk.until('the desk holds the queue', 'Shared.holder.held');
  await sleep(1500);
  for (const kept of [false, true]) {   // the second time the phone has a queue of its own, paused
    const phone = await open(IPHONE);
    if (kept) {
      await phone.eval("Q.load(Q.setList(S.order, 4, 'x', '#/library'), 20, false)");
      await phone.go();
      await phone.until('its own song', "audio.getAttribute('src')");
    }
    await phone.until('the offer', "!$('elsewhere').hidden");
    await phone.tap('#take-over');
    await phone.until('it goes on there', "T(Q.current).title === 'Song 1' && !audio.paused && audio.currentTime > 40.5", 20000);
    await desk.until('the desk stops', '!Q.playing && audio.paused', 15000);
    await phone.eval('P.pause()');
    await sleep(1500);
    await desk.until('the desk has it back', "Shared.look().then(() => !$('elsewhere').hidden)");
    await desk.eval("$('take-over').click()");
    await playing(desk, 'Song 1', 41);
    await phone.close();
  }
  await desk.eval('P.pause()');   // so that the queue is free for the next run
  await sleep(1500);
});

const asked = (proxy) => proxy.log.filter((l) => /\/api\/similar/.test(l));
const TITLES = "Q.ctx.map((id) => T(id).title)";
const ID = (n) => `S.order.find((id) => T(id).title === 'Song ${n}')`;
const ONLY = (n) => `Q.playList([${ID(n)}], 0, 'One song', '#/library')`;

run('similar songs follow a list that ran out, and move along with the queue', async ({ open, proxy }) => {
  const desk = await open();
  const ids = await desk.eval(`[${ID(1)}, ${ID(3)}, ${ID(5)}]`);
  proxy.answer = (req) => (/^\/api\/similar/.test(req.url) ? { status: 200, body: { songs: [{ track_id: ids[0] }, { video_id: 'streamed001', title: 'From YouTube', artist: 'Someone', duration: 100 }, { track_id: ids[1] }, { track_id: ids[2] }] } } : null);
  await desk.eval('toggleQueue(true)');
  await desk.eval(ONLY(7));   // 5 seconds long
  await desk.until('they are in the queue', "/Similar songs.*Song 1.*From YouTube.*Song 3/s.test($('queue-list').textContent)");
  if (process.env.SHOTS) await desk.shot(path.join(process.env.SHOTS, 'similar.png'));
  assert.equal(await desk.eval('Q.current'), await desk.eval(ID(7)), 'while the song still plays');
  await playing(desk, 'Song 1', 2);
  await desk.until('the desk holds the queue', 'Shared.holder.held');
  await sleep(1500);
  assert.equal(asked(proxy).length, 1);
  assert.doesNotMatch(asked(proxy)[0], /library=1/);
  const phone = await open({ size: { width: 390, height: 844, mobile: true }, userAgent: 'Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36' });
  await phone.until('the offer', "!$('elsewhere').hidden");
  proxy.answer = null;
  await phone.eval("$('take-over').click()");
  await playing(phone, 'Song 1', 2);
  assert.deepEqual((await phone.eval(TITLES)).slice(0, 4), ['Song 7', 'Song 1', 'Song 3', 'Song 5'], 'library songs first on a phone');
  assert.ok((await phone.eval(TITLES)).includes('From YouTube'), 'the streamed one is still there');
  await phone.eval('toggleQueue(true)');
  await phone.until('shown there too', "/Similar songs.*Song 3.*From YouTube/s.test($('queue-list').textContent)");
  if (process.env.SHOTS) await phone.shot(path.join(process.env.SHOTS, 'similar-phone.png'));
  await desk.until('the desk stops', '!Q.playing && audio.paused', 15000);
  const before = await desk.eval(TITLES);
  await phone.eval(`Q.load(Q.jumpList(1))`);   // two left: the phone asks
  await phone.until('the phone added more', "Q.more > 4", 20000);
  assert.match(asked(proxy).at(-1), /library=1/);
  await sleep(3000);
  assert.deepEqual(await desk.eval(TITLES), before, 'the desk added nothing');
  assert.equal(await phone.eval('Q.ctx.filter((id) => T(id).preview).length'), 1, 'and only library songs');
  await phone.eval('P.pause()');
  await sleep(1500);
});

run('a repeat mode goes first, and switched off the music ends with the list', async ({ open, proxy }) => {
  const page = await open();
  const LIST = `Q.playList([${ID(7)}, ${ID(8)}], 0, 'Two songs', '#/library')`;
  await page.eval(`Q.cycleRepeat(); ${LIST}`);
  await playing(page, 'Song 8', 1);
  await playing(page, 'Song 7', 1);
  assert.deepEqual([asked(proxy), await page.eval('Q.repeat')], [[], 'all']);
  await page.eval('Q.cycleRepeat(); Q.cycleRepeat()');
  await page.until('off again, they come', 'Q.more > 0');
  await page.eval("toggleQueue(true); $('keep').click()");
  assert.deepEqual(await page.eval(TITLES), ['Song 7', 'Song 8']);
  await page.until('it ends', "!Q.playing && audio.paused && T(Q.current).title === 'Song 8'", 20000);
  const n = asked(proxy).length;
  await sleep(2000);
  assert.deepEqual([asked(proxy).length, await page.eval('Q.playing')], [n, false]);
});

// The answer takes longer than the song: the music goes on when it is there, without a tap.
run('a locked iPhone goes on with library songs after the last one', async ({ open, proxy }) => {
  proxy.before = (req) => (/^\/api\/similar/.test(req.url) ? sleep(8000) : null);
  const phone = await open({ ...IPHONE, userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1' });
  await phone.eval(`addEventListener('click', () => { ${ONLY(7)}; }, { once: true })`);
  await phone.tap('#view h1');
  await phone.until('it plays', "T(Q.current).title === 'Song 7' && !audio.paused", 60000);
  await phone.until('it goes on by itself', "T(Q.current).title !== 'Song 7' && !audio.paused && audio.currentTime > 1", 60000);
  assert.match(asked(proxy)[0], /library=1/);
  assert.equal(await phone.eval('Q.ctx.some((id) => T(id).preview)'), false);
  await phone.eval('P.pause()');
  await sleep(1500);
});

run('a TV remote reaches everything', async ({ open, proxy }) => {
  const page = await open({ size: { width: 1920, height: 1080 }, userAgent: 'Mozilla/5.0 (SMART-TV; Linux; Tizen 7.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/94.0 TV Safari/537.36' });
  const at = () => page.eval("(() => { const a = document.activeElement; return { cls: a.className, id: a.id, text: a.textContent.slice(0, 40), inView: $('view').contains(a) }; })()");
  await page.eval(SEED);
  assert.ok((await at()).inView, 'the first focus is in the page, not the sidebar');
  if (process.env.SHOTS) await page.shot(path.join(process.env.SHOTS, 'tv-home.png'));
  await page.eval("location.hash = '#/library'");
  await sleep(500);
  await page.eval(`location.hash = '#/album/' + encodeURIComponent(albumKey(T(S.order[0])))`);
  await sleep(800);
  assert.match((await at()).cls, /play-big/, 'an album opens on its play button');
  for (let i = 0; i < 3; i++) { await page.key('ArrowDown'); await sleep(150); }
  const row = await at();
  assert.match(row.cls, /^tr/, `down reaches the songs (${JSON.stringify(row)})`);
  await page.key('Enter', 'Enter', 13);
  await page.until('OK plays it', `Q.playing && document.activeElement.textContent.includes(T(Q.current).title)`);
  assert.match((await at()).cls, /^tr .*playing/, 'the focus is still on that row');
  await page.key('ArrowRight'); await page.key('ArrowRight');
  assert.match((await at()).cls, /more/, 'right reaches its buttons');
  await page.key('Enter', 'Enter', 13);
  await page.until('its menu', "document.activeElement.closest('.menu')");
  if (process.env.SHOTS) await page.shot(path.join(process.env.SHOTS, 'tv-album.png'));
  await page.key('Backspace', 'Backspace', 8);
  await page.until('Back closes the menu', "!document.querySelector('.menu')");
  assert.match((await at()).cls, /more/, 'and returns to the button');
  await page.key('ArrowDown');
  assert.match((await at()).cls, /^tr/, 'down goes to the next row');
  const t = await page.eval('P.time');
  await page.key('MediaFastForward', '', 417);
  await page.until('fast forward', `P.time > ${t} + 9`);
  await page.key('MediaPlayPause', '', 10252);
  await page.until('pause', '!Q.playing');
  await page.eval("$('np').firstElementChild.focus()");
  await page.key('Enter', 'Enter', 13);
  await page.until('the full player', "!$('full').hidden && document.activeElement.id === 'full-pp'");
  if (process.env.SHOTS) { await sleep(300); await page.shot(path.join(process.env.SHOTS, 'tv-full.png')); }
  await page.key('Backspace', 'Backspace', 8);
  await page.until('Back closes it', "$('full').hidden");
  assert.ok(await page.eval("location.hash.startsWith('#/album/')"), 'and stays on the album');
  await page.key('Backspace', 'Backspace', 8);
  await page.until('Back again leaves the album', "location.hash === '#/library'");
}, 'the keys of a TV remote');

let server, proxy, browser, failed = 0;
try {
  server = await startServer(repo);
  proxy = await startProxy(server.port);
  browser = await startBrowser();
  for (const [name, fn, chromiumOnly] of runs.filter(([n]) => n.includes(only))) {
    if (browser.webkit && chromiumOnly) { console.log(`skip  ${name}: ${chromiumOnly}`); continue; }
    const pages = [];
    const open = async (opts) => { const p = await browser.open(proxy.url, opts); pages.push(p); return p; };
    proxy.restore(); proxy.answer = proxy.before = null; proxy.log.length = 0;
    try {
      await fn({ open, proxy });
      for (const p of pages) assert.deepEqual(p.errors, [], 'no script errors');
      console.log(`ok    ${name}`);
    } catch (e) { failed++; console.log(`FAIL  ${name}\n      ${e.message}`); }
    if (process.env.DEBUG_STATE) for (const p of pages) console.log('state', await p.eval(process.env.DEBUG_STATE).catch((e) => e.message));
    for (const p of pages) await p.close();
  }
} finally {
  await browser?.stop();
  proxy?.stop();
  server?.stop();
}
process.exit(failed ? 1 : 0);
