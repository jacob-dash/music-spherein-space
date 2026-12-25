# music

music.spherein.space: a private Spotify-style library. Rust server (axum); search from YouTube Music, audio from
yt-dlp (never re-encoded), files in the library folder, the index in PostgreSQL. Served from k3s (one replica);
the Windows task is the rollback. README.md covers features, API, access model and deployment. Facts about this
machine (ports, paths, secrets, cluster) are in the owner's private notes (SPHERE.md).

## Build and test safely
- Live copies run from `dist/` and `target/release`. Never build with `--release` while checking a change: use
  `cargo build|clippy|test --target-dir target/agent-check`.
- `cargo test --target-dir target/agent-check` runs the unit tests; the PostgreSQL tests skip without
  `MUSIC_TEST_DATABASE_URL`. That URL must select the `music_test` schema (the tests empty every table they see):
  never point it at the live schema.
- `web/core.js` holds the player's rules without DOM, network or clock: change queue, recovery, listening or takeover
  behaviour there, with a test in `tests/web/core.test.mjs` (`node --test tests/web/core.test.mjs`). `tests/browser/run.mjs`
  runs the page in headless Chromium against a real server on the scratch database (one browser at a time).
- Playback changes must also pass the iPhone runs, best in WebKit too (`MUSIC_PLAYWRIGHT`, README). `tests/browser/iphone.js`
  has the iPhone's rules from WebKit's source: extend it from there, not from memory.
- `web/tv.js` is a generated copy: change it in the auth repo's `clients/` and run `npm run clients:sync` there.
- The `legacy` feature (SQLite importer) is only for the Windows rollback build.
- `.githooks/pre-push` runs clippy and the unit tests (`SPHERE_CHECKS=off` skips it).

## Errors
- Panics and 500s are recorded once per problem in the table `sphere_errors` (`src/sphere_errors.rs`, a generated copy:
  change it in the auth repo's `clients/` and run `npm run clients:sync` there).
- Report the route's template, never the path that was asked for.

## Deploy and rollback
- Deploy: `apply-music.sh` in the cluster kit (build + apply). Rollback: `cutover-music.ps1 -Rollback` (and
  `-ToSqlite`). Only the owner deploys. See SPHERE.md.

## Never
- Never let two copies download: only the copy holding the PostgreSQL leader advisory lock runs downloads. A copy
  beside the pod serves but must not take over jobs.
- Never treat a loopback Host as the owner by itself: loopback writes need `X-Music-Token` (the local token file,
  owner-only), and a loopback Host from a non-loopback peer is nobody. Only v2 assertions are trusted.
- Guests only play and like: no plays, last-played or owner likes in their answers; their likes go to
  `guest_likes`; `/api/jobs`, history, look back, mixes, the shared queue and new conversions are refused to them. API keys (amr "api") are read-only.
- Tools (yt-dlp, ffmpeg) run with a cleared environment (`TOOL_ENV` allowlist): never pass the server's secrets on.
- Never move the shared queue or stop a device except by "Continue here" (`src/listening.rs` has the rules).
- Never put local paths in error text shown to callers (they are scrubbed on purpose).
- Never run deploy, apply, install or restart scripts, or a server binary against live ports or data, while working
  on a change.

## Bugs and regressions
- Before fixing a bug, write a test that fails because of it, then fix it and watch the test pass. Keep the test.
- For a production incident, reproduce it locally from the live state (a copy of the data, never the live store) before changing code, and call it fixed only when that same reproduction is clean.
