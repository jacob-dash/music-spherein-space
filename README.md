<p align="center">
  <img src="assets/icon.svg" width="88" height="88" alt="">
</p>

<h1 align="center">music.spherein.space</h1>

<p align="center">
  A private, Spotify-style music library: search YouTube Music, keep the original audio stream, and play it from any browser behind an SSO gateway.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2021_edition-000000?logo=rust&logoColor=white">
  <img alt="axum" src="https://img.shields.io/badge/axum-0.8-000000">
  <img alt="PostgreSQL" src="https://img.shields.io/badge/PostgreSQL-index-4169E1?logo=postgresql&logoColor=white">
  <img alt="yt-dlp" src="https://img.shields.io/badge/yt--dlp-downloads-red">
  <img alt="Docker" src="https://img.shields.io/badge/Docker-distroless-2496ED?logo=docker&logoColor=white">
</p>

`sphere-music` is a single Rust binary (about 5 MB, around 16 MB of RAM when idle) that serves a web
player and a JSON API. You search YouTube Music's catalogue, and the server downloads the best audio
stream the source offers with [yt-dlp](https://github.com/yt-dlp/yt-dlp) and stores it untouched
(`ffmpeg -c copy`). The files are plain, tagged audio in an `Artist/Album/` folder tree that any
player can open; the index (tracks, playlists, the download queue) lives in PostgreSQL.

The server does no sign-in of its own. It sits behind the
[sphere-auth gateway](https://github.com/jacob-dash/auth-spherein-space), which signs every request
of a signed-in visitor with an Ed25519 assertion that this server checks.

## Contents

- [Features](#features)
- [How it works](#how-it-works)
- [Audio quality](#audio-quality)
- [Library layout](#library-layout)
- [Requirements](#requirements)
- [Quick start](#quick-start)
- [Configuration](#configuration)
- [API](#api)
- [Access model](#access-model)
- [Security notes and limits](#security-notes-and-limits)
- [Development](#development)
- [Deployment](#deployment)
- [Importing an old SQLite index](#importing-an-old-sqlite-index)
- [Project layout](#project-layout)
- [Troubleshooting](#troubleshooting)
- [Credits](#credits)

## Features

**Finding music**

- Search songs and albums in YouTube Music's own catalogue (official audio, album track lists).
  Results show which songs are already in the library or waiting in the queue.
- Paste a link: YouTube and YouTube Music videos, playlists and albums, SoundCloud and Bandcamp.
- Import **Spotify** and **Deezer** playlists, albums or tracks. Each song is matched on YouTube Music
  by artist, title and length. Spotify's embed page lists up to 100 songs of a playlist; Deezer's API
  up to 500. Deezer short links (`link.deezer.com`) must be opened in a browser first and the full
  `deezer.com/track|album|playlist` address pasted.
- Songs already in the library or already queued are reused, never downloaded twice.
- **Sync** a playlist made from a Spotify, Deezer or YouTube playlist link: songs added there since are
  queued into it (songs removed there stay here). Each song of the link is taken once.
- **Radio** from any song: YouTube Music's list of songs like it, queued after it. Radio songs stream
  from YouTube and are downloaded only when you press the download button beside them in the player.
- Upload your own files by dragging them anywhere onto the page: FLAC, ALAC, WAV, MP3, Opus, AAC,
  AIFF, WavPack, APE, WebM and MKA, kept byte for byte (up to 2 GB per file).

**Playing**

- **Play before it is downloaded**: a song clicked in search or on a YouTube Music album starts at once
  through YouTube's embedded player (hidden), while the server downloads it ahead of everything else
  queued. When the file lands, playback moves to the local copy at the same position. If YouTube will
  not embed a song, it starts as soon as the download finishes.
- Queue, shuffle, repeat, liked songs, play counts, albums and artists.
- **Keep playing** (the switch in the queue, on at first): when a list runs out, songs like its last ones follow, ten at a
  time, without those skipped lately ([`src/similar.rs`](src/similar.rs) has the rules). They wait at the end of the queue
  under "Similar songs". Phones get songs from the library only, as a locked one may not stream from YouTube. Repeat goes
  before it: with a repeat mode on, nothing is added, and "repeat all" starts over before songs added earlier.
- Near-gapless playback: once a song is well under way, the next one loads into a second audio element,
  and the two swap when it starts.
- **A lost connection doesn't lose the song**: the player waits, keeps its place and carries on when the server answers
  again. Only a song that is really gone is passed over, and after four of those in a row it stops.
- **One queue, many devices**: the queue of the device that plays is kept on the server. Any other device offers it with
  **Continue here**, which moves it there, at the same place in the song, and stops the first one. Nothing else moves it.
- **Listening history** (the clock button in Your Library): what was played, when, on which device, how long, and whether
  it was skipped, with totals, most played songs and artists over a week, a month, a year or everything. Plays made
  offline arrive later.
- **Mixes** from that history (Home): On repeat, Rediscover and With an artist. They follow a few plain rules
  ([`src/mixes.rs`](src/mixes.rs)), and every song says why it is there.
- **TV layout**: TV browsers get larger rows and a full screen player that a remote can use (`?tv=1` tries it anywhere).
- **Lyrics** from [LRCLIB](https://lrclib.net): time-synced lines follow the song (click one to jump
  there); plain text when only that exists. The server fetches and caches them, so the page talks to
  no one else.
- **Available offline**: Liked Songs or any playlist can be kept in the browser (a service worker) and
  played without a connection, seeking included. Turning it off frees the space.
- Playlists: drag to reorder, drag songs onto a playlist in the sidebar, or turn an imported
  album or playlist into a new playlist.
- Lock-screen and media-key controls (Media Session API).
- Loudness levelling towards -14 LUFS (only ever turns loud tracks down). iPhones ignore the
  page's volume, so there the slider is hidden and the server sends loud songs as a quieter AAC copy. The next three
  songs' copies are made while one plays, so a locked phone goes from song to song without a silence.
- Keyboard: <kbd>Space</kbd> play/pause, <kbd>Shift</kbd>+<kbd>Left</kbd>/<kbd>Right</kbd> seek 10 s,
  <kbd>Ctrl</kbd> or <kbd>Alt</kbd>+<kbd>Left</kbd>/<kbd>Right</kbd> previous/next, <kbd>/</kbd> search,
  <kbd>L</kbd> lyrics, <kbd>Esc</kbd> close menus and the full player.
- Installable to a phone's home screen (web app manifest).

**Library**

- Edit tags (title, artist, album, album artist, track number, year) and delete tracks from the page.
- Missing album, track number, year or cover are filled in from Deezer's public catalogue.
- One cover per album (up to 1200 px), saved beside the files.
- **Rescan the library folder** (Library, the menu beside Upload): files put in by hand are indexed,
  files that changed are read again, and songs whose file is gone are listed for you to remove. A folder
  that looks unmounted (no audio at all, or most of the library gone at once) removes nothing.
- **Duplicates**: the same song stored twice (same artist, title and length) is listed; keep the copy
  you want and the others are deleted, their playlist places, plays and likes moving to it.
- After yt-dlp updates itself, downloads that failed in the last week are queued again, once per
  yt-dlp version (not ones a newer yt-dlp can't fix, such as "no match").
- The page loads the library once, then only what changed (`/api/state?since=`), compressed, and long
  lists draw their rows as you scroll.

## How it works

```mermaid
flowchart LR
    B[Browser or<br/>home-screen app] -->|HTTPS| G[SSO gateway<br/>sphere-auth]
    G -->|X-Sphere-Auth v2| S[sphere-music<br/>:8860]
    S -->|search, albums| Y[YouTube Music<br/>web API]
    S -->|playlist import| SP[Spotify embed /<br/>Deezer API]
    S -->|lyrics, cached| LR[LRCLIB]
    S -->|jobs| Q[(PostgreSQL<br/>index + queue)]
    S -->|2 workers| D[yt-dlp]
    D -->|via public-only proxy| N[Internet]
    D --> F[ffmpeg -c copy<br/>ffprobe, EBU R128]
    F --> L[(Library folder<br/>Artist/Album/*.opus)]
    S -->|stream with HTTP ranges| L
```

1. The gateway signs each request of a signed-in visitor. The server checks the assertion and the
   owner allowlist (see [Access model](#access-model)).
2. A download becomes a row in the `jobs` table. Two workers take jobs one at a time each.
3. A worker runs yt-dlp for the best audio stream, ffmpeg moves it into a tagged file without
   re-encoding, the cover is saved beside it, and the track's loudness is measured once.
4. Streams are served from the library with HTTP range support, so seeking works.

Most of a download's 15 to 25 seconds is yt-dlp solving YouTube's player challenge; the transfer
itself takes a second or two. yt-dlp needs a JavaScript runtime for that challenge: Node on
Windows (found on `PATH`), QuickJS in the container image.

Only one running copy runs downloads. It holds a PostgreSQL advisory lock (the leader lock); a second
copy (for example during a rolling update) serves the site but leaves the queue alone until the lock
is free.

## Audio quality

Nothing is ever re-encoded. yt-dlp picks `bestaudio[acodec=opus]/bestaudio[acodec=flac]/bestaudio/best`.
On YouTube that is Opus at roughly 130 to 160 kbit/s (format 251, the highest YouTube serves without
Premium), and ffmpeg only moves it into a tagged file (`-c copy`), so the stored audio is bit for bit
what the source sent. FLAC and ALAC uploads stay lossless.

Each track's loudness (EBU R128) is measured once. The player turns loud tracks down towards
-14 LUFS instead of compressing anything.

Browsers that cannot play Opus or FLAC (older Safari) ask for `?fmt=aac`: a 256 kbit/s AAC copy is
made on first play and cached in the data folder's `cache/` (at most 2 GB, least recently played
removed first). The original file is untouched. Conversions are for the owner only, at most two run
at once, and one song is never converted twice in parallel.

## Library layout

```text
<library>/
  Daft Punk/Discovery/01 One More Time.opus
  Daft Punk/Discovery/cover.jpg                (one cover per album, up to 1200 px)
  Rick Astley/Singles/Rick Astley - Song.opus  (plus Song.jpg)
```

Plain files any player can open. Tracks without an album go into `Singles`, tracks without an artist
into `Unknown Artist`. Track and cover paths are stored relative to the library, so the same index
rows work from a Windows install and from a container that mounts the library elsewhere.

## Requirements

- **PostgreSQL**, reachable through `DATABASE_URL`. TLS is on unless the URL says `sslmode=disable`,
  and then the server needs the CA certificate (`sslrootcert=` in the URL, or `PGSSLROOTCERT`).
- **yt-dlp** in `<data>/bin/` (`yt-dlp.exe` on Windows). The server never downloads it itself; see
  [Troubleshooting](#troubleshooting).
- **ffmpeg** and **ffprobe**, from `PATH` or `MUSIC_FFMPEG` / `MUSIC_FFPROBE`.
- A JavaScript runtime for yt-dlp: Node on `PATH`, or `MUSIC_JS_RUNTIME`.
- The **sphere-auth gateway** in front, with its public key readable by the server, and an owner
  allowlist (`SPHERE_OWNER_IDS` or the gateway's `allowedGithubIds`).
- To build: a Rust toolchain (the image uses Rust 1.99).

> [!NOTE]
> The public host name is fixed in the code (`HOST` in [`src/main.rs`](src/main.rs)) because the
> gateway's assertion must name the site it was made for. A deployment under another name changes
> that constant.

## Quick start

```sh
# 1. Build
cargo build --release

# 2. Point it at PostgreSQL and the gateway
export DATABASE_URL='postgresql://music:secret@db.example:5432/music?sslmode=verify-full&sslrootcert=/path/to/ca.crt'
export SPHERE_AUTH_PUBLIC_KEY_FILE=/path/to/signing.pub
export SPHERE_OWNER_IDS=12345678          # your GitHub user id
export MUSIC_LIBRARY="$HOME/Music/Sphere Music"
export SPHERE_MUSIC_DATA="$HOME/.local/share/sphere-music"

# 3. Put yt-dlp where the server looks for it
mkdir -p "$SPHERE_MUSIC_DATA/bin"
curl -L -o "$SPHERE_MUSIC_DATA/bin/yt-dlp" https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux
chmod +x "$SPHERE_MUSIC_DATA/bin/yt-dlp"

# 4. Run (listens on 127.0.0.1:8860)
./target/release/sphere-music
curl http://127.0.0.1:8860/healthz         # {"ok":true} once the database answered
```

The schema is created on first start (numbered migrations in [`src/db.rs`](src/db.rs), applied under
an advisory lock and recorded in `schema_migrations`). If the database cannot be reached the server
still starts, answers `/healthz` with 503 and keeps retrying; it never starts on an empty index.

On Windows, [`scripts/install.ps1`](scripts/install.ps1) builds the release binary into `dist/`,
fetches a pinned yt-dlp release (checked against the SHA-256 kept in the script), and registers a
scheduled task that starts the server at logon and every minute when it is not running. Release
builds on Windows have no console window and log to a file.

## Configuration

All settings are environment variables.

| Variable | Default | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | none (required) | PostgreSQL connection string. `sslmode=disable` turns TLS off; any other mode means TLS with full certificate and host name checks. `sslrootcert=` names the CA file. |
| `SPHERE_MUSIC_DB_ENV` | a fixed path under the user profile | When `DATABASE_URL` is not set: a file whose `DATABASE_URL=` line is used. |
| `PGSSLROOTCERT` | none | CA file when the URL has no `sslrootcert`. |
| `SPHERE_MUSIC_PORT` | `8860` | Port to listen on. |
| `SPHERE_MUSIC_BIND` | `127.0.0.1` | Address to listen on (`0.0.0.0` in the container image). |
| `MUSIC_LIBRARY` | `%USERPROFILE%\Music\Sphere Music` | The library folder. |
| `SPHERE_MUSIC_DATA` | `%LOCALAPPDATA%\sphere-music` | Data folder: logs, `local-token.txt`, `bin/`, `cache/`. |
| `SPHERE_MUSIC_TMP` | `<data>/tmp` | Working folder for downloads and uploads. |
| `SPHERE_MUSIC_LOG` | file | `stdout` logs to standard output instead of daily files. |
| `MUSIC_FFMPEG` / `MUSIC_FFPROBE` | from `PATH` | Tool paths. On Windows a Chocolatey shim on `PATH` is skipped in favour of the real executable, so a timed-out ffmpeg is really stopped. |
| `MUSIC_JS_RUNTIME` | `node:<path>` if Node is on `PATH` | yt-dlp's `--js-runtimes` value, for example `quickjs:/usr/local/bin/qjs`. |
| `MUSIC_YTDLP_SEED` | none | A yt-dlp binary copied into `<data>/bin` when none is there yet (the image uses it). |
| `MUSIC_LOCAL_TOKEN` | generated | The local write token (at least 32 hex characters). Otherwise read from, or written to, `<data>/local-token.txt` (owner-only permissions). |
| `SPHERE_AUTH_PUBLIC_KEY_FILE` | `%LOCALAPPDATA%\sphere-auth\signing.pub` | The gateway's Ed25519 public key (PEM). Read again whenever the file changes. |
| `SPHERE_OWNER_IDS` | none | GitHub user ids allowed in, separated by commas or spaces. |
| `SPHERE_AUTH_DIR` | none | Folder holding the gateway's `sphere.config.json`; its `allowedGithubIds` is used when `SPHERE_OWNER_IDS` is not set. |
| `MUSIC_TEST_DATABASE_URL` | none | Database for the PostgreSQL tests (see [Development](#development)). |
| `MUSIC_LEGACY_LIBRARY` | none | Extra old library prefixes (separated by `;`) for the SQLite importer. |

Owner ids come from `SPHERE_OWNER_IDS`, else from `allowedGithubIds` in `SPHERE_AUTH_DIR/sphere.config.json`,
else from an `auth-spherein-space/sphere.config.json` found in a folder above the executable. The file is
re-read when it changes. If nothing readable names an owner, nobody gets in (never everybody).

Fixed limits, in the code:

| Limit | Value |
| --- | --- |
| Jobs waiting or running | 200 |
| Entries taken from one playlist page | 500 |
| Download workers | 2 |
| Free disk space required to download, upload or convert | 5 GB |
| Upload size per file | 2 GB |
| AAC cache | 2 GB |
| Starts per job before it is marked failed | 3 |
| Guest searches, album pages, radios and lyrics | 30 per minute, all guests together |
| Files a rescan looks at | 200,000 |
| Rescan: files changed this recently wait for the next one | 15 min |
| Open connections | 512 |
| Request head read timeout | 30 s |
| Time to the response head (except uploads and streams) | 120 s |

## API

All routes except the open ones need a signed-in visitor (see [Access model](#access-model)).
Answers are JSON; errors are `{"error": "..."}`.

<details>
<summary><strong>Routes</strong></summary>

| Method | Path | Who | Purpose |
| --- | --- | --- | --- |
| GET | `/healthz` | open | `{"ok":bool,"build":{commit,dirty,built_at,source}}`; signed-in callers also get `tracks`, `queue`, `yt_dlp`, `database`. 503 until the database answers and yt-dlp is present. |
| GET | `/`, `/app.js`, `/style.css`, ... | signed in | The web player (embedded in the binary). |
| GET | `/sw.js` | signed in | The service worker (offline playlists). |
| GET | `/manifest.json`, `/icon.svg`, `/icon-192.png`, `/icon-512.png`, `/apple-touch-icon.png`, `/favicon.ico` | open | Web app manifest and icons. |
| GET | `/api/state[?since=]` | signed in | All tracks, playlists, active job count, library size, current user, and `rev`. With `since` (an earlier `rev`): only tracks added or changed after it and the ids of tracks deleted after it (`partial: true`; guests always get everything). |
| PATCH | `/api/tracks/{id}` | owner; guests only `liked` | Like, or edit tags (`title`, `artist`, `album`, `album_artist`, `track_no`, `year`). |
| DELETE | `/api/tracks/{id}` | owner | Delete a track, its file, cached copy and an unused cover. |
| POST | `/api/tracks/{id}/play` | signed in | Count a play (ignored for guests). Only pages from before `/api/plays` use it. |
| POST | `/api/plays` | owner | Store up to 200 plays: `device_id`, `device`, `plays: [{id, track_id, age, listened, outcome}]` (`age`: seconds since it started; `outcome`: `finished`, `skipped`, `stopped`). Sending one again updates it; it counts once, past 30 s or half the song. |
| GET | `/api/history?before=&before_id=` | owner | Plays, newest first, 100 at a time. |
| GET | `/api/lookback?days=` | owner | Totals, top songs and top artists of the last `days` days (0: everything). |
| GET | `/api/mixes` | owner | The mixes, each song with `why`. |
| GET | `/api/session` | owner | Which device holds the shared queue, and what it plays. |
| PUT | `/api/session` | owner | The holder's save (`device`, `name`, `epoch`, `queue`, `title`, `artist`, `pos`, `playing`), or a claim while nobody plays. Answers `held` and `need_queue`. |
| POST | `/api/session/take` | owner | Continue here: hands the queue to `device` and returns it. |
| GET | `/api/search?q=&type=albums` | signed in | Search YouTube Music songs (default) or albums. |
| GET | `/api/album/{browseId}` | signed in | A YouTube Music album with its tracks. |
| POST | `/api/download` | owner | Queue one song (`video_id` plus names) or a link (`url`). Optional `playlist_id`, `new_playlist`, `now` (play-before-download: jumps the queue). |
| POST | `/api/download/album` | owner | Queue an album (`browse_id`, optional `video_ids`, `playlist_id`, `new_playlist`). |
| GET | `/api/jobs` | owner | The download queue and history. |
| POST | `/api/jobs/clear` | owner | Remove finished and failed jobs from the list. |
| POST | `/api/jobs/{id}/retry` | owner | Retry a failed job. |
| DELETE | `/api/jobs/{id}` | owner | Remove a job that is not running. |
| GET | `/api/playlists` | signed in | List playlists. |
| POST | `/api/playlists` | owner | Create one (`name`, optional `track_ids`). |
| GET | `/api/playlists/{id}` | signed in | A playlist with its tracks. |
| PATCH | `/api/playlists/{id}` | owner | Rename (`name`) or describe (`description`). |
| DELETE | `/api/playlists/{id}` | owner | Delete a playlist (not its tracks). |
| POST | `/api/playlists/{id}/tracks` | owner | Add `track_ids`. |
| DELETE | `/api/playlists/{id}/entries/{entry}` | owner | Remove one entry. |
| POST | `/api/playlists/{id}/move` | owner | Move `entry` before `before` (or to the end when `before` is null). |
| POST | `/api/playlists/{id}/sync` | owner | Queue the songs added to the playlist's source link since the last sync. |
| GET | `/api/lyrics?artist=&title=&album=&duration=` | signed in | LRCLIB lyrics: `found`, `synced` (LRC), `plain`, `instrumental`. Cached; misses are asked again after 7 days. |
| GET | `/api/radio?video_id=` or `?artist=&title=&duration=` | signed in | Songs like this one (YouTube Music's radio), marked like search results. |
| GET | `/api/similar?seeds=&library=` | signed in | What follows a list that ran out: up to 100 songs like the `seeds` (up to three, comma separated: track ids or `yt:<video id>`), best first, each `{track_id}` or a song like a radio's. `library=1`: library songs only. Guests' answers use nothing from the owner's plays or likes. |
| GET | `/api/library/scan` | owner | The last (or running) rescan: counts, errors, songs without a file. |
| POST | `/api/library/scan` | owner | Start a rescan of the library folder (202; 409 while one runs). |
| POST | `/api/library/missing` | owner | Remove `ids` a scan found without a file (a file that is back is kept). |
| GET | `/api/duplicates` | owner | Groups of tracks that look like the same song, best copy first. |
| POST | `/api/duplicates/merge` | owner | Keep `keep`, fold `remove` into it (playlists, plays, likes) and delete them with their files. |
| POST | `/api/upload` | owner | Multipart upload of audio files (bodies up to 4 GiB in all, 2 GB per file). |
| GET | `/stream/{id}[?fmt=aac&level=1]` | signed in | The stored file with HTTP ranges. `fmt=aac` converts once for browsers without Opus/FLAC (owner only); `level=1` gives a song louder than -14 LUFS as a quieter AAC copy, for browsers that ignore the page volume (guests get the stored file). |
| GET | `/cover/{id}` | signed in | The track's cover image. |

"Owner" here means a signed-in owner session or a local request with the token; guests and API keys
get 403 on every write.

</details>

## Access model

| Caller | How it is recognised | What it may do |
| --- | --- | --- |
| **Owner** | `Host` is the public name, a valid v2 `X-Sphere-Auth` assertion that names that host, and its `sub` is an allowed owner id | Everything |
| **Guest link** | Same, with `"guest"` in the assertion's `amr` (guest links carry the owner's `sub`) | Browse, play and like songs, lyrics, radio and similar songs. Likes go to a separate guest set; plays are not counted; the owner's play counts, last-played times and likes are hidden. Searches, album pages, radios, similar songs and lyrics share a budget of 30 per minute. No downloads, job list, listening history, mixes, shared queue, uploads, tag edits, playlist changes, rescans or duplicates, and no AAC conversions. |
| **API key** | `"api"` in `amr` (keys made at the gateway's API host) | Read only |
| **This machine** | `Host` is `127.0.0.1` or `localhost`, the connection comes from a loopback address, and no forwarding header (`Forwarded`, `X-Forwarded-*`, `X-Real-IP`, `CF-*`, `Via`) is present | Read. Writes also need the `X-Music-Token` header with the local token. |

The assertion format is `v2.<base64url payload>.<base64url Ed25519 signature>`, valid for about 60 s.
v1 assertions and payloads without `amr` are refused. The verifier ([`src/sphere_auth.rs`](src/sphere_auth.rs))
is generated from the gateway repository's `clients/` folder; change it there, not here.

In a container the only loopback peer is a `kubectl port-forward`; the gateway and other pods come
from pod addresses and are never "this machine", whatever `Host` they send.

## Security notes and limits

- **Cross-site requests**: writes must carry the exact `Origin` of the address they were sent to
  (only local tools without an `Origin` are excused, and they need the token). Streams and covers
  refuse `Sec-Fetch-Site: cross-site|same-site`, so other sites cannot embed them or make the server
  convert. A loopback request that a browser marks as coming from another site is nobody.
- **Outbound addresses** ([`src/net.rs`](src/net.rs)): pasted links and cover URLs may only name
  public internet addresses. Private, loopback, link-local, carrier-grade NAT and tunnelled IPv6
  ranges are refused before yt-dlp runs; the server's own HTTP client refuses them on every lookup
  and redirect; and all of yt-dlp's traffic, redirects included, goes through a small proxy inside
  the server that connects only to public addresses.
- **Link sources**: only YouTube / YouTube Music, SoundCloud, Bandcamp, Spotify and Deezer (for
  everyone, the owner included). yt-dlp runs with `--use-extractors default,-generic`.
- **Media checks**: uploads and downloads must be real audio containers; playlist formats such as HLS
  are refused, and ffmpeg may only open local files (`-protocol_whitelist file`).
- **Tools**: yt-dlp, ffmpeg and ffprobe start with a cleared environment (an allowlist of basic
  variables), so they never see `DATABASE_URL` or the local token. Every run has a time limit and is
  killed when it runs out (yt-dlp download 20 min, remux 10 min, loudness 5 min, AAC conversion 15 min).
- **Restarts**: a clean stop (SIGTERM or Ctrl-C) hands running downloads back to the queue without
  counting them. A job that was running when the server stopped three times is marked failed instead
  of being started again.
- **Errors**: job errors shown in the page have local folder names replaced (`<data>`, `<library>`, `~`);
  internal errors go to the log only.
- **Headers**: a strict Content-Security-Policy (`script-src 'self'` and `worker-src 'self'`, no outside scripts; the
  play-before-download player talks to YouTube's embed with `postMessage`), `X-Frame-Options: DENY`,
  `nosniff`, `no-referrer`, `noindex`.

## Development

```sh
cargo build                 # debug build (keeps a console on Windows)
cargo build --release       # optimised, LTO, stripped
cargo test                  # unit tests; the PostgreSQL ones skip without a test database
```

The PostgreSQL tests run when `MUSIC_TEST_DATABASE_URL` is set. The URL must select the `music_test`
schema, because the tests empty every table they see:

```sh
MUSIC_TEST_DATABASE_URL='postgresql://u:p@localhost:5432/music?sslmode=disable&options=-c%20search_path%3Dmusic_test' cargo test
```

The end-to-end test (rescan, `/api/state?since`, duplicates, through the real router; no port, no leader
lock) also needs `ffmpeg` and `ffprobe` on `PATH`. Two tests ask the real YouTube Music and LRCLIB and
are skipped unless asked for: `cargo test -- --ignored live_` (run them when radios or lyrics come back empty).

The player's rules (queue, lost connections, what counts as heard, which device holds the queue) are in
[`web/core.js`](web/core.js), which touches no page and no network, and are tested in plain Node (22 or newer):

```sh
node --test tests/web/core.test.mjs
```

[`tests/browser/run.mjs`](tests/browser/run.mjs) plays through the real page in headless Chromium against the real
server on the test database: a cut connection, offline songs, a takeover, a phone and a TV.
[`iphone.js`](tests/browser/iphone.js) puts an iPhone's rules (locked volume, playing only after a tap) over the browser; with
`MUSIC_PLAYWRIGHT=<folder of an installed playwright package>` the runs use its WebKit, Safari's engine. It needs
`MUSIC_TEST_DATABASE_URL`, `ffmpeg` and a Chromium (`MUSIC_BROWSER`, or the one Playwright installed on Windows). Words
after it pick runs by name; `SHOTS=<folder>` keeps screenshots.

JSON answers and the page's own files are gzip-compressed when the browser accepts it; streams and covers
never are (ranges, and they are compressed already).

The web player is plain HTML, CSS and JavaScript in [`web/`](web), embedded into the binary at
build time. `index.html` links its scripts and styles as `?v=<hash>` with a one-year immutable
cache, so a rebuild is all a change needs.

Contributions are welcome as issues or pull requests.

## Deployment

### Container image

The [`Dockerfile`](Dockerfile) builds a distroless, non-root image (uid 65532) with:

- the server (Rust, `cargo build --release --locked`),
- static ffmpeg and ffprobe,
- yt-dlp's standalone Linux build, QuickJS (for YouTube's challenges) and tini as PID 1, each
  downloaded by [`scripts/fetch-tools.py`](scripts/fetch-tools.py) and checked against a pinned SHA-256.

```sh
docker build -t sphere-music .
docker run --rm -p 8860:8860 \
  -e DATABASE_URL='postgresql://...' \
  -e SPHERE_OWNER_IDS=12345678 \
  -e SPHERE_AUTH_PUBLIC_KEY_FILE=/keys/signing.pub \
  -v /srv/music:/library -v sphere-music-data:/data \
  -v /srv/keys:/keys:ro \
  sphere-music
```

The image sets `SPHERE_MUSIC_BIND=0.0.0.0`, `SPHERE_MUSIC_DATA=/data`, `SPHERE_MUSIC_TMP=/work`,
`SPHERE_MUSIC_LOG=stdout`, `MUSIC_LIBRARY=/library`, the tool paths, and `MUSIC_YTDLP_SEED`, so a fresh
`/data` volume gets the bundled yt-dlp, which then updates itself daily there (`yt-dlp -U`). The
build uses BuildKit cache mounts.

### Kubernetes

- Run **one replica**. A second copy is safe (the leader lock keeps it from downloading), but only
  one copy downloads at a time anyway.
- Mount the library at `/library` and a persistent volume at `/data`; give `/work` some scratch space.
- Probes: `GET /healthz` (503 while the database is away or yt-dlp is missing).
- SIGTERM: running downloads are handed back to the queue and the server exits within about 10 s.
- Put the SSO gateway in front and reach the pod only through it; the pod trusts nothing but
  the signed assertion.

## Importing an old SQLite index

Older versions kept the index in `music.db` (SQLite). The importer is only in builds with the
`legacy` feature:

```sh
cargo build --release --features legacy
sphere-music --import-legacy <old data folder> [--mirror] [--rename]
```

Rows are upserted by id, so running it again changes nothing and track, playlist and job numbers
stay the same. Absolute paths inside the library become library-relative. `--mirror` also deletes
PostgreSQL rows that are not in the SQLite file; `--rename` renames `music.db` to
`music.before-postgres.db` once the counts match.

## Project layout

```text
.
├── Cargo.toml            crate metadata, dependencies, release profile
├── Dockerfile            distroless image with ffmpeg, yt-dlp, QuickJS, tini
├── assets/icon.svg       project icon
├── scripts/
│   ├── fetch-tools.py    image build: downloads yt-dlp, QuickJS, tini (SHA-256 checked)
│   └── install.ps1       Windows: build, fetch a pinned yt-dlp, register a scheduled task
├── src/
│   ├── main.rs           server, routes, access guard, streaming, uploads, timeouts
│   ├── db.rs             PostgreSQL pool, migrations, queries, leader lock
│   ├── download.rs       job workers: yt-dlp, ffmpeg remux, covers, loudness, file naming
│   ├── listening.rs      play events, look back, the queue shared between devices
│   ├── mixes.rs          mixes from the listening history, by plain rules
│   ├── ytm.rs            YouTube Music search, album pages and radios (its web API)
│   ├── scan.rs           library folder rescan
│   ├── dupes.rs          duplicate finder
│   ├── similar.rs        what follows a list that ran out
│   ├── lyrics.rs         LRCLIB lyrics
│   ├── spotify.rs        Spotify playlist/album/track lists (embed page)
│   ├── deezer.rs         Deezer lists and metadata lookups (public API)
│   ├── net.rs            public-address checks, DNS filter, yt-dlp proxy
│   ├── owners.rs         owner allowlist
│   ├── sphere_auth.rs    gateway assertion verifier (generated, do not edit here)
│   ├── sphere_kit.rs     shared helper (generated; not compiled into this binary)
│   └── legacy.rs         SQLite importer (feature `legacy`)
├── tests/
│   ├── web/              unit tests of web/core.js (node --test)
│   └── browser/          the player in a real browser against the real server
└── web/                  the player: index.html, app.js (the page), core.js (its rules), style.css, sw.js (offline),
                          tv.js (generated, do not edit here), manifest, icons
```

## Troubleshooting

**`/healthz` answers 503.** Either the database is not reachable (the log says `database not ready`
and retries with backoff up to 30 s) or yt-dlp is missing from `<data>/bin`.

**`DATABASE_URL needs sslrootcert`.** TLS is on by default. Add `sslrootcert=<CA file>` to the URL,
set `PGSSLROOTCERT`, or use `sslmode=disable` for a local database.

**Every request answers 401.** Check that the gateway's public key file is readable, that the site's
gateway entry issues v2 assertions for this exact host name, and that an owner id is configured.

**yt-dlp is missing.** The server does not fetch it by design: on Windows, Defender's ML heuristic
once flagged an earlier build as a trojan (a false positive) while it ran from an app-data folder,
was launched hidden and downloaded `yt-dlp.exe` itself. Rerun `scripts/install.ps1` (Windows) or
use the image, which seeds it. If the executable itself goes missing on Windows, check
`Get-MpThreatDetection` first.

**Downloads stay queued.** Another copy holds the leader lock (the log says so), or the database
connection dropped; downloads resume when the lock is back.

**YouTube downloads fail after a YouTube change.** yt-dlp updates itself once a day; the version in
use is shown in `/healthz` for signed-in callers.

## Credits

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) for downloads
- [FFmpeg](https://ffmpeg.org/) for remuxing, probing, covers and loudness; static builds from
  [mwader/static-ffmpeg](https://github.com/wader/static-ffmpeg)
- [QuickJS-ng](https://github.com/quickjs-ng/quickjs) as yt-dlp's JavaScript runtime in the image
- [tini](https://github.com/krallin/tini) as PID 1
- [axum](https://github.com/tokio-rs/axum), [tokio](https://tokio.rs/),
  [tokio-postgres](https://github.com/sfackler/rust-postgres) and [rustls](https://github.com/rustls/rustls)
- [Deezer's public API](https://developers.deezer.com/api) for metadata and covers
