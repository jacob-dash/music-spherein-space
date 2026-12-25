// The player's rules without the page: what plays next, what to do when a song won't play, what counts as heard, and which
// device holds the queue. Nothing here touches the DOM, the network or a clock of its own, so tests/web checks it in
// plain Node; app.js does what it decides.
'use strict';
const Core = (() => {
  function shuffled(a, random = Math.random) {
    a = a.slice();
    for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(random() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; }
    return a;
  }

  // ---------------------------------------------------------------- queue ----
  // ctx: the list being played (shuffled or not), orig: the same list in its own order, index: the place in ctx,
  // upNext: songs put in front of the rest of the list, current: the song playing (it may come from upNext).
  // Methods that move on return the id to play now, or null when there is none.
  class Queue {
    // has(id): the song still exists. resolve(id): its present id (a song streamed first gets its library id later).
    constructor({ has = () => true, resolve = (id) => id, random = Math.random } = {}) {
      this.has = has; this.resolve = resolve; this.random = random;
      this.ctx = []; this.orig = []; this.index = -1; this.upNext = []; this.current = null;
      this.label = ''; this.href = ''; this.shuffle = false; this.repeat = 'off';
    }
    state() {
      const { ctx, orig, index, upNext, current, label, href, shuffle, repeat } = this;
      return { ctx, orig, index, upNext, current, label, href, shuffle, repeat };
    }
    // Takes a stored state back, without the songs that are gone. `current` is the caller's to start.
    setState(q) {
      const list = (a) => (Array.isArray(a) ? a.map(this.resolve) : []);
      Object.assign(this, { ctx: list(q.ctx), orig: list(q.orig), index: Number.isInteger(q.index) ? q.index : -1, upNext: list(q.upNext),
        label: String(q.label || ''), href: String(q.href || ''), shuffle: !!q.shuffle, repeat: ['all', 'one'].includes(q.repeat) ? q.repeat : 'off' });
      this.clean();
    }
    clean() {
      // the place in the list is kept even when the song at it is the one that went
      const before = this.ctx.slice(0, this.index + 1).filter(this.has).length;
      this.ctx = this.ctx.filter(this.has); this.orig = this.orig.filter(this.has); this.upNext = this.upNext.filter(this.has);
      this.index = before - 1;
    }
    relinkIds() {
      this.ctx = this.ctx.map(this.resolve); this.orig = this.orig.map(this.resolve); this.upNext = this.upNext.map(this.resolve);
    }
    setList(ids, start, label, href) {
      if (!ids.length) return null;
      start = Math.max(0, start);
      this.orig = ids.slice(); this.label = label || ''; this.href = href || '';
      if (this.shuffle) { this.ctx = [ids[start], ...shuffled(ids.filter((_, i) => i !== start), this.random)]; this.index = 0; }
      else { this.ctx = ids.slice(); this.index = start; }
      return this.ctx[this.index];
    }
    // A new list around the song already playing (a radio): it keeps playing, the list follows it.
    adoptList(ids, label, href) {
      this.orig = ids.slice(); this.label = label; this.href = href;
      this.ctx = this.shuffle ? [this.current, ...shuffled(ids.filter((id) => id !== this.current), this.random)] : ids.slice();
      this.index = Math.max(0, this.ctx.indexOf(this.current));
    }
    // The song after this one, moving there. Null at the end of the list.
    forward() {
      if (this.upNext.length) return this.upNext.shift();
      if (this.index + 1 < this.ctx.length) return this.ctx[++this.index];
      if (this.repeat === 'all' && this.ctx.length) {
        if (this.shuffle) this.ctx = shuffled(this.orig, this.random);
        this.index = 0;
        return this.ctx[0];
      }
      return null;
    }
    back() { return this.index > 0 ? this.ctx[--this.index] : null; }
    // The song that plays after this one, if it is known now.
    following() { return this.ahead(1)[0] ?? null; }
    // The next n songs, as far as they are known now.
    ahead(n) {
      if (this.repeat === 'one') return [];
      const list = [...this.upNext.slice(0, n), ...this.ctx.slice(this.index + 1, this.index + 1 + n)];
      if (this.repeat === 'all' && !this.shuffle) list.push(...this.ctx.slice(0, n));
      return list.slice(0, n).map((id) => this.resolve(id));
    }
    // On to a song further down either list.
    jumpNext(i) { this.upNext.splice(0, i); return this.forward(); }
    jumpList(i) { this.index += i + 1; return this.ctx[this.index] ?? null; }
    dropNext(i) { this.upNext.splice(i, 1); }
    dropList(i) {
      const [gone] = this.ctx.splice(this.index + 1 + i, 1);
      const at = this.orig.indexOf(gone);
      if (at >= 0) this.orig.splice(at, 1);
    }
    reshuffle(on) {
      this.shuffle = on;
      const cur = this.ctx[this.index];
      if (on) {
        const rest = shuffled(this.orig.filter((id) => id !== cur), this.random);
        this.ctx = cur != null ? [cur, ...rest] : rest;
        this.index = cur != null ? 0 : -1;
      } else { this.ctx = this.orig.slice(); this.index = this.ctx.indexOf(cur); }
    }
    nextRepeat() { this.repeat = { off: 'all', all: 'one', one: 'off' }[this.repeat]; }
  }

  // ------------------------------------------------------------- recovery ----
  // A song stopped with an error. The page first asks the server for that song (a `verdict`), because the <audio>
  // element gives the same error for a dead connection as for a broken file:
  //   'unreachable'  no answer, or the server is in trouble: wait and try the same spot again, for as long as it takes
  //   'signedout'    the sign-in ran out: stop here, nothing else will play either
  //   'gone'         the song isn't there: the next one
  //   'fine'         the server has it: try the same spot once more, then the AAC copy (a browser that claims Opus or
  //                  FLAC and can't), then the next one
  // Only a song that is really broken is passed over, and after MAX_BROKEN of them in a row playback stops: then it
  // isn't the songs.
  const MAX_BROKEN = 4;
  const PLAYED_ON = 3;   // seconds of playing that count as "it works again"
  class Recovery {
    constructor() { this.broken = 0; this.song(); }
    song() { this.tries = 0; this.again = false; this.aac = false; this.from = null; }
    chosen() { this.broken = 0; }
    // The song is playing at `time`: after a few seconds of that, trouble starts from zero again.
    playing(time) {
      if (this.from == null || time < this.from) { this.from = time; return; }
      if (time - this.from >= PLAYED_ON) { this.broken = 0; this.tries = 0; this.again = false; }
    }
    decide(verdict, canAac) {
      this.from = null;
      if (verdict === 'unreachable') return { act: 'wait', ms: Math.min(30000, 2000 * 2 ** this.tries++) };
      if (verdict === 'signedout') return { act: 'signin' };
      if (verdict === 'fine') {
        if (!this.again) { this.again = true; return { act: 'retry' }; }
        if (canAac && !this.aac) { this.aac = true; return { act: 'aac' }; }
      }
      return { act: ++this.broken >= MAX_BROKEN ? 'stop' : 'skip' };
    }
  }
  // What an answer to "do you have this song?" means. `r` is a fetch Response, or null when there was none.
  function verdict(r) {
    if (!r) return 'unreachable';
    // the gateway sends a page without a sign-in to its own address
    if (r.status === 401 || r.type === 'opaqueredirect') return 'signedout';
    if (r.ok) return 'fine';
    return r.status >= 500 || r.status === 429 || r.status === 408 ? 'unreachable' : 'gone';
  }

  // ------------------------------------------------------------ listening ----
  // One listen of one song: how much of it was really heard (jumps don't count) and how it ended.
  class Listen {
    constructor({ id, track, duration, now }) {
      Object.assign(this, { id, track, duration, started: now, heard: 0, time: null, at: now });
    }
    // The song plays and is at `time` (s) when the clock says `now` (ms).
    tick(time, now) {
      const moved = time - (this.time ?? time), passed = this.at == null ? -9 : (now - this.at) / 1000;
      if (moved > 0 && moved <= passed + 1.5) this.heard += moved;
      this.time = time; this.at = now;
    }
    // It paused, stalled or jumped: the way from here to the next tick was not heard, however long it took.
    broke() { this.at = null; }
    // The server's rule for a play that counts (db.rs, record_plays).
    get counts() { return this.heard > 30 || this.heard > this.duration / 2; }
    // Leaving a song in its last seconds is hearing it to the end, not skipping it.
    outcome(how) {
      return how === 'skipped' && this.duration - (this.time || 0) <= Math.min(10, this.duration / 10) ? 'finished' : how;
    }
    entry(how) { return { id: this.id, track_id: this.track, started: this.started, listened: Math.round(this.heard * 10) / 10, outcome: this.outcome(how) }; }
  }

  // Plays on their way to the server. They stay (box: {get, set}, this browser's storage) until it has them, so plays
  // made offline go out later. A play may be sent more than once, growing: the server keeps one row per id.
  const MAX_WAITING = 3000;
  class Outbox {
    constructor(box) { this.box = box; }
    all() { const a = this.box.get(); return Array.isArray(a) ? a : []; }
    put(entry) {
      const a = this.all().filter((x) => x.id !== entry.id);
      a.push(entry);
      this.box.set(a.slice(-MAX_WAITING));
    }
    batch(n) { return this.all().slice(0, n); }
    // The server has these. One that grew meanwhile stays, to go again.
    sent(batch) {
      const had = new Map(batch.map((x) => [x.id, x]));
      this.box.set(this.all().filter((x) => { const y = had.get(x.id); return !y || y.listened !== x.listened || y.outcome !== x.outcome; }));
    }
  }

  // -------------------------------------------------- one queue, many devices ----
  // Which device holds the server's queue, as this one last heard (listening.rs has the rules). `see` takes a session
  // from any answer and says whether the queue was just taken away from here by the button on another device: only
  // then must this one stop. Answers can arrive out of order: one older than what is known is ignored.
  class Holder {
    constructor(me) { this.me = me; this.held = false; this.epoch = -1; this.other = null; }
    see(session) {
      if (!session || session.epoch < this.epoch) return false;
      const lost = this.held && session.device !== this.me && session.taken_from.includes(this.me);
      this.epoch = session.epoch;
      this.held = session.device === this.me;
      this.other = this.held ? null : session;
      return lost;
    }
  }

  return { shuffled, Queue, Recovery, verdict, MAX_BROKEN, Listen, Outbox, Holder };
})();
if (typeof module !== 'undefined') module.exports = Core;
