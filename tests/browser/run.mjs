// The player in a real browser against the real server: node tests/browser/run.mjs [words of a run's name]
// Needs a scratch database (see harness.mjs), ffmpeg on PATH, and the HEAVY rule of the PC: one browser at a time.
// SHOTS=<folder> keeps a screenshot of each layout.
import assert from 'node:assert/strict';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { sleep, startBrowser, startProxy, startServer } from './harness.mjs';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const only = process.argv.slice(2).join(' ');
const runs = [];
const run = (name, fn) => runs.push([name, fn]);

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

let server, proxy, browser, failed = 0;
try {
  server = await startServer(repo);
  proxy = await startProxy(server.port);
  browser = await startBrowser();
  for (const [name, fn] of runs.filter(([n]) => n.includes(only))) {
    const pages = [];
    const open = async (opts) => { const p = await browser.open(proxy.url, opts); pages.push(p); return p; };
    proxy.restore(); proxy.answer = null; proxy.log.length = 0;
    try {
      await fn({ open, proxy });
      for (const p of pages) assert.deepEqual(p.errors, [], 'no script errors');
      console.log(`ok    ${name}`);
    } catch (e) { failed++; console.log(`FAIL  ${name}\n      ${e.message}`); }
    for (const p of pages) await p.close();
  }
} finally {
  await browser?.stop();
  proxy?.stop();
  server?.stop();
}
process.exit(failed ? 1 : 0);
