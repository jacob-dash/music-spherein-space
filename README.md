<img src="assets/icon.svg" width="64" height="64" alt="">

# music.spherein.space

A private, Spotify-style music library: search YouTube Music's catalogue, download the
audio once, then play it from any browser (or the home screen) behind the sphere-auth sign-in.

```
browser ─► Cloudflare ─► cloudflared ─► sphere-auth :8700 (enforce) ─► sphere-music :8860
                                                                        ├ YouTube Music search (its web API)
                                                                        ├ yt-dlp ─► ffmpeg -c copy ─► library folder
                                                                        └ PostgreSQL index (DATABASE_URL)
```

## What it does

- **Search** songs and albums (YouTube Music's own catalogue: official audio, album track lists).
  Results show what's already in the library.
- **Play before it's downloaded**: clicking a song from search or a YouTube Music album plays it
  straight away through YouTube's embedded player (hidden), while the server downloads it ahead of
  anything else queued. When the file lands, playback moves to the local copy at the same spot.
  If YouTube won't embed a song, it starts as soon as the download finishes.
- **Paste a link**: YouTube / YouTube Music videos, playlists and albums, SoundCloud, Bandcamp.
  **Spotify** and **Deezer** playlist, album or track links are imported by matching each
  song on YouTube Music (artist, title, length; Spotify's page lists up to 100 songs of a playlist,
  Deezer's API up to 500). Deezer short links (link.deezer.com) must be opened first and the full
  address pasted. Songs already in the library or already waiting in the queue are reused, not
  downloaded twice.
- **Upload** your own files (drag and drop anywhere): FLAC, ALAC, WAV, MP3, Opus… kept byte-for-byte.
- **Play**: queue, shuffle, repeat, liked songs, playlists (drag to reorder, drag songs onto a
  playlist in the sidebar), albums, artists, play counts, lock-screen / media-key controls,
  loudness levelling, keyboard (Space, Shift+←/→ seek, Ctrl+←/→ skip, `/` search).
  Installable to a phone's home screen.

## Audio quality

Nothing is ever re-encoded. yt-dlp takes the best audio stream the source has (on YouTube that
is Opus at roughly 130–160 kbit/s, format 251, the highest YouTube serves without Premium) and
ffmpeg only moves it into a tagged file (`-c copy`), so the stored audio is bit-for-bit what the
source sent. FLAC/ALAC uploads stay lossless. Each track's loudness (EBU R128) is measured once;
the player turns loud tracks down towards -14 LUFS instead of compressing anything.

Browsers that can't play Opus or FLAC (older Safari) get a 256 kbit/s AAC copy made on first play
and cached in `%LOCALAPPDATA%\sphere-music\cache`; the original file is untouched.

Missing album, track number, year or cover are filled from Deezer's public catalogue.

## Library layout

```
%USERPROFILE%\Music\Sphere Music\
  Daft Punk\Discovery\01 One More Time.opus
  Daft Punk\Discovery\cover.jpg                (one cover per album, 1200 px)
  Rick Astley\Singles\Rick Astley - Song.opus  (+ Song.jpg)
```

Plain files any player can open. `MUSIC_LIBRARY` and `SPHERE_MUSIC_DATA` override the folders.

## Index and the cluster (since 2026-12-09)

The index lives in PostgreSQL (database `music`, `DATABASE_URL`; on Windows, without that variable,
the `DATABASE_URL` line of `Infrastructure\data\sphere-k8s\secrets\music.env`). TLS through rustls
with the cluster CA named by `sslrootcert`. Schema: numbered migrations in `src/db.rs`, applied at
start under an advisory lock (`schema_migrations`). Track and cover paths are stored relative to the
library, so the same rows serve the Windows exe and the pod. If the database can't be reached the
server still starts, answers `/healthz` 503 and retries; it never starts on an empty index.

- **Old index:** `cargo build --release --features legacy`, then
  `sphere-music --import-legacy <data folder> [--mirror] [--rename]` (idempotent upserts that keep
  ids; `--mirror` also deletes rows not in the file; `--rename` makes `music.db`
  `music.before-postgres.db` once the counts match).
- **Cluster:** `Dockerfile` (distroless, non-root; static ffmpeg, yt-dlp's Linux build and QuickJS
  for YouTube's challenges, downloads checked by `scripts/fetch-tools.py`), manifests and scripts in
  `sphere-server\k8s` (`apps/music`, `apply-music.sh`, `cutover-music.ps1`). In a pod the library is
  mounted from Windows at `/library`; only a loopback peer is "this PC", which there means
  `sk -n sphere port-forward svc/music 8860:8860` (plus `X-Music-Token`).
- Tests that touch PostgreSQL run with `MUSIC_TEST_DATABASE_URL` set to a URL selecting the
  `music_test` schema (`...&options=-c%20search_path%3Dmusic_test`); they empty what they see.

## Running it

| | |
| --- | --- |
| Service | scheduled task **SphereMusic** (`scripts/install.ps1` builds, installs and registers it). It starts the exe directly at logon and **every minute if it is not running** |
| Binary | `dist\sphere-music.exe` in this project (Rust, windowed build with no console, about 5 MB, ~16 MB RAM idle) |
| Tools | `yt-dlp.exe` in `%LOCALAPPDATA%\sphere-music\bin`: the installer fetches a pinned release, checked against the SHA-256 kept in the script; it updates itself daily (`yt-dlp -U`). Uses Node for YouTube's player script. ffmpeg/ffprobe from `PATH` |
| Data | `%LOCALAPPDATA%\sphere-music\`: `server-YYYY-MM-DD.log` (one per day, 14 kept), `local-token.txt` (owner-only), `cache\`, `tmp\`; the index is in PostgreSQL |
| Gateway | `music.spherein.space` in sphere-auth's `sphere.config.json`, `enforce` (icons and manifest open) |
| Tunnel | the shared script in auth-spherein-space: `npm run tunnel-add -- music.spherein.space` (or `node scripts/tunnel-add.mjs remove music.spherein.space`; one ingress rule + DNS record, other hosts probed before and after, rolled back if any gets worse) |
| Status | `music` entry in Nova's `config.json` `services`: shown on status.spherein.space; Nova's repair loop opens a repair job if it stays down past the task's own restarts |

The server binds 127.0.0.1 only. Requests with the music host must carry the gateway's
`X-Sphere-Auth` header, **v2 only** (Ed25519, checked against `%LOCALAPPDATA%\sphere-auth\signing.pub`,
re-read whenever the gateway rewrites it on start; the assertion must name `music.spherein.space`
itself, whatever `Host` the request claims). The gateway's site entry has `"assertion": "v2"`.
**Guest links** (`amr: ["guest"]`) can browse, play and like songs; every other write (downloads,
uploads, deletes, tag edits, playlists, the queue) gets a 403, and the page hides those controls.
Loopback requests (`Host: 127.0.0.1`, with no forwarding headers) come from this PC and may read;
loopback writes also need `X-Music-Token` with the token in `%LOCALAPPDATA%\sphere-music\local-token.txt`
(made on first start; nothing local writes to the API today). Writes must carry the exact `Origin`
of the address they were sent to (only local tools without an `Origin` are excused), and streams
and covers refuse cross-site requests (`Sec-Fetch-Site`), so other websites cannot post to it or
make it transcode.

Limits: links must be YouTube / YouTube Music, SoundCloud, Bandcamp, Spotify or Deezer (for
everyone; yt-dlp runs with `--use-extractors default,-generic`); at most 200 jobs waiting and 500
entries taken from one playlist page; nothing is downloaded, uploaded or transcoded with less than
5 GB free; the AAC cache is trimmed to 2 GB (least recently played first); every ffmpeg, ffprobe
and yt-dlp run has a time limit and is killed when it runs out (the real ffmpeg.exe is used, not
Chocolatey's shim, so nothing is left running); a job that was running when the server stopped
three times is marked failed instead of being started again (a clean stop, SIGTERM or Ctrl-C,
hands running downloads back to the queue without counting them; in the image tini is PID 1).
Only one copy runs downloads: it holds a PostgreSQL advisory lock, and a second copy (the Windows
exe next to the pod, a rollout overlap) serves the site but leaves the queue alone. yt-dlp, ffmpeg
and ffprobe start with a clean environment (no database URL or local token). API keys
(`amr: ["api"]`) can only read; guest links share 30 searches a minute. Job errors shown in the page have
this PC's folder names removed. If `yt-dlp.exe` goes missing it is not fetched by the server (that
is what Defender flagged once); rerun the installer.

Pasted links and cover URLs may only name public internet addresses (`src/net.rs`): private,
loopback and link-local addresses are refused before yt-dlp runs, and the server's own HTTP
client refuses them on every lookup and redirect. yt-dlp's own traffic, redirects included, goes
through a small proxy inside the server that connects only to public addresses. Uploads and
downloads must be real audio containers (playlist formats such as HLS are rejected, and ffmpeg
may only open local files). The page loads no outside scripts (`script-src 'self'`): the
play-before-download player talks to YouTube's embed with `postMessage`.

Restart: stop `sphere-music.exe`, then `schtasks /Run /TN SphereMusic`. After code changes:
`powershell -File scripts\install.ps1`.

**Windows Defender:** on 2026-12-07 Defender's ML heuristic quarantined an earlier copy as
`Trojan:Win32/Bearfoos.A!ml` (a false positive) while it ran from AppData, launched hidden through
wscript/cmd and downloading `yt-dlp.exe` itself. The install now runs from the project folder, is
started directly by the task and leaves downloading yt-dlp to the installer. If the exe ever goes
missing, check `Get-MpThreatDetection`, then rerun the installer.

Download one thing at a time per worker, two workers. Most of a download's ~15–25 s is yt-dlp
solving YouTube's player challenge; the transfer itself takes a second or two.
