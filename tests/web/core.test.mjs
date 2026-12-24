// The player's rules (web/core.js) in plain Node: node --test tests/web/*.test.mjs
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';

const { Queue, Recovery, verdict, MAX_BROKEN } = createRequire(import.meta.url)('../../web/core.js');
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
