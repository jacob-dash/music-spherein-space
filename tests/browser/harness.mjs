// The browser runs' tools: a headless Chromium driven over CDP, a real server on the test database, and a proxy
// between them whose connection can be cut. No packages: Node's own fetch and WebSocket.
//
//   MUSIC_TEST_DATABASE_URL   a scratch database, schema music_test (the server run empties it)
//   MUSIC_WEB                 serve the page from this folder instead of the one built into the server
//   MUSIC_TEST_EXE            a test build made before, instead of building now
//   MUSIC_BROWSER             the browser's exe (default: Playwright's newest headless Chromium)
//   MUSIC_PLAYWRIGHT          the folder of an installed `playwright` package: run in its WebKit (Safari's engine) instead
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export async function until(what, fn, ms = 15000, every = 100) {
  const end = Date.now() + ms;
  let last;
  for (;;) {
    try { last = await fn(); if (last) return last; } catch (e) { last = e.message; }
    if (Date.now() > end) throw new Error(`timed out waiting: ${what} (last: ${JSON.stringify(last)})`);
    await sleep(every);
  }
}
const freePort = () => new Promise((resolve) => {
  const s = net.createServer().listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)); });
});

// ---------------------------------------------------------------- server ----
export async function startServer(repo) {
  if (!process.env.MUSIC_TEST_DATABASE_URL) throw new Error('MUSIC_TEST_DATABASE_URL is not set');
  const port = await freePort();
  const data = fs.mkdtempSync(path.join(os.tmpdir(), 'music-browser-'));
  // the test exe itself, so that stopping it stops the server (cargo would leave it running)
  const build = () => execFileSync('cargo', ['test', '-j', '4', '--target-dir', 'target/agent-check', '--no-run', '--message-format=json-render-diagnostics'],
    { cwd: repo, stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1 << 28 }).toString();
  const exe = process.env.MUSIC_TEST_EXE || build().split('\n').filter((l) => l.startsWith('{')).map((l) => JSON.parse(l)).filter((m) => m.executable && m.profile?.test).pop().executable;
  const child = spawn(exe, ['serve_for_the_browser_runs', '--ignored', '--nocapture'],
    { cwd: repo, env: { ...process.env, MUSIC_BROWSER_PORT: String(port), MUSIC_BROWSER_DATA: data }, stdio: ['ignore', 'inherit', 'inherit'] });
  let died = false;
  child.on('exit', () => { died = true; });
  const stop = () => { child.kill(); try { fs.rmSync(data, { recursive: true, force: true }); } catch { /* still closing */ } };
  try {
    await until('the server', async () => { if (died) return true; return (await fetch(`http://127.0.0.1:${port}/livez`)).ok; }, 90000, 300);
    if (died) throw new Error('the server stopped at once');
  } catch (e) { stop(); throw e; }
  return { port, stop };
}

// Browser -> proxy -> server. It adds the local write token, and `cut` drops every connection and refuses new ones
// (the browser still says it is online: a dead tunnel, a router without internet).
export async function startProxy(target) {
  const socks = new Set();
  const state = { cut: false, log: [], answer: null, before: null };   // before: an async step ahead of the server's answer
  const srv = http.createServer(async (req, res) => {
    if (state.cut) return req.socket.destroy();
    state.log.push(`${req.method} ${req.url}`);
    if (state.before) { await state.before(req); if (res.destroyed) return; }
    const own = state.answer?.(req);
    if (own) { res.writeHead(own.status, { 'content-type': 'application/json' }); return res.end(JSON.stringify(own.body ?? {})); }
    const file = process.env.MUSIC_WEB && path.join(process.env.MUSIC_WEB, req.url === '/' ? 'index.html' : path.basename(req.url.split('?')[0]));
    const type = file && !/^\/(api|stream|cover)\//.test(req.url) && { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' }[path.extname(file)];
    if (type && fs.existsSync(file)) { res.writeHead(200, { 'content-type': `${type}; charset=utf-8`, 'cache-control': 'no-cache' }); return res.end(fs.readFileSync(file)); }
    const up = http.request({ host: '127.0.0.1', port: target, method: req.method, path: req.url,
      headers: { ...req.headers, 'x-music-token': 'ab'.repeat(32) } }, (r) => {
      res.writeHead(r.statusCode, r.headers);
      r.pipe(res);
      r.on('error', () => res.destroy());
    });
    up.on('error', () => res.destroy());
    res.on('close', () => up.destroy());
    req.pipe(up);
  });
  srv.on('connection', (s) => { if (state.cut) return s.destroy(); socks.add(s); s.on('close', () => socks.delete(s)); s.on('error', () => {}); });
  await new Promise((r) => srv.listen(0, '127.0.0.1', r));
  return Object.assign(state, {
    url: `http://127.0.0.1:${srv.address().port}/`,
    drop() { state.cut = true; for (const s of socks) s.destroy(); },
    restore() { state.cut = false; },
    stop() { for (const s of socks) s.destroy(); srv.close(); },
  });
}

// --------------------------------------------------------------- browser ----
function browserExe() {
  if (process.env.MUSIC_BROWSER) return process.env.MUSIC_BROWSER;
  const root = path.join(process.env.LOCALAPPDATA || '', 'ms-playwright');
  const dir = fs.readdirSync(root).filter((d) => d.startsWith('chromium_headless_shell-')).sort((a, b) => a.split('-')[1] - b.split('-')[1]).pop();
  return path.join(root, dir, 'chrome-headless-shell-win64', 'chrome-headless-shell.exe');
}
export async function startBrowser() {
  if (process.env.MUSIC_PLAYWRIGHT) return startWebKit(process.env.MUSIC_PLAYWRIGHT);
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'music-chromium-'));
  const child = spawn(browserExe(), ['--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--mute-audio',
    '--autoplay-policy=no-user-gesture-required', '--disable-gpu', 'about:blank'], { stdio: 'ignore' });
  let ws;
  const stop = async () => {
    try { ws?.send(JSON.stringify({ id: 1e9, method: 'Browser.close' })); } catch { /* gone */ }
    await sleep(500);
    try { execFileSync('taskkill', ['/T', '/F', '/PID', String(child.pid)], { stdio: 'ignore' }); } catch { /* already closed */ }
    for (let i = 0; i < 10; i++) { try { fs.rmSync(profile, { recursive: true, force: true }); break; } catch { await sleep(300); } }
  };
  try {
    const file = path.join(profile, 'DevToolsActivePort');
    const [port, wsPath] = await until('the browser', () => fs.existsSync(file) && fs.readFileSync(file, 'utf8').trim().split('\n'), 30000);
    ws = new WebSocket(`ws://127.0.0.1:${port}${wsPath}`);
    await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  } catch (e) { await stop(); throw e; }
  let n = 0;
  const waiting = new Map(), listeners = new Set();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id) { const w = waiting.get(m.id); waiting.delete(m.id); if (w) m.error ? w.no(new Error(m.error.message)) : w.ok(m.result); } else for (const l of listeners) l(m);
  };
  const send = (method, params = {}, sessionId) => new Promise((ok, no) => { waiting.set(++n, { ok, no }); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });

  // A page of its own profile (another "device"): size {width, height, mobile}, userAgent, script run before the page's own.
  async function open(url, opts = {}) {
    const { browserContextId } = await send('Target.createBrowserContext');
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId });
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
    const cdp = (method, params) => send(method, params, sessionId);
    const errors = [];
    listeners.add((m) => {
      if (m.sessionId !== sessionId) return;
      if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text);
    });
    await cdp('Page.enable'); await cdp('Runtime.enable'); await cdp('Network.enable');
    const size = { width: 1280, height: 800, mobile: false, ...opts.size };
    await cdp('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1 });
    if (size.mobile) await cdp('Emulation.setTouchEmulationEnabled', { enabled: true });
    if (opts.userAgent) await cdp('Network.setUserAgentOverride', { userAgent: opts.userAgent });
    if (opts.script) await cdp('Page.addScriptToEvaluateOnNewDocument', { source: opts.script });
    const page = {
      errors, cdp,
      async eval(expression) {
        const r = await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true });
        if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
        return r.result.value;
      },
      until: (what, expression, ms) => until(what, () => page.eval(expression), ms),
      async go(to = url) { await cdp('Page.navigate', { url: to }); await until('the library', () => page.eval("typeof S !== 'undefined' && S.loaded")); await sleep(300); },
      async offline(on) { await cdp('Network.emulateNetworkConditions', { offline: on, latency: 0, downloadThroughput: -1, uploadThroughput: -1 }); },
      async key(key, code = key, keyCode = 0) {
        await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: keyCode, text: key === 'Enter' ? '\r' : undefined });
        await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: keyCode });
      },
      async shot(file) { const { data } = await cdp('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(file, Buffer.from(data, 'base64')); },
      // a real tap or click on it, which counts as one for the rules about playing
      async tap(selector) {
        const [x, y] = await page.eval(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); e.scrollIntoView({ block: 'center' }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
        for (const type of ['mousePressed', 'mouseReleased']) await cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
      },
      close: () => send('Target.disposeBrowserContext', { browserContextId }).catch(() => {}),
    };
    await page.go();
    return page;
  }
  return { open, stop };
}

// The same page object over Playwright's WebKit.
async function startWebKit(folder) {
  const { webkit } = await import(pathToFileURL(path.join(folder, 'index.mjs')).href);
  const browser = await webkit.launch();
  async function open(url, opts = {}) {
    const { mobile, ...viewport } = { width: 1280, height: 800, mobile: false, ...opts.size };
    const context = await browser.newContext({ viewport, hasTouch: !!mobile, isMobile: !!mobile, userAgent: opts.userAgent });
    if (opts.script) await context.addInitScript({ content: opts.script });
    const p = await context.newPage(), errors = [];
    p.on('pageerror', (e) => errors.push(e.stack || e.message));
    const page = {
      errors,
      eval: (expression) => p.evaluate(expression),
      until: (what, expression, ms) => until(what, () => page.eval(expression), ms),
      async go(to = url) { await p.goto(to); await until('the library', () => page.eval("typeof S !== 'undefined' && S.loaded")); await sleep(300); },
      offline: (on) => context.setOffline(on),
      key: (key) => p.keyboard.press(key),
      shot: (file) => p.screenshot({ path: file }),
      tap: (selector) => p.click(selector),   // p.tap sends touches only, which this build makes no click of
      close: () => context.close(),
    };
    await page.go();
    return page;
  }
  return { open, stop: () => browser.close(), webkit: true };
}
