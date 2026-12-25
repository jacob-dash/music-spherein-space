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
  // more: how many songs at the end of ctx are similar ones, added so that the music goes on (keep) when the list ends.
  // They are not in orig: shuffling leaves them at the end, and with "repeat all" the list starts over before them.
  // Methods that move on return the id to play now, or null when there is none.
  class Queue {
    // has(id): the song still exists. resolve(id): its present id (a song streamed first gets its library id later).
    // sure(id): this device can play it whatever happens (a locked phone may not stream from YouTube).
    constructor({ has = () => true, resolve = (id) => id, sure = () => true, random = Math.random } = {}) {
      this.has = has; this.resolve = resolve; this.sure = sure; this.random = random;
      this.ctx = []; this.orig = []; this.index = -1; this.upNext = []; this.current = null;
      this.label = ''; this.href = ''; this.shuffle = false; this.repeat = 'off';
      this.more = 0; this.keep = true;
      this.list = 0;   // counts the lists played: songs asked for one don't belong in the next
    }
    state() {
      const { ctx, orig, index, upNext, current, label, href, shuffle, repeat, more, keep } = this;
      return { ctx, orig, index, upNext, current, label, href, shuffle, repeat, more, keep };
    }
    // How much of ctx is the list itself.
    get own() { return this.ctx.length - this.more; }
    // Where ctx ends for now: "repeat all" starts over before the similar songs, unless there is nothing else.
    get end() { return this.repeat === 'all' && this.own ? this.own : this.ctx.length; }
    // Takes a stored state back, without the songs that are gone. `current` is the caller's to start.
    setState(q) {
      const list = (a) => (Array.isArray(a) ? a.map(this.resolve) : []);
      Object.assign(this, { ctx: list(q.ctx), orig: list(q.orig), index: Number.isInteger(q.index) ? q.index : -1, upNext: list(q.upNext),
        label: String(q.label || ''), href: String(q.href || ''), shuffle: !!q.shuffle, repeat: ['all', 'one'].includes(q.repeat) ? q.repeat : 'off' });
      this.more = Number.isInteger(q.more) ? Math.min(Math.max(q.more, 0), this.ctx.length) : 0;
      this.keep = q.keep !== false;
      this.list++;
      this.clean(); this.surest();
    }
    clean() {
      // the place in the list is kept even when the song at it is the one that went
      const before = this.ctx.slice(0, this.index + 1).filter(this.has).length;
      this.more = this.ctx.slice(this.own).filter(this.has).length;
      this.ctx = this.ctx.filter(this.has); this.orig = this.orig.filter(this.has); this.upNext = this.upNext.filter(this.has);
      this.index = before - 1;
    }
    relinkIds() {
      this.ctx = this.ctx.map(this.resolve); this.orig = this.orig.map(this.resolve); this.upNext = this.upNext.map(this.resolve);
    }
    setList(ids, start, label, href) {
      if (!ids.length) return null;
      start = Math.max(0, start);
      this.more = 0; this.list++;
      this.orig = ids.slice(); this.label = label || ''; this.href = href || '';
      if (this.shuffle) { this.ctx = [ids[start], ...shuffled(ids.filter((_, i) => i !== start), this.random)]; this.index = 0; }
      else { this.ctx = ids.slice(); this.index = start; }
      return this.ctx[this.index];
    }
    // A new list around the song already playing (a radio): it keeps playing, the list follows it.
    adoptList(ids, label, href) {
      this.orig = ids.slice(); this.label = label; this.href = href;
      this.more = 0; this.list++;
      this.ctx = this.shuffle ? [this.current, ...shuffled(ids.filter((id) => id !== this.current), this.random)] : ids.slice();
      this.index = Math.max(0, this.ctx.indexOf(this.current));
    }
    // The song after this one, moving there. Null at the end of the list.
    forward() {
      if (this.upNext.length) return this.upNext.shift();
      if (this.index + 1 < this.end) return this.ctx[++this.index];
      if (this.repeat === 'all' && this.ctx.length) {
        if (!this.own) this.orig = this.ctx.slice();
        this.ctx = this.shuffle ? shuffled(this.orig, this.random) : this.ctx.slice(0, this.end);
        this.index = 0; this.more = 0;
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
      const list = [...this.upNext.slice(0, n), ...this.ctx.slice(this.index + 1, this.end).slice(0, n)];
      if (this.repeat === 'all' && !this.shuffle) list.push(...this.ctx.slice(0, this.end).slice(0, n));
      return list.slice(0, n).map((id) => this.resolve(id));
    }
    // On to a song further down either list.
    jumpNext(i) { this.upNext.splice(0, i); return this.forward(); }
    jumpList(i) { this.index += i + 1; return this.ctx[this.index] ?? null; }
    dropNext(i) { this.upNext.splice(i, 1); }
    dropList(i) {
      const added = this.index + 1 + i >= this.own;
      const [gone] = this.ctx.splice(this.index + 1 + i, 1);
      if (added) { this.more = Math.max(0, this.more - 1); return; }
      const at = this.orig.indexOf(gone);
      if (at >= 0) this.orig.splice(at, 1);
    }
    reshuffle(on) {
      this.shuffle = on;
      const added = this.ctx.slice(this.own), past = this.index - this.own;   // past >= 0: at one of the similar songs
      const cur = past < 0 ? this.ctx[this.index] : null;
      if (on) {
        const rest = shuffled(this.orig.filter((id) => id !== cur), this.random);
        this.ctx = cur != null ? [cur, ...rest] : rest;
        this.index = cur != null ? 0 : -1;
      } else { this.ctx = this.orig.slice(); this.index = this.ctx.indexOf(cur); }
      if (past >= 0) this.index = this.ctx.length + past;
      this.ctx.push(...added);
    }
    nextRepeat() { this.repeat = { off: 'all', all: 'one', one: 'off' }[this.repeat]; }

    // Whether similar songs are wanted now: fewer than n songs left, and nothing else the listener chose goes on.
    short(n) {
      if (!this.keep || this.repeat !== 'off' || this.current == null) return false;
      const from = this.index + 1;
      return this.upNext.length + Math.max(0, this.own - from) + this.ctx.slice(Math.max(from, this.own)).filter(this.sure).length < n;
    }
    // The songs to look for similar ones to, most important first: the list's last ones, and the last one added, so that
    // it moves on little by little.
    seeds(n = 3) {
      const last = this.ctx.slice(0, this.own).slice(-n).reverse();
      return [...new Set([...this.ctx.slice(this.own).slice(-1), ...last, ...this.upNext.slice(-1), this.current])].filter((id) => id != null).slice(0, n);
    }
    // Adds up to n of these similar songs (best first) and says how many. None that this queue has, until
    // there are no others: then those furthest back, half as many songs away as the answer is long (a small library goes on),
    // but at least 5 (or a few songs would go round and round). name(id): what makes two ids the same song.
    extend(ids, n, name = (id) => id) {
      const again = Math.max(5, Math.min(20, ids.length >> 1));
      const names = (list) => new Set(list.map(name));
      const all = names([...this.ctx, ...this.upNext, this.current]), late = names([...this.ctx.slice(Math.max(0, this.index + 1 - again)), ...this.upNext, this.current]);
      const picked = new Map();
      for (const not of [all, late]) for (const id of ids) {
        const k = name(id);
        if (picked.size < n && this.has(id) && !not.has(k) && !picked.has(k)) picked.set(k, id);
      }
      this.ctx.push(...picked.values()); this.more += picked.size;
      this.surest();
      return picked.size;
    }
    // The similar songs still to come, those this device is sure to play first.
    surest() {
      const from = Math.max(this.index + 1, this.own), rest = this.ctx.splice(from);
      this.ctx.push(...rest.filter((id) => this.sure(id)), ...rest.filter((id) => !this.sure(id)));
    }
    // Off takes the similar songs still to come away again.
    setKeep(on) {
      this.keep = on;
      if (on) return;
      const own = this.own;
      this.ctx.length = Math.max(own, this.index + 1);
      this.more = this.ctx.length - own;
    }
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

  // Songs passed over before their half that the server hears nothing of: streamed ones, and a guest's. Kept in this
  // browser (box, as above) for SKIP_DAYS, or until one is heard to the end.
  const SKIP_DAYS = 7, MAX_SKIPS = 300;
  class Skips {
    constructor(box) { this.box = box; }
    all(now) { const a = this.box.get(); return (Array.isArray(a) ? a : []).filter(([, at]) => now - at < SKIP_DAYS * 86400000); }
    note(id, skipped, now) {
      const a = this.all(now).filter(([x]) => x !== id);
      if (skipped) a.push([id, now]);
      this.box.set(a.slice(-MAX_SKIPS));
    }
    ids(now) { return new Set(this.all(now).map(([id]) => id)); }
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

  return { shuffled, Queue, Recovery, verdict, MAX_BROKEN, Listen, Outbox, Skips, Holder };
})();
if (typeof module !== 'undefined') module.exports = Core;
