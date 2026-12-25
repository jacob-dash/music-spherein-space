// The player's rules (web/core.js) in plain Node: node --test tests/web/*.test.mjs
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';

const { Queue, Recovery, verdict, MAX_BROKEN, Listen, Outbox, Skips, Holder } = createRequire(import.meta.url)('../../web/core.js');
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

// A list with similar songs behind it.
const kept = (opts) => { const q = queue([1, 2, 3], 1, opts); assert.equal(q.extend([11, 12, 13], 10), 3); return q; };

test('similar songs are wanted for the last few songs of a list, not while a repeat mode is on', () => {
  const q = queue([1, 2, 3, 4, 5], 0);
  assert.equal(q.short(3), false);
  q.index = 2;
  assert.equal(q.short(3), true);
  q.upNext = [9];
  assert.equal(q.short(3), false, 'what the listener queued plays first');
  q.upNext = [];
  for (const repeat of ['all', 'one']) { q.repeat = repeat; assert.equal(q.short(3), false, repeat); }
  q.repeat = 'off'; q.keep = false;
  assert.equal(q.short(3), false, 'switched off');
  assert.equal(new Queue().short(3), false, 'nothing plays');
});

test('they follow the list, and are looked for by its last songs and the last one added', () => {
  const q = queue([1, 2, 3], 1);
  assert.deepEqual(q.seeds(), [3, 2, 1]);
  q.extend([11, 3, 12, 12], 10);
  assert.deepEqual([q.ctx, q.more, q.orig], [[1, 2, 3, 11, 12], 2, [1, 2, 3]], 'none twice, none the list has');
  assert.deepEqual(q.seeds(), [12, 3, 2]);
  assert.deepEqual([step(q), step(q), step(q), step(q)], [3, 11, 12, null]);
  const one = new Queue(); one.current = 7;
  assert.deepEqual(one.seeds(), [7], 'a song without a list');
  one.extend([8], 10);
  assert.equal(step(one), 8);
});

test('the same song under another id is not added', () => {
  const name = (id) => ({ 'yt:x': 'a', 1: 'a' })[id] || id;
  const q = queue([1, 2], 1);
  q.extend(['yt:x', 5, 6], 1, name);
  assert.deepEqual(q.ctx, [1, 2, 5]);
});

test('when all similar songs have played, those longest ago come again', () => {
  const all = Array.from({ length: 30 }, (_, i) => i);
  const q = queue(all, 29);
  assert.equal(q.extend(all, 3), 3);
  assert.deepEqual(q.ctx.slice(30), [0, 1, 2]);
  assert.equal(queue([1, 2, 3, 4, 5, 6], 5).extend([3, 4], 10), 0, 'a few songs do not go round and round');
});

test('a small library keeps going: each song again after half of the others', () => {
  const all = Array.from({ length: 12 }, (_, i) => i + 1);
  const q = queue([99]);
  for (let i = 0; i < 60; i++) { if (q.short(3)) q.extend(all, 10); assert.ok(step(q) != null, `song ${i} of the evening`); }
  q.ctx.forEach((id, i) => assert.ok(!q.ctx.slice(Math.max(0, i - 6), i).includes(id), `${id} came back too soon`));
});

test('repeat all starts over before the similar songs, and drops them then', () => {
  const q = kept();
  q.repeat = 'all';
  assert.deepEqual([step(q), q.ahead(4)], [3, [1, 2, 3]]);
  assert.equal(q.following(), 1);
  assert.deepEqual([step(q), q.ctx, q.more], [1, [1, 2, 3], 0]);
  const at = kept();
  step(at); step(at); at.repeat = 'all';   // switched on at a similar song
  assert.equal(at.following(), 1);
  assert.equal(step(at), 1);
  const alone = new Queue(); alone.current = 7; alone.extend([8, 9], 10); alone.repeat = 'all';
  assert.deepEqual([step(alone), step(alone), step(alone)], [8, 9, 8], 'without a list they are all there is');
});

test('shuffling leaves the similar songs at the end', () => {
  const q = kept();
  q.reshuffle(true);
  assert.deepEqual([q.ctx[0], q.ctx.slice(3), q.more, q.index], [2, [11, 12, 13], 3, 0]);
  q.reshuffle(false);
  assert.deepEqual([q.ctx, q.index], [[1, 2, 3, 11, 12, 13], 1]);
  step(q); step(q); step(q);   // at 12
  for (const on of [true, false]) { q.reshuffle(on); assert.deepEqual([q.ctx[q.index], q.following(), q.more], [12, 13, 3]); }
});

test('removing, deleting and switching off keep count of them', () => {
  const gone = new Set();
  const q = kept({ has: (id) => !gone.has(id) });
  q.dropList(1);   // 11
  assert.deepEqual([q.ctx, q.more], [[1, 2, 3, 12, 13], 2]);
  q.dropList(0);   // 3
  assert.deepEqual([q.ctx, q.more, q.orig], [[1, 2, 12, 13], 2, [1, 2]]);
  gone.add(12); gone.add(1); q.clean();
  assert.deepEqual([q.ctx, q.more, q.index], [[2, 13], 1, 0]);
  q.setKeep(false);
  assert.deepEqual([q.ctx, q.more], [[2], 0]);
  const at = kept();
  step(at); step(at); at.setKeep(false);
  assert.deepEqual([at.ctx, at.more, step(at)], [[1, 2, 3, 11], 1, null], 'the one that plays stays');
  at.setList([5], 0);
  assert.deepEqual([at.ctx, at.more], [[5], 0], 'a new list has none');
});

test('they go along to another device, which plays the ones it is sure of first', () => {
  const q = kept();
  const there = new Queue({ sure: (id) => id !== 11 });
  there.setState(JSON.parse(JSON.stringify(q.state()))); there.current = 2;
  assert.deepEqual([there.ctx, there.more, there.keep, there.index], [[1, 2, 3, 12, 13, 11], 3, true, 1]);
  step(there); step(there);
  assert.equal(there.short(3), true, 'one sure song left');
  there.extend([14], 10);
  assert.deepEqual(there.ctx.slice(there.index), [12, 13, 14, 11]);
  q.setKeep(false);
  there.setState(q.state());
  assert.equal(there.keep, false);
  there.setState({ ctx: [1], index: 0, more: 99 });
  assert.deepEqual([there.more, there.keep], [1, true], 'nonsense, and a queue from before the switch');
});

test('streamed songs skipped lately are remembered until heard or a week old', () => {
  let kept = [];
  const s = new Skips({ get: () => kept, set: (v) => { kept = v; } }), day = 86400000;
  s.note('a', true, 0); s.note('b', true, day); s.note('c', true, day); s.note('c', false, day);
  assert.deepEqual([...s.ids(2 * day)], ['a', 'b']);
  assert.deepEqual([...s.ids(7.5 * day)], ['b']);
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
