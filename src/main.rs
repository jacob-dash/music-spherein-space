// sphere-music: music.spherein.space. A private Spotify-style library.
//
//   browser ─► Cloudflare ─► cloudflared ─► sphere-auth (8700, enforce) ─► here (127.0.0.1:8860)
//
// Search comes from YouTube Music, audio from yt-dlp (original stream, never re-encoded),
// files live in the library folder, the index in SQLite.
mod db;
mod deezer;
mod download;
mod spotify;
mod ytm;

use axum::{

    extract::{DefaultBodyLimit, Multipart, Path as UrlPath, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;

pub const HOST: &str = "music.spherein.space";
const PORT: u16 = 8860;

#[macro_export]
macro_rules! log {
    ($($t:tt)*) => { println!("{} {}", $crate::stamp(), format!($($t)*)) };
}

pub fn stamp() -> String {
    let t = db::now();
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

pub struct Paths {
    pub data: PathBuf,
    pub library: PathBuf,
    pub tmp: PathBuf,
    pub cache: PathBuf,
    pub ytdlp: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub node: Option<PathBuf>,
}

pub struct App {
    pub db: Mutex<rusqlite::Connection>,
    pub http: reqwest::Client,
    pub paths: Paths,
    pub notify: tokio::sync::Notify,
    pub ytdlp_version: RwLock<String>,
}

impl App {
    pub fn ytdlp_base(&self) -> Vec<String> {
        let mut v = vec!["--ignore-config".to_string(), "--no-color".into(), "--cache-dir".into(),
            self.paths.cache.join("yt-dlp").to_string_lossy().into_owned()];
        if let Some(n) = &self.paths.node {
            v.push("--js-runtimes".into());
            v.push(format!("node:{}", n.display()));
        }
        v.push("--ffmpeg-location".into());
        v.push(self.paths.ffmpeg.to_string_lossy().into_owned());
        v
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let data = std::env::var("SPHERE_MUSIC_DATA").map(PathBuf::from).unwrap_or_else(|_| Path::new(&local).join("sphere-music"));
    let library = std::env::var("MUSIC_LIBRARY").map(PathBuf::from).unwrap_or_else(|_| {
        Path::new(&std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Music").join("Sphere Music")
    });
    let exe = |n: &str| which(&format!("{n}.exe")).or_else(|| which(n)).unwrap_or_else(|| PathBuf::from(n));
    let paths = Paths {
        tmp: data.join("tmp"),
        cache: data.join("cache"),
        ytdlp: data.join("bin").join("yt-dlp.exe"),
        ffmpeg: exe("ffmpeg"),
        ffprobe: exe("ffprobe"),
        node: which("node.exe").or_else(|| which("node")),
        library,
        data,
    };
    for d in [&paths.data, &paths.library, &paths.tmp, &paths.cache, &paths.data.join("bin")] {
        std::fs::create_dir_all(d).expect("creating data folders");
    }
    let _ = std::fs::remove_dir_all(&paths.tmp);
    let _ = std::fs::create_dir_all(&paths.tmp);
    let conn = db::open(&paths.data.join("music.db")).expect("opening music.db");
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();
    let app = Arc::new(App { db: Mutex::new(conn), http, paths, notify: tokio::sync::Notify::new(), ytdlp_version: RwLock::new(String::new()) });
    log!("library {} | data {} | ffmpeg {} | node {:?}", app.paths.library.display(), app.paths.data.display(),
        app.paths.ffmpeg.display(), app.paths.node);

    tokio::spawn(keep_ytdlp_current(app.clone()));
    download::spawn_workers(app.clone());

    let api = Router::new()
        .route("/api/state", get(state))
        .route("/api/tracks/{id}", axum::routing::patch(track_patch).delete(track_delete))
        .route("/api/tracks/{id}/play", post(track_played))
        .route("/api/search", get(search))
        .route("/api/album/{id}", get(album))
        .route("/api/download", post(download_one))
        .route("/api/download/album", post(download_album))
        .route("/api/jobs", get(jobs))
        .route("/api/jobs/clear", post(jobs_clear))
        .route("/api/jobs/{id}/retry", post(job_retry))
        .route("/api/jobs/{id}", delete(job_delete))
        .route("/api/playlists", get(playlists).post(playlist_create))
        .route("/api/playlists/{id}", get(playlist_get).patch(playlist_patch).delete(playlist_delete))
        .route("/api/playlists/{id}/tracks", post(playlist_add))
        .route("/api/playlists/{id}/entries/{entry}", delete(playlist_remove))
        .route("/api/playlists/{id}/move", post(playlist_move))
        .route("/api/upload", post(upload).layer(DefaultBodyLimit::max(4 << 30)));

    let router = Router::new()
        .merge(api)
        .route("/stream/{id}", get(stream))
        .route("/cover/{id}", get(cover))
        .route("/healthz", get(healthz))
        .route("/", get(|| async { asset("index.html") }))
        .route("/{file}", get(|UrlPath(f): UrlPath<String>| async move { asset(&f) }))
        .layer(middleware::from_fn(guard))
        .with_state(app.clone());

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await.expect("port 8860 is taken");
    log!("listening on http://127.0.0.1:{PORT}");
    axum::serve(listener, router).await.unwrap();
}

// ------------------------------------------------------------------ auth ----
// The gateway signs every request of a signed-in visitor (X-Sphere-Auth: HMAC-SHA256 with
// %LOCALAPPDATA%\sphere-auth\shared.key, 60 s, names this host). Loopback Host = this PC.
const OPEN: &[&str] = &["/healthz", "/manifest.json", "/icon.svg", "/icon-192.png", "/icon-512.png", "/apple-touch-icon.png", "/favicon.ico"];

fn auth_key() -> Option<Vec<u8>> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let f = std::env::var("SPHERE_AUTH_KEY_FILE").map(PathBuf::from).unwrap_or_else(|_| Path::new(&local).join("sphere-auth").join("shared.key"));
    let hex = std::fs::read_to_string(f).ok()?;
    let hex = hex.trim();
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

fn signed_in(headers: &HeaderMap) -> Option<Value> {
    let host = headers.get(header::HOST)?.to_str().ok()?.split(':').next()?.to_lowercase();
    if host == "127.0.0.1" || host == "localhost" {
        return Some(json!({"login": "local"}));
    }
    if host != HOST {
        return None;
    }
    let token = headers.get("x-sphere-auth")?.to_str().ok()?;
    let mut it = token.split('.');
    let (v, body, mac) = (it.next()?, it.next()?, it.next()?);
    if v != "v1" {
        return None;
    }
    use base64::Engine;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let got = b64.decode(mac.trim_end_matches('=')).ok()?;
    let mut m = Hmac::<Sha256>::new_from_slice(&auth_key()?).ok()?;
    m.update(format!("v1.{body}").as_bytes());
    m.verify_slice(&got).ok()?;
    let p: Value = serde_json::from_slice(&b64.decode(body.trim_end_matches('=')).ok()?).ok()?;
    let now = db::now() as f64;
    (p["host"].as_str() == Some(&host) && p["exp"].as_f64()? >= now && p["iat"].as_f64()? <= now + 30.0).then_some(p)
}

async fn guard(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let open = OPEN.contains(&path.as_str());
    if !open && signed_in(req.headers()).is_none() {
        return (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], "Sign in at https://auth.spherein.space").into_response();
    }
    // Writes must come from this page (no cross-site form posts).
    if req.method() != Method::GET && req.method() != Method::HEAD {
        if let Some(o) = req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
            let ok = o == format!("https://{HOST}") || o.starts_with("http://127.0.0.1") || o.starts_with("http://localhost");
            if !ok {
                return (StatusCode::FORBIDDEN, "cross-site request").into_response();
            }
        }
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; media-src 'self' blob:; \
            img-src 'self' data: blob: https://*.googleusercontent.com https://i.ytimg.com https://*.dzcdn.net; manifest-src 'self'; \
            base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
    );
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

// ---------------------------------------------------------------- assets ----
macro_rules! web {
    ($($name:literal => $ty:literal),* $(,)?) => {
        fn asset(name: &str) -> Response {
            match name {
                $($name => ([(header::CONTENT_TYPE, $ty), (header::CACHE_CONTROL, "no-cache")],
                    include_bytes!(concat!("../web/", $name)).as_slice()).into_response(),)*
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
    };
}
web! {
    "index.html" => "text/html; charset=utf-8",
    "app.js" => "text/javascript; charset=utf-8",
    "style.css" => "text/css; charset=utf-8",
    "icon.svg" => "image/svg+xml",
    "manifest.json" => "application/manifest+json",
    "icon-192.png" => "image/png",
    "icon-512.png" => "image/png",
    "apple-touch-icon.png" => "image/png",
    "favicon.ico" => "image/png",
}

// ------------------------------------------------------------------- api ----
type R = Result<Response, Response>;
fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({"error": msg.into()}))).into_response()
}
fn bad(msg: impl Into<String>) -> Response {
    err(StatusCode::BAD_REQUEST, msg)
}
fn ise(e: impl std::fmt::Display) -> Response {
    err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}
fn ok(v: Value) -> R {
    Ok(Json(v).into_response())
}

async fn healthz(State(app): State<Arc<App>>) -> Response {
    let c = app.db.lock().unwrap();
    let tracks: i64 = c.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0)).unwrap_or(-1);
    let queued: i64 = c.query_row("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')", [], |r| r.get(0)).unwrap_or(-1);
    let v = app.ytdlp_version.read().unwrap().clone();
    let ok = tracks >= 0 && app.paths.ytdlp.exists();
    (if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }, Json(json!({"ok": ok, "tracks": tracks, "queue": queued, "yt_dlp": v}))).into_response()
}

async fn state(State(app): State<Arc<App>>, headers: HeaderMap) -> R {
    let c = app.db.lock().unwrap();
    let tracks = db::all_tracks(&c).map_err(ise)?;
    let playlists = db::playlists(&c).map_err(ise)?;
    let active: i64 = c.query_row("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')", [], |r| r.get(0)).map_err(ise)?;
    let size: i64 = tracks.iter().map(|t| t.size).sum();
    let who = signed_in(&headers).unwrap_or(Value::Null);
    ok(json!({"tracks": tracks, "playlists": playlists, "active_jobs": active, "library_bytes": size,
        "library_path": app.paths.library.display().to_string(), "user": who["login"], "yt_dlp": *app.ytdlp_version.read().unwrap()}))
}

#[derive(Deserialize)]
struct TrackPatch {
    liked: Option<bool>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    track_no: Option<i64>,
    year: Option<i64>,
}
async fn track_patch(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(p): Json<TrackPatch>) -> R {
    let c = app.db.lock().unwrap();
    db::track(&c, id).map_err(ise)?.ok_or_else(|| err(StatusCode::NOT_FOUND, "no such track"))?;
    if let Some(l) = p.liked {
        c.execute("UPDATE tracks SET liked=?2 WHERE id=?1", rusqlite::params![id, if l { db::now() } else { 0 }]).map_err(ise)?;
    }
    for (col, v) in [("title", &p.title), ("artist", &p.artist), ("album", &p.album), ("album_artist", &p.album_artist)] {
        if let Some(v) = v {
            if col == "title" && v.trim().is_empty() { return Err(bad("title can't be empty")); }
            c.execute(&format!("UPDATE tracks SET {col}=?2 WHERE id=?1"), rusqlite::params![id, v.trim()]).map_err(ise)?;
        }
    }
    if let Some(n) = p.track_no { c.execute("UPDATE tracks SET track_no=?2 WHERE id=?1", rusqlite::params![id, n]).map_err(ise)?; }
    if let Some(y) = p.year { c.execute("UPDATE tracks SET year=?2 WHERE id=?1", rusqlite::params![id, y]).map_err(ise)?; }
    ok(json!(db::track(&c, id).map_err(ise)?))
}

async fn track_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    let t = {
        let c = app.db.lock().unwrap();
        let t = db::track(&c, id).map_err(ise)?.ok_or_else(|| err(StatusCode::NOT_FOUND, "no such track"))?;
        c.execute("DELETE FROM tracks WHERE id=?1", [id]).map_err(ise)?;
        t
    };
    let file = PathBuf::from(&t.path);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(app.paths.cache.join(format!("{id}.m4a")));
    if let Some(cv) = &t.cover_path {
        let still: bool = app.db.lock().unwrap().query_row("SELECT 1 FROM tracks WHERE cover=?1", [cv], |_| Ok(())).is_ok();
        if !still { let _ = std::fs::remove_file(cv); }
    }
    // Tidy empty album / artist folders, never the library root.
    let mut dir = file.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if !d.starts_with(&app.paths.library) || d == app.paths.library || std::fs::remove_dir(&d).is_err() { break; }
        dir = d.parent().map(Path::to_path_buf);
    }
    ok(json!({"ok": true}))
}

async fn track_played(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.lock().unwrap().execute("UPDATE tracks SET plays=plays+1, last_played=?2 WHERE id=?1", rusqlite::params![id, db::now()]).map_err(ise)?;
    ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(default)]
    r#type: String,
}
fn library_index(app: &App) -> HashMap<String, i64> {
    let c = app.db.lock().unwrap();
    let mut s = c.prepare("SELECT source_id, id FROM tracks WHERE source_id IS NOT NULL").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().filter_map(Result::ok).collect()
}
fn queued_index(app: &App) -> HashMap<String, i64> {
    let c = app.db.lock().unwrap();
    let mut s = c.prepare("SELECT json_extract(meta,'$.video_id'), id FROM jobs WHERE status IN ('queued','running') AND json_extract(meta,'$.video_id') IS NOT NULL").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().filter_map(Result::ok).collect()
}
async fn search(State(app): State<Arc<App>>, Query(q): Query<SearchQ>) -> R {
    let query = q.q.trim();
    if query.is_empty() { return ok(json!({"songs": [], "albums": []})); }
    let (lib, queued) = (library_index(&app), queued_index(&app));
    if q.r#type == "albums" {
        let albums = ytm::search_albums(&app.http, query).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
        return ok(json!({"albums": albums}));
    }
    let songs = ytm::search_songs(&app.http, query).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let songs: Vec<Value> = songs.into_iter().map(|s| {
        let mut v = json!(s);
        v["track_id"] = json!(lib.get(&format!("yt:{}", s.video_id)));
        v["queued"] = json!(queued.contains_key(&s.video_id));
        v
    }).collect();
    ok(json!({"songs": songs}))
}

async fn album(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> R {
    let a = ytm::album(&app.http, &id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let (lib, queued) = (library_index(&app), queued_index(&app));
    let mut v = json!(a);
    if let Some(ts) = v["tracks"].as_array_mut() {
        for t in ts {
            if let Some(vid) = t["video_id"].as_str().map(String::from) {
                t["track_id"] = json!(lib.get(&format!("yt:{vid}")));
                t["queued"] = json!(queued.contains_key(&vid));
            }
        }
    }
    ok(v)
}

fn enqueue(app: &App, metas: &[Value]) -> Result<Vec<i64>, Response> {
    let c = app.db.lock().unwrap();
    let ids = metas.iter().map(|m| db::add_job(&c, m)).collect::<Result<Vec<_>, _>>().map_err(ise)?;
    drop(c);
    app.notify.notify_waiters();
    Ok(ids)
}

/// One song (from search: video_id + names), or any link yt-dlp understands, or a Spotify link.
async fn download_one(State(app): State<Arc<App>>, Json(mut b): Json<Value>) -> R {
    if let Some(p) = b["playlist_id"].as_i64() {
        if !db::playlist_exists(&app.db.lock().unwrap(), p) { return Err(bad("no such playlist")); }
    }
    if let Some(v) = b["video_id"].as_str() {
        if v.len() != 11 || !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { return Err(bad("bad video id")); }
        b["kind"] = json!("song");
        let ids = enqueue(&app, &[b])?;
        return ok(json!({"jobs": ids}));
    }
    let url = b["url"].as_str().unwrap_or("").trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) { return Err(bad("paste a link that starts with https://")); }
    if let Some((kind, id)) = spotify::parse(&url) {
        let list = spotify::fetch(&app.http, &kind, &id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
        let mut playlist = b["playlist_id"].as_i64();
        if playlist.is_none() && b["new_playlist"].as_bool() == Some(true) && list.kind != "track" {
            playlist = Some(db::create_playlist(&app.db.lock().unwrap(), &list.name).map_err(ise)?);
        }
        let album = (list.kind == "album").then(|| list.name.clone());
        let metas: Vec<Value> = list.tracks.iter().enumerate().map(|(i, (artist, title, dur))| {
            let mut m = json!({"kind": "match", "artist": artist, "title": title, "duration": dur, "playlist_id": playlist});
            if let Some(a) = &album { m["album"] = json!(a); m["track_no"] = json!(i + 1); }
            m
        }).collect();
        let ids = enqueue(&app, &metas)?;
        return ok(json!({"jobs": ids, "playlist_id": playlist, "name": list.name}));
    }
    let ids = enqueue(&app, &[json!({"kind": "url", "url": url, "playlist_id": b["playlist_id"], "new_playlist": b["new_playlist"]})])?;
    ok(json!({"jobs": ids}))
}

async fn download_album(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let id = b["browse_id"].as_str().ok_or_else(|| bad("browse_id missing"))?;
    let a = ytm::album(&app.http, id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let mut playlist = b["playlist_id"].as_i64();
    if playlist.is_none() && b["new_playlist"].as_bool() == Some(true) {
        playlist = Some(db::create_playlist(&app.db.lock().unwrap(), &a.title).map_err(ise)?);
    }
    let only: Option<Vec<String>> = b["video_ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect());
    let metas: Vec<Value> = a.tracks.iter().filter_map(|t| {
        let vid = t.video_id.clone()?;
        if let Some(o) = &only { if !o.contains(&vid) { return None; } }
        Some(json!({"kind": "song", "video_id": vid, "title": t.title, "artist": t.artist, "album": a.title, "album_artist": a.artist,
            "track_no": t.track_no, "year": a.year, "cover": a.cover, "duration": t.duration, "playlist_id": playlist}))
    }).collect();
    let ids = enqueue(&app, &metas)?;
    ok(json!({"jobs": ids, "playlist_id": playlist}))
}

async fn jobs(State(app): State<Arc<App>>) -> R {
    ok(json!({"jobs": db::jobs(&app.db.lock().unwrap()).map_err(ise)?}))
}
async fn jobs_clear(State(app): State<Arc<App>>) -> R {
    app.db.lock().unwrap().execute("DELETE FROM jobs WHERE status IN ('done','expanded','failed')", []).map_err(ise)?;
    ok(json!({"ok": true}))
}
async fn job_retry(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.lock().unwrap().execute("UPDATE jobs SET status='queued', progress=0, error=NULL, finished_at=NULL WHERE id=?1 AND status='failed'", [id]).map_err(ise)?;
    app.notify.notify_waiters();
    ok(json!({"ok": true}))
}
async fn job_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.lock().unwrap().execute("DELETE FROM jobs WHERE id=?1 AND status<>'running'", [id]).map_err(ise)?;
    ok(json!({"ok": true}))
}

async fn playlists(State(app): State<Arc<App>>) -> R {
    ok(json!({"playlists": db::playlists(&app.db.lock().unwrap()).map_err(ise)?}))
}
async fn playlist_create(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let name = b["name"].as_str().unwrap_or("").trim();
    let name = if name.is_empty() { "New playlist" } else { name };
    let c = app.db.lock().unwrap();
    let id = db::create_playlist(&c, &name.chars().take(120).collect::<String>()).map_err(ise)?;
    if let Some(ts) = b["track_ids"].as_array() {
        let ids: Vec<i64> = ts.iter().filter_map(|x| x.as_i64()).collect();
        db::add_to_playlist(&c, id, &ids).map_err(ise)?;
    }
    ok(json!({"id": id}))
}
async fn playlist_get(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    let c = app.db.lock().unwrap();
    let p = db::playlists(&c).map_err(ise)?.into_iter().find(|p| p["id"] == id).ok_or_else(|| err(StatusCode::NOT_FOUND, "no such playlist"))?;
    let tracks = db::playlist_tracks(&c, id).map_err(ise)?;
    ok(json!({"playlist": p, "tracks": tracks}))
}
async fn playlist_patch(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    let c = app.db.lock().unwrap();
    if let Some(n) = b["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        c.execute("UPDATE playlists SET name=?2, updated_at=?3 WHERE id=?1", rusqlite::params![id, n.chars().take(120).collect::<String>(), db::now()]).map_err(ise)?;
    }
    if let Some(d) = b["description"].as_str() {
        c.execute("UPDATE playlists SET description=?2 WHERE id=?1", rusqlite::params![id, d.chars().take(500).collect::<String>()]).map_err(ise)?;
    }
    ok(json!({"ok": true}))
}
async fn playlist_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.lock().unwrap().execute("DELETE FROM playlists WHERE id=?1", [id]).map_err(ise)?;
    ok(json!({"ok": true}))
}
async fn playlist_add(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    let ids: Vec<i64> = b["track_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    let c = app.db.lock().unwrap();
    if !db::playlist_exists(&c, id) { return Err(err(StatusCode::NOT_FOUND, "no such playlist")); }
    let n = db::add_to_playlist(&c, id, &ids).map_err(ise)?;
    ok(json!({"added": n}))
}
async fn playlist_remove(State(app): State<Arc<App>>, UrlPath((id, entry)): UrlPath<(i64, i64)>) -> R {
    let c = app.db.lock().unwrap();
    c.execute("DELETE FROM playlist_tracks WHERE playlist_id=?1 AND rowid=?2", [id, entry]).map_err(ise)?;
    c.execute("UPDATE playlists SET updated_at=?2 WHERE id=?1", [id, db::now()]).map_err(ise)?;
    ok(json!({"ok": true}))
}
/// Moves one entry before another (or to the end when `before` is null).
async fn playlist_move(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    let entry = b["entry"].as_i64().ok_or_else(|| bad("entry missing"))?;
    let c = app.db.lock().unwrap();
    let mut s = c.prepare("SELECT rowid FROM playlist_tracks WHERE playlist_id=?1 ORDER BY pos, rowid").map_err(ise)?;
    let mut order: Vec<i64> = s.query_map([id], |r| r.get(0)).map_err(ise)?.filter_map(Result::ok).collect();
    drop(s);
    if !order.contains(&entry) { return Err(bad("not in this playlist")); }
    order.retain(|e| *e != entry);
    let at = b["before"].as_i64().and_then(|x| order.iter().position(|e| *e == x)).unwrap_or(order.len());
    order.insert(at, entry);
    for (i, e) in order.iter().enumerate() {
        c.execute("UPDATE playlist_tracks SET pos=?2 WHERE rowid=?1", rusqlite::params![e, i as f64 + 1.0]).map_err(ise)?;
    }
    ok(json!({"ok": true}))
}

// --------------------------------------------------------------- uploads ----
// Local files (FLAC, ALAC, WAV, MP3...) are kept byte-for-byte; only indexed.
async fn upload(State(app): State<Arc<App>>, mut mp: Multipart) -> R {
    let mut added = Vec::new();
    let mut errors = Vec::new();
    let playlist: Option<i64> = None;
    while let Some(mut field) = mp.next_field().await.map_err(|e| bad(e.to_string()))? {
        let name = field.file_name().unwrap_or("upload").to_string();
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !["flac", "mp3", "m4a", "opus", "ogg", "wav", "aac", "aiff", "aif", "wv", "ape", "webm", "mka"].contains(&ext.as_str()) {
            errors.push(format!("{name}: not an audio file"));
            continue;
        }
        let dir = app.paths.tmp.join(format!("upload-{}-{}", db::now(), added.len() + errors.len()));
        tokio::fs::create_dir_all(&dir).await.map_err(ise)?;
        let tmp = dir.join(format!("src.{ext}"));
        let mut f = tokio::fs::File::create(&tmp).await.map_err(ise)?;
        let mut hash = Sha256::new();
        while let Some(chunk) = field.chunk().await.map_err(|e| bad(e.to_string()))? {
            hash.update(&chunk);
            f.write_all(&chunk).await.map_err(ise)?;
        }
        f.flush().await.map_err(ise)?;
        drop(f);
        let sid = format!("sha256:{}", hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>());
        let r = store_upload(&app, &tmp, &name, &ext, &sid, &dir).await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
        match r {
            Ok(id) => added.push(id),
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    if let Some(p) = playlist { let _ = db::add_to_playlist(&app.db.lock().unwrap(), p, &added); }
    ok(json!({"added": added, "errors": errors}))
}

async fn store_upload(app: &App, tmp: &Path, name: &str, ext: &str, sid: &str, dir: &Path) -> Result<i64, String> {
    if let Some(t) = db::track_by_source(&app.db.lock().unwrap(), sid).map_err(|e| e.to_string())? {
        return Ok(t.id);
    }
    let p = download::ffprobe(app, tmp).await?;
    let tag = |k: &str| p.tags[k].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("Track").to_string();
    let title = tag("title").unwrap_or_else(|| stem.clone());
    let artist = tag("artist").unwrap_or_default();
    let album = tag("album").unwrap_or_default();
    let album_artist = tag("album_artist").or_else(|| tag("albumartist")).unwrap_or_else(|| artist.clone());
    let track_no = tag("track").and_then(|t| t.split('/').next()?.trim().parse().ok());
    let year = tag("date").or_else(|| tag("year")).and_then(|d| d.get(..4)?.parse().ok());
    let folder = app.paths.library.join(download::safe(&album_artist, "Unknown Artist")).join(download::safe(&album, "Singles"));
    tokio::fs::create_dir_all(&folder).await.map_err(|e| e.to_string())?;
    let file_stem = match track_no.filter(|_| !album.is_empty()) {
        Some(n) => format!("{n:02} {}", download::safe(&title, "Track")),
        None => download::safe(&stem, "Track"),
    };
    let dest = download::unique(&folder, &file_stem, ext);
    download::move_file(tmp, &dest).await?;
    let cover_path = if album.is_empty() { dest.with_extension("jpg") } else { folder.join("cover.jpg") };
    let cover = if cover_path.exists() {
        Some(cover_path)
    } else if p.has_picture && download::encode_cover(app, &dest, &cover_path).await {
        Some(cover_path)
    } else {
        let side = ["cover.jpg", "folder.jpg", "cover.png"].iter().map(|n| dir.join(n)).find(|p| p.exists());
        side.map(|_| cover_path).filter(|c| c.exists())
    };
    let loudness = download::loudness(app, &dest).await;
    let size = tokio::fs::metadata(&dest).await.map(|m| m.len() as i64).unwrap_or(0);
    let t = db::NewTrack {
        title, artist, album, album_artist, track_no, year, duration: p.duration,
        path: dest.to_string_lossy().into_owned(), cover: cover.map(|c| c.to_string_lossy().into_owned()),
        codec: p.codec, bitrate: p.bitrate, sample_rate: p.sample_rate, size, loudness,
        source: "upload".into(), source_id: Some(sid.to_string()), source_url: None,
    };
    let r = db::insert_track(&app.db.lock().unwrap(), &t);
    r.map_err(|e| { let _ = std::fs::remove_file(&dest); e.to_string() })
}

// ------------------------------------------------------------ streaming ----
fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("opus" | "ogg") => "audio/ogg",
        Some("m4a" | "aac") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("webm") => "audio/webm",
        Some("aif" | "aiff") => "audio/aiff",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

async fn serve_file(path: &Path, req: Request) -> Response {
    let m: mime::Mime = mime_for(path).parse().unwrap();
    let mut r = tower_http::services::ServeFile::new_with_mime(path, &m).oneshot(req).await.map(IntoResponse::into_response)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    if r.status().is_success() || r.status() == StatusCode::PARTIAL_CONTENT {
        r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    }
    r
}

#[derive(Deserialize)]
struct StreamQ {
    fmt: Option<String>,
}
/// The stored file as-is (HTTP ranges, so seeking works). `?fmt=aac` is for browsers that
/// can't play Opus/FLAC (older Safari): a 256 kbit/s AAC copy, made once and cached.
async fn stream(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Query(q): Query<StreamQ>, req: Request) -> Response {
    let t = match db::track(&app.db.lock().unwrap(), id) { Ok(Some(t)) => t, _ => return StatusCode::NOT_FOUND.into_response() };
    let path = PathBuf::from(&t.path);
    if q.fmt.as_deref() == Some("aac") && !["aac", "mp3"].contains(&t.codec.as_str()) {
        let cached = app.paths.cache.join(format!("{id}.m4a"));
        if !cached.exists() {
            let part = app.paths.cache.join(format!("{id}.{}.part.m4a", db::now()));
            let mut c = tokio::process::Command::new(&app.paths.ffmpeg);
            c.args(["-nostdin", "-v", "error", "-y", "-i"]).arg(&path)
                .args(["-map", "0:a:0", "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]).arg(&part).kill_on_drop(true);
            download::hide(&mut c);
            match c.output().await {
                Ok(o) if o.status.success() => { let _ = std::fs::rename(&part, &cached); }
                _ => { let _ = std::fs::remove_file(&part); return StatusCode::INTERNAL_SERVER_ERROR.into_response(); }
            }
        }
        return serve_file(&cached, req).await;
    }
    serve_file(&path, req).await
}

async fn cover(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, req: Request) -> Response {
    let t = db::track(&app.db.lock().unwrap(), id);
    match t {
        Ok(Some(Track { cover_path: Some(c), .. })) => serve_file(Path::new(&c), req).await,
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
use db::Track;

// ---------------------------------------------------------------- yt-dlp ----
// YouTube changes often; yt-dlp is fetched if missing (SHA-256 checked against the release's
// SHA2-256SUMS) and self-updated once a day.
async fn keep_ytdlp_current(app: Arc<App>) {
    loop {
        if !app.paths.ytdlp.exists() {
            match fetch_ytdlp(&app).await {
                Ok(()) => log!("yt-dlp installed"),
                Err(e) => log!("yt-dlp install failed: {e}"),
            }
        } else {
            let mut c = tokio::process::Command::new(&app.paths.ytdlp);
            c.arg("-U").kill_on_drop(true);
            download::hide(&mut c);
            if let Ok(Ok(o)) = tokio::time::timeout(Duration::from_secs(180), c.output()).await {
                let out = String::from_utf8_lossy(&o.stdout);
                if let Some(l) = out.lines().rev().find(|l| !l.trim().is_empty()) { log!("yt-dlp -U: {}", l.trim()); }
            }
        }
        let mut c = tokio::process::Command::new(&app.paths.ytdlp);
        c.arg("--version").kill_on_drop(true);
        download::hide(&mut c);
        if let Ok(o) = c.output().await {
            *app.ytdlp_version.write().unwrap() = String::from_utf8_lossy(&o.stdout).trim().to_string();
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

async fn fetch_ytdlp(app: &App) -> Result<(), String> {
    let base = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
    let get = |u: String| async move {
        let r = app.http.get(&u).timeout(Duration::from_secs(300)).send().await.map_err(|e| e.to_string())?;
        if !r.status().is_success() { return Err(format!("{u}: {}", r.status())); }
        r.bytes().await.map_err(|e| e.to_string())
    };
    let sums = String::from_utf8_lossy(&get(format!("{base}/SHA2-256SUMS")).await?).into_owned();
    let want = sums.lines().find(|l| l.trim_end().ends_with(" yt-dlp.exe")).and_then(|l| l.split_whitespace().next()).ok_or("no checksum for yt-dlp.exe")?.to_lowercase();
    let exe = get(format!("{base}/yt-dlp.exe")).await?;
    let got: String = Sha256::digest(&exe).iter().map(|b| format!("{b:02x}")).collect();
    if got != want { return Err("checksum mismatch".into()); }
    let part = app.paths.ytdlp.with_extension("part");
    std::fs::write(&part, &exe).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &app.paths.ytdlp).map_err(|e| e.to_string())
}

