// What an iPhone does differently, put over a desktop browser before the page's own script runs. From WebKit's source
// (HTMLMediaElement.cpp, MediaElementSession.cpp):
//   - the volume is locked at 1. Setting it reads back as set until the next task, then it is 1 again. Since iOS 15.4 the
//     selector :volume-locked says so (window.OLD_IPHONE = true before this: a version without it).
//   - an <audio> element plays only from a tap. play() or load() in a tap frees that element for good; a song that ends
//     on a freed one lets play() through for a second. Stricter than WebKit, which also lets a tap last through some waits.
//   - the lock screen's buttons are the page's mediaSession handlers: kept in window.LOCK_SCREEN.
// Not here: iOS putting a silent page in the background to sleep. Runs check that there is no silence instead.
(() => {
  const media = HTMLMediaElement.prototype, set = new WeakMap(), free = new WeakSet();
  let tap = false, ended = -1e9;
  Object.defineProperty(media, 'volume', {
    get() { return set.has(this) ? set.get(this) : 1; },
    set(v) { const first = !set.has(this); set.set(this, v); if (first) setTimeout(() => set.delete(this), 0); },
  });
  const matches = Element.prototype.matches;
  Element.prototype.matches = function (s) {
    if (s !== ':volume-locked') return matches.call(this, s);
    if (window.OLD_IPHONE) throw new DOMException(`'${s}' is not a valid selector`, 'SyntaxError');
    return this instanceof HTMLMediaElement;
  };
  for (const type of ['click', 'touchend', 'keydown']) addEventListener(type, (e) => { if (e.isTrusted) { tap = true; setTimeout(() => { tap = false; }, 0); } }, true);
  addEventListener('ended', (e) => { if (free.has(e.target)) ended = performance.now(); }, true);
  const { play, load } = media;
  media.load = function () { if (tap) free.add(this); return load.call(this); };
  media.play = function () {
    if (tap) free.add(this);
    if (free.has(this) || performance.now() - ended < 1000) return play.call(this);
    window.REFUSED = (window.REFUSED || 0) + 1;
    return Promise.reject(new DOMException('The request is not allowed by the user agent', 'NotAllowedError'));
  };
  window.LOCK_SCREEN = {};
  const session = { metadata: null, playbackState: 'none', setPositionState() {}, setActionHandler(k, fn) { window.LOCK_SCREEN[k] = () => { tap = true; try { fn({}); } finally { tap = false; } }; } };
  Object.defineProperty(navigator, 'mediaSession', { value: session, configurable: true });
  window.MediaMetadata ??= class { constructor(o) { Object.assign(this, o); } };
})();
