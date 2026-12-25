// The player's rules (web/core.js) in plain Node: node --test tests/web/*.test.mjs
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';

const { Queue, Recovery, verdict, MAX_BROKEN, Listen, Outbox, Holder } = createRequire(import.meta.url)('../../web/core.js');
const queue = (ids = [1, 2, 3, 4], start = 0, opts) => { const q = new Queue(opts); q.current = q.setList(ids, start, 'List', '#/x'); return q; };
const step = (q) => { const id = q.forward(); if (id != null) q.current = id; return id; };

test('a list plays to its end, songs put in front go first, repeat starts over', () => {
  const q = queue([1, 2, 3], 1);
  q.upNext.push(9, 8);
  assert.deepEqual([step(q), step(q), step(q), step(q)], [9, 8, 3, null]);
  assert.equal(q.index, 2, 'the end is not left');
  q.repeat = 'all';
  assert.equal(step(q), 1);
});

test('going back stops at the first song', () => {
  const q = queue([1, 2], 1);
  assert.deepEqual([q.back(), q.back()], [1, null]);
});

test('the song after this one is known without moving there', () => {
  const q = queue([1, 2], 0);
  assert.equal(q.following(), 2);
  q.upNext.push(7);
  assert.equal(q.following(), 7);
  q.repeat = 'one';
  assert.equal(q.following(), null);
  Object.assign(q, { repeat: 'all', upNext: [], index: 1 });
  assert.equal(q.following(), 1);
  q.shuffle = true;
  assert.equal(q.following(), null, 'a shuffled list is shuffled again first');
});

test('the next few songs, as far as they are known', () => {
  const q = queue([1, 2, 3, 4]);
  q.forward();
  assert.deepEqual(q.ahead(3), [3, 4]);
  q.upNext = [9];
  assert.deepEqual(q.ahead(2), [9, 3]);
  q.repeat = 'all';
  assert.deepEqual(q.ahead(5), [9, 3, 4, 1, 2]);
  q.shuffle = true;
  assert.deepEqual(q.ahead(5), [9, 3, 4], 'a shuffled list is shuffled again first');
  q.repeat = 'one';
  assert.deepEqual(q.ahead(2), []);
});

test('shuffle keeps the song playing and every other song once, and gives the order back', () => {
  const q = queue([1, 2, 3, 4, 5], 2);
  q.reshuffle(true);
  assert.equal(q.ctx[0], 3);
  assert.deepEqual(q.ctx.slice().sort(), [1, 2, 3, 4, 5]);
  q.reshuffle(false);
  assert.deepEqual([q.ctx, q.index], [[1, 2, 3, 4, 5], 2]);
});

test('jumping and removing in either part of the queue', () => {
  const q = queue([1, 2, 3, 4, 5], 0);
  q.upNext = [6, 7, 8];
  assert.equal(q.jumpNext(1), 7);
  assert.deepEqual(q.upNext, [8]);
  q.dropNext(0);
  q.dropList(1);   // the 3
  assert.deepEqual([q.upNext, q.ctx, q.orig], [[], [1, 2, 4, 5], [1, 2, 4, 5]]);
  assert.equal(q.jumpList(1), 4);
});

test('a deleted song leaves the queue and the place in it stays', () => {
  const gone = new Set();
  const q = queue([1, 2, 3, 4], 2, { has: (id) => !gone.has(id) });
  gone.add(1); q.clean();
  assert.equal(q.ctx[q.index], 3);
  gone.add(3); q.clean();
  assert.equal(q.forward(), 4, 'the song at the place itself went: the next one is still next');
});

test('a stored queue comes back, and nonsense in it does no harm', () => {
  const q = queue([1, 2, 3], 1);
  q.repeat = 'all'; q.upNext = [3];
  const r = new Queue({ has: (id) => id !== 1, resolve: (id) => (id === 'yt:a' ? 2 : id) });
  r.setState(JSON.parse(JSON.stringify(q.state())));
  assert.deepEqual([r.ctx, r.index, r.upNext, r.repeat, r.label], [[2, 3], 0, [3], 'all', 'List']);
  r.setState({ ctx: 'no', index: 'x', repeat: 'loop', upNext: null, orig: ['yt:a'] });
  assert.deepEqual([r.ctx, r.index, r.upNext, r.repeat, r.orig], [[], -1, [], 'off', [2]]);
});

test('without a connection it waits, longer each time, and never moves on', () => {
  const r = new Recovery();
  const waits = Array.from({ length: 50 }, () => r.decide('unreachable', true));
  assert.ok(waits.every((d) => d.act === 'wait'));
  assert.deepEqual(waits.slice(0, 6).map((d) => d.ms), [2000, 4000, 8000, 16000, 30000, 30000]);
  assert.equal(r.decide('fine', true).act, 'retry', 'back: the same file at the same spot, not a conversion');
});

test('a file the browser cannot play: once more, then the AAC copy, then the next song', () => {
  const r = new Recovery();
  assert.deepEqual(['fine', 'fine', 'fine'].map((v) => r.decide(v, true).act), ['retry', 'aac', 'skip']);
  r.song();
  assert.deepEqual(['fine', 'fine'].map((v) => r.decide(v, false).act), ['retry', 'skip'], 'no copy to be had');
});

test('broken songs in a row stop playback instead of running through the queue', () => {
  const r = new Recovery();
  const acts = [];
  for (let i = 0; i < MAX_BROKEN; i++) { r.song(); acts.push(r.decide('gone', true).act); }
  assert.deepEqual(acts, [...Array(MAX_BROKEN - 1).fill('skip'), 'stop']);
  r.chosen(); r.song();
  assert.equal(r.decide('gone', true).act, 'skip', 'choosing a song starts the count again');
  r.song(); r.playing(0); r.playing(5);
  assert.equal(r.broken, 0, 'so does a song that plays');
});

test('an error at the same spot again is not a fresh start', () => {
  const r = new Recovery();
  r.playing(60); r.decide('fine', true);
  r.playing(60); r.playing(60.4);
  assert.equal(r.decide('fine', true).act, 'aac');
});

test('what the server answered', () => {
  const v = (status, type = 'basic') => verdict({ status, type, ok: status >= 200 && status < 300 });
  assert.equal(verdict(null), 'unreachable');
  assert.deepEqual([206, 401, 404, 403, 502, 503, 429].map((s) => v(s)),
    ['fine', 'signedout', 'gone', 'gone', 'unreachable', 'unreachable', 'unreachable']);
  assert.equal(v(0, 'opaqueredirect'), 'signedout');
});

const listen = (duration = 200) => new Listen({ id: 'x', track: 1, duration, now: 0 });
const play = (l, from, to, now) => { for (let t = from; t <= to; t += 0.25) l.tick(t, now + (t - from) * 1000); return now + (to - from) * 1000; };

test('only what was heard counts, not what was jumped over', () => {
  const l = listen();
  let now = play(l, 0, 20, 0);
  assert.equal(l.counts, false);
  now = play(l, 150, 165, now + 100);       // a jump ahead
  l.broke();
  now = play(l, 100, 105, now + 60000);     // a jump back, after a pause
  assert.equal(l.heard, 40);
  assert.equal(l.counts, true);
});

test('a jump ahead during a long pause is not heard', () => {
  const l = listen();
  const now = play(l, 0, 5, 0);
  l.broke();
  play(l, 100, 103, now + 120000);
  assert.equal(l.heard, 8);
});

test('a page in the background that hears of the time only now and then still counts it', () => {
  const l = listen();
  l.tick(0, 0); l.tick(9, 9000); l.tick(20, 20000);
  assert.equal(l.heard, 20);
});

test('how a listen ended', () => {
  const l = listen();
  play(l, 0, 60, 0);
  assert.equal(l.outcome('skipped'), 'skipped');
  play(l, 185, 193, 61000);
  assert.equal(l.outcome('skipped'), 'finished', 'left in its last seconds');
  assert.equal(l.outcome('stopped'), 'stopped');
  const short = listen(20);
  play(short, 0, 11, 0);
  assert.equal(short.outcome('skipped'), 'skipped', 'ten seconds are half of a short song');
});

test('plays wait until the server has them, and one that grew goes again', () => {
  let kept = null;
  const o = new Outbox({ get: () => kept, set: (v) => { kept = v; } });
  o.put({ id: 'a', listened: 31, outcome: 'stopped' });
  o.put({ id: 'b', listened: 5, outcome: 'skipped' });
  const batch = o.batch(10);
  o.put({ id: 'a', listened: 200, outcome: 'finished' });
  o.sent(batch);
  assert.deepEqual(kept, [{ id: 'a', listened: 200, outcome: 'finished' }]);
  o.sent(o.batch(10));
  assert.deepEqual(kept, []);
});

test('a device stops only when its queue was taken by the button, once', () => {
  const h = new Holder('me');
  h.see({ device: 'me', epoch: 1 });
  assert.equal(h.held, true);
  const taken = { device: 'tv', epoch: 2, taken_from: ['me'] };
  assert.equal(h.see(taken), true);
  assert.equal(h.see(taken), false, 'pressing play here afterwards is not stopped again');
  assert.equal(h.other.device, 'tv');
  h.see({ device: 'me', epoch: 3 });
  assert.equal(h.see(taken), false, 'an old answer changes nothing');
  assert.equal(h.held, true);
  assert.equal(h.see({ device: 'tv', epoch: 4, taken_from: [] }), false, 'it was idle and another device started: nobody took it');
  assert.equal(h.see(null), false);
  const first = new Holder('me');
  first.see({ device: 'me', epoch: 1 });
  assert.equal(first.see({ device: 'phone', epoch: 3, taken_from: ['me', 'tv'] }), true, 'it has moved on twice before this one heard');
});
