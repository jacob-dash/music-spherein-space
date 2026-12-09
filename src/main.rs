#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// sphere-music: music.spherein.space. A private Spotify-style library.
//
//   browser ─► Cloudflare ─► cloudflared ─► sphere-auth (8700, enforce) ─► here (127.0.0.1:8860)
//
// Search comes from YouTube Music, audio from yt-dlp (original stream, never re-encoded),
// files live in the library folder, the index in SQLite.
mod db;
mod deezer;
mod download;
mod net;
mod owners;
mod sphere_auth;
mod spotify;
mod ytm;

use axum::{
    extract::{DefaultBodyLimit, Extension, Multipart, Path as UrlPath, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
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
    ($($t:tt)*) => { $crate::log_line(&format!($($t)*)) };
}

static LOG: std::sync::OnceLock<Mutex<std::fs::File>> = std::sync::OnceLock::new();
/// Appends to %LOCALAPPDATA%\sphere-music\server.log (there is no console in release builds).
pub fn log_line(msg: &str) {
    let line = format!("{} {}
", stamp(), msg);
    match LOG.get() {
        Some(f) => { use std::io::Write; let _ = f.lock().map(|mut f| f.write_all(line.as_bytes())); }
        None => print!("{line}"),
    }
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
    /// net.rs proxy every yt-dlp request goes through
    pub proxy_port: u16,
}

impl App {
    pub fn ytdlp_base(&self) -> Vec<String> {
        let mut v = vec!["--ignore-config".to_string(), "--no-color".into(), "--cache-dir".into(),
            self.paths.cache.join("yt-dlp").to_string_lossy().into_owned(),
            // never the generic extractor (it would fetch whatever page a link names)
            "--use-extractors".into(), "default,-generic".into(),
            // all of its traffic through the public-addresses-only proxy, native downloaders only
            // (ffmpeg as a downloader would make its own connections)
            "--proxy".into(), format!("http://127.0.0.1:{}", self.proxy_port), "--downloader".into(), "native".into()];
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

/// ffmpeg/ffprobe from PATH, but never Chocolatey's shim: the shim starts the real exe as a
/// child, so killing the shim on a timeout would leave the real ffmpeg running. The real one
/// lives under <choco>\lib\<package>\tools\...\bin.
fn real_tool(name: &str) -> PathBuf {
    let exe = format!("{name}.exe");
    let found = which(&exe).or_else(|| which(name));
    if let Some(p) = &found {
        let shim_dir = p.parent().filter(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")));
        let choco = shim_dir.and_then(Path::parent).filter(|r| r.join("lib").is_dir() && r.join("choco.exe").is_file());
        if let Some(root) = choco {
            let mut hits: Vec<PathBuf> = Vec::new();
            for pkg in std::fs::read_dir(root.join("lib")).into_iter().flatten().flatten() {
                let tools = pkg.path().join("tools");
                for cand in [tools.join("bin").join(&exe), tools.join(&exe)] { if cand.is_file() { hits.push(cand); } }
                for sub in std::fs::read_dir(&tools).into_iter().flatten().flatten() {
                    let cand = sub.path().join("bin").join(&exe);
                    if cand.is_file() { hits.push(cand); }
                }
            }
            // prefer the package named after the tool (ffmpeg for both ffmpeg and ffprobe)
            hits.sort_by_key(|h| !h.to_string_lossy().to_lowercase().contains("\\lib\\ffmpeg"));
            if let Some(h) = hits.into_iter().next() { return h; }
        }
    }
    found.unwrap_or_else(|| PathBuf::from(name))
}

/// Never let a download, upload or cache fill the disk.
pub const MIN_FREE: u64 = 5 << 30;
#[cfg(windows)]
pub fn free_bytes(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut avail = 0u64;
    // SAFETY: a NUL-terminated wide string and a valid out pointer; the other two may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(avail)
}
#[cfg(not(windows))]
pub fn free_bytes(_: &Path) -> Option<u64> { None }

pub fn disk_ok(app: &App) -> Result<(), String> {
    for p in [&app.paths.library, &app.paths.data] {
        if free_bytes(p).is_some_and(|f| f < MIN_FREE) {
            return Err("the disk has less than 5 GB free; make room first".into());
        }
    }
    Ok(())
}

/// Error text that leaves this PC (job errors in /api/jobs) without its folder names.
pub fn scrub(app: &App, text: &str) -> String {
    let mut out = text.to_string();
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let prefixes = [(app.paths.data.to_string_lossy().into_owned(), "<data>"), (app.paths.library.to_string_lossy().into_owned(), "<library>"),
        (profile, "~")];
    for (p, with) in prefixes {
        if p.len() < 3 { continue; }
        for variant in [p.clone(), p.replace('\\', "/"), p.replace('\\', "\\\\")] {
            out = replace_ignore_case(&out, &variant, with);
        }
    }
    out
}
fn replace_ignore_case(s: &str, pat: &str, with: &str) -> String {
    // ASCII lowercasing keeps byte offsets, so indices found in the copy are valid in `s`.
    let (ls, lp) = (s.to_ascii_lowercase(), pat.to_ascii_lowercase());
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = ls[i..].find(&lp) {
        out.push_str(&s[i..i + at]);
        out.push_str(with);
        i += at + lp.len();
    }
    out.push_str(&s[i..]);
    out
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let data = std::env::var("SPHERE_MUSIC_DATA").map(PathBuf::from).unwrap_or_else(|_| Path::new(&local).join("sphere-music"));
    let library = std::env::var("MUSIC_LIBRARY").map(PathBuf::from).unwrap_or_else(|_| {
        Path::new(&std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Music").join("Sphere Music")
    });
    let paths = Paths {
        tmp: data.join("tmp"),
        cache: data.join("cache"),
        ytdlp: data.join("bin").join("yt-dlp.exe"),
        ffmpeg: real_tool("ffmpeg"),
        ffprobe: real_tool("ffprobe"),
        node: which("node.exe").or_else(|| which("node")),
        library,
        data,
    };
    for d in [&paths.data, &paths.library, &paths.tmp, &paths.cache, &paths.data.join("bin")] {
        std::fs::create_dir_all(d).expect("creating data folders");
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(paths.data.join("server.log")) {
        let _ = LOG.set(Mutex::new(f));
    }
    std::panic::set_hook(Box::new(|p| log_line(&format!("panic: {p}"))));
    let _ = LOCAL_TOKEN.set(local_token(&paths.data));
    let _ = std::fs::remove_dir_all(&paths.tmp);
    let _ = std::fs::create_dir_all(&paths.tmp);
    trim_cache(&paths.cache, CACHE_MAX);
    let conn = db::open(&paths.data.join("music.db")).expect("opening music.db");
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .dns_resolver(Arc::new(net::PublicDns))
        .redirect(net::redirects())
        .build()
        .unwrap();
    let proxy_port = net::start_proxy().await.expect("starting the download proxy");
    let app = Arc::new(App { db: Mutex::new(conn), http, paths, notify: tokio::sync::Notify::new(), ytdlp_version: RwLock::new(String::new()), proxy_port });
    log!("library {} | data {} | ffmpeg {} | ffprobe {} | node {:?}", app.paths.library.display(), app.paths.data.display(),
        app.paths.ffmpeg.display(), app.paths.ffprobe.display(), app.paths.node);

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
        .layer(middleware::from_fn(deadline))
        .with_state(app.clone());

    let port = std::env::var("SPHERE_MUSIC_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.expect("the port is taken");
    log!("listening on http://127.0.0.1:{port}");
    serve(listener, router).await;
}

// ------------------------------------------------------------ timeouts ----
// axum::serve sets no hyper timer, so hyper's header-read timeout never fires there: a client
// could hold a connection open forever by sending headers a byte at a time. This is the same
// loop with a timer. HEADER_READ covers only the request head (and idle keep-alive), never a body.
const HEADER_READ: Duration = Duration::from_secs(30);
// Time from the request head to the response head on ordinary routes. Not the body either way:
// a long download or a slow upload body is never cut by it.
const RESPONSE_START: Duration = Duration::from_secs(120);

async fn serve(listener: tokio::net::TcpListener, router: Router) {
    loop {
        let sock = match listener.accept().await {
            Ok((s, _)) => s,
            Err(e) => {
                log!("accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let router = router.clone();
        tokio::spawn(async move {
            let svc = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                router.clone().oneshot(req.map(axum::body::Body::new))
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(HEADER_READ)
                .serve_connection(hyper_util::rt::TokioIo::new(sock), svc)
                .await;
        });
    }
}

/// Routes whose response may legitimately start late: an upload reads its whole body (up to
/// 4 GiB) before answering, and `/stream/{id}?fmt=aac` converts the song first (up to 15 min).
fn no_deadline(path: &str) -> bool {
    path == "/api/upload" || path.starts_with("/stream/")
}

async fn deadline(req: Request, next: Next) -> Response {
    if no_deadline(req.uri().path()) {
        return next.run(req).await;
    }
    match tokio::time::timeout(RESPONSE_START, next.run(req)).await {
        Ok(r) => r,
        Err(_) => err(StatusCode::GATEWAY_TIMEOUT, "the server took too long to answer"),
    }
}

// ------------------------------------------------------------------ auth ----
// The gateway signs every request of a signed-in visitor: X-Sphere-Auth v2, an Ed25519
// signature checked with the gateway's public key (%LOCALAPPDATA%\sphere-auth\signing.pub),
// 60 s, naming music.spherein.space: sphere_auth.rs (vendored from auth-spherein-space/clients).
// Guest links carry amr ["guest"]: they may listen and like songs, nothing else.
// Loopback Host = this PC; its writes also need the token in <data>\local-token.txt.
const OPEN: &[&str] = &["/healthz", "/manifest.json", "/icon.svg", "/icon-192.png", "/icon-512.png", "/apple-touch-icon.png", "/favicon.ico"];

/// Who a request is from, as the guard decided. Every route behind the guard can rely on it.
#[derive(Clone, Debug)]
pub struct Who {
    pub login: String,
    pub guest: bool,
    pub local: bool,
}

static LOCAL_TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// The secret local tools send (X-Music-Token) to write over loopback; made once, kept in the data folder.
fn local_token(data: &Path) -> String {
    let f = data.join("local-token.txt");
    if let Ok(s) = std::fs::read_to_string(&f) {
        let s = s.trim().to_string();
        if s.len() >= 32 && s.chars().all(|c| c.is_ascii_hexdigit()) { return s; }
    }
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("no system randomness");
    let s: String = b.iter().map(|x| format!("{x:02x}")).collect();
    if let Err(e) = std::fs::write(&f, &s) { log!("could not write local-token.txt: {e}"); }
    s
}
fn local_token_ok(headers: &HeaderMap) -> bool {
    let (Some(want), Some(got)) = (LOCAL_TOKEN.get(), headers.get("x-music-token").and_then(|v| v.to_str().ok())) else { return false };
    want.len() == got.len() && want.bytes().zip(got.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

/// What a guest may change: a play count and a like (PATCH with `liked` only, checked in track_patch).
fn guest_may(method: &Method, path: &str) -> bool {
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let track = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match (method, parts.as_slice()) {
        (&Method::POST, ["api", "tracks", id, "play"]) => track(id),
        (&Method::PATCH, ["api", "tracks", id]) => track(id),
        _ => false,
    }
}

/// A clock in seconds is not unique enough for temp names; this is.
pub fn seq() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn host_of(headers: &HeaderMap) -> Option<String> {
    Some(headers.get(header::HOST)?.to_str().ok()?.split(':').next()?.to_lowercase())
}
fn loopback(host: &str) -> bool {
    host == "127.0.0.1" || host == "localhost"
}

fn signed_in(headers: &HeaderMap) -> Option<Who> {
    let host = host_of(headers)?;
    if loopback(&host) {
        // "This PC" means a direct request. Anything relayed by Cloudflare, the gateway or another
        // proxy carries one of these and is never trusted on the Host name alone.
        let relayed = ["forwarded", "x-forwarded-for", "x-forwarded-host", "x-real-ip", "cf-connecting-ip", "cf-ray", "via"]
            .iter().any(|h| headers.contains_key(*h));
        return (!relayed).then(|| Who { login: "local".into(), guest: false, local: true });
    }
    if host != HOST {
        return None;
    }
    let token = headers.get("x-sphere-auth")?.to_str().ok()?;
    let p = sphere_auth::verify(&sphere_auth::public_key()?, token, HOST, db::now() as f64, true)?;
    // The gateway vouches for the account; only the owner's may in (guests carry the owner's sub).
    if !owners::is_owner(&p) {
        return None;
    }
    let login = p["login"].as_str().unwrap_or_default().to_string();
    let guest = login == "guest" || sphere_auth::is_guest(&p);
    Some(Who { login, guest, local: false })
}

fn forbidden(msg: &str) -> Response {
    (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], Json(json!({"error": msg}))).into_response()
}

async fn guard(mut req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let open = OPEN.contains(&path.as_str());
    let who = signed_in(req.headers());
    if !open && who.is_none() {
        return (StatusCode::UNAUTHORIZED, [(header::CACHE_CONTROL, "no-store")], "Sign in at https://auth.spherein.space").into_response();
    }
    let h = req.headers();
    let text = |n: &str| h.get(n).and_then(|v| v.to_str().ok());
    let cross = matches!(text("sec-fetch-site"), Some("cross-site" | "same-site"));
    if req.method() != Method::GET && req.method() != Method::HEAD {
        // Writes must come from this page (no cross-site form posts or fetches). The Origin has to be
        // exactly the address the request was sent to; only tools on this PC (curl, scripts: loopback,
        // no Origin) may leave it out, and they must send the local token.
        let local = host_of(h).map(|x| loopback(&x)).unwrap_or(false);
        let same = match text("origin") {
            Some(o) if local => text("host").map(|host| o == format!("http://{host}")).unwrap_or(false),
            Some(o) => o == format!("https://{HOST}"),
            None => local,
        };
        if !same || cross {
            return (StatusCode::FORBIDDEN, "cross-site request").into_response();
        }
        if let Some(w) = &who {
            if w.local && !local_token_ok(h) {
                return forbidden("local writes need the X-Music-Token header (the token is in local-token.txt in the data folder)");
            }
            if w.guest && !guest_may(req.method(), &path) {
                return forbidden("guest links can listen and like songs, nothing else");
            }
        }
    } else if cross && (path.starts_with("/stream/") || path.starts_with("/cover/")) {
        // Another site embedding a stream (or making the server transcode one) with your sign-in.
        return forbidden("cross-site request");
    }
    if let Some(w) = who {
        req.extensions_mut().insert(w);
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("default-src 'none'; script-src 'self'; frame-src https://www.youtube.com; style-src 'self'; connect-src 'self'; media-src 'self' blob:; \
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
        fn web_file(name: &str) -> Option<(&'static str, &'static [u8])> {
            match name {
                $($name => Some(($ty, include_bytes!(concat!("../web/", $name)).as_slice())),)*
                _ => None,
            }
        }
    };
}

// index.html links these as /app.js?v=<hash of the file>, so a browser keeps them for a year and fetches them
// again only when a build changes them. index.html itself stays no-cache, so it always names the current hash.
const VERSIONED: [&str; 2] = ["app.js", "style.css"];

static INDEX_HTML: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let mut html = String::from_utf8_lossy(web_file("index.html").expect("web/index.html").1).into_owned();
    for f in VERSIONED {
        let digest = Sha256::digest(web_file(f).expect("versioned web file").1);
        let tag: String = digest[..5].iter().map(|b| format!("{b:02x}")).collect();
        html = html.replace(&format!("\"/{f}\""), &format!("\"/{f}?v={tag}\""));
    }
    html
});

fn asset(name: &str) -> Response {
    if name == "index.html" {
        return ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
            INDEX_HTML.as_str()).into_response();
    }
    match web_file(name) {
        Some((ty, body)) => {
            let cache = if VERSIONED.contains(&name) { "private, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, ty), (header::CACHE_CONTROL, cache)], body).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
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
    // The details (paths, SQL) go to the log, not to the browser.
    log!("internal error: {e}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "something went wrong on the server (see server.log)")
}
fn ok(v: Value) -> R {
    Ok(Json(v).into_response())
}

async fn healthz(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    let c = app.db.lock().unwrap();
    let tracks: i64 = c.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0)).unwrap_or(-1);
    let queued: i64 = c.query_row("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')", [], |r| r.get(0)).unwrap_or(-1);
    let v = app.ytdlp_version.read().unwrap().clone();
    let ok = tracks >= 0 && app.paths.ytdlp.exists();
    // The path is open (health checks); the details are only for this PC and signed-in visitors.
    let body = if signed_in(&headers).is_some() { json!({"ok": ok, "tracks": tracks, "queue": queued, "yt_dlp": v}) } else { json!({"ok": ok}) };
    (if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }, Json(body)).into_response()
}

async fn state(State(app): State<Arc<App>>, headers: HeaderMap) -> R {
    let c = app.db.lock().unwrap();
    let tracks = db::all_tracks(&c).map_err(ise)?;
    let playlists = db::playlists(&c).map_err(ise)?;
    let active: i64 = c.query_row("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')", [], |r| r.get(0)).map_err(ise)?;
    let size: i64 = tracks.iter().map(|t| t.size).sum();
    let who = signed_in(&headers);
    // Where the files live on disk is only shown on this PC.
    let path = who.as_ref().filter(|w| w.local).map(|_| app.paths.library.display().to_string());
    ok(json!({"tracks": tracks, "playlists": playlists, "active_jobs": active, "library_bytes": size,
        "library_path": path, "user": who.as_ref().map(|w| w.login.clone()), "guest": who.as_ref().map(|w| w.guest).unwrap_or(true),
        "yt_dlp": *app.ytdlp_version.read().unwrap()}))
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
async fn track_patch(State(app): State<Arc<App>>, Extension(who): Extension<Who>, UrlPath(id): UrlPath<i64>, Json(p): Json<TrackPatch>) -> R {
    let edits = p.title.is_some() || p.artist.is_some() || p.album.is_some() || p.album_artist.is_some() || p.track_no.is_some() || p.year.is_some();
    if who.guest && edits {
        return Err(err(StatusCode::FORBIDDEN, "guest links can listen and like songs, nothing else"));
    }
    let c = app.db.lock().unwrap();
    db::track(&c, id).map_err(ise)?.ok_or_else(|| err(StatusCode::NOT_FOUND, "no such track"))?;
    if let Some(l) = p.liked {
        c.execute("UPDATE tracks SET liked=?2 WHERE id=?1", rusqlite::params![id, if l { db::now() } else { 0 }]).map_err(ise)?;
    }
    for (col, v) in [("title", &p.title), ("artist", &p.artist), ("album", &p.album), ("album_artist", &p.album_artist)] {
        if let Some(v) = v {
            if col == "title" && v.trim().is_empty() { return Err(bad("title can't be empty")); }
            c.execute(&format!("UPDATE tracks SET {col}=?2 WHERE id=?1"), rusqlite::params![id, v.trim().chars().take(300).collect::<String>()]).map_err(ise)?;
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

/// Room left in the download queue, or the answer to give when there is none (or no disk space).
fn queue_room(app: &App, wanted: usize) -> Result<i64, Response> {
    disk_ok(app).map_err(|e| err(StatusCode::INSUFFICIENT_STORAGE, e))?;
    let active = db::active_jobs(&app.db.lock().unwrap()).map_err(ise)?;
    let room = db::MAX_QUEUED - active;
    if (wanted as i64) > room {
        return Err(err(StatusCode::TOO_MANY_REQUESTS,
            format!("the download queue holds {} songs at most and has room for {}; wait for it to empty", db::MAX_QUEUED, room.max(0))));
    }
    Ok(room)
}

fn enqueue(app: &App, metas: &[Value]) -> Result<Vec<i64>, Response> {
    queue_room(app, metas.len())?;
    let c = app.db.lock().unwrap();
    let ids = metas.iter().map(|m| db::add_job(&c, m)).collect::<Result<Vec<_>, _>>().map_err(ise)?;
    drop(c);
    app.notify.notify_waiters();
    Ok(ids)
}

/// One song (from search: video_id + names), or any link yt-dlp understands, or a Spotify link.
async fn download_one(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    if let Some(p) = b["playlist_id"].as_i64() {
        if !db::playlist_exists(&app.db.lock().unwrap(), p) { return Err(bad("no such playlist")); }
    }
    if let Some(v) = b["video_id"].as_str().map(String::from) {
        if v.len() != 11 || !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { return Err(bad("bad video id")); }
        // Only these fields reach the job (and from there file names, tags and the cover fetch).
        let clip = |k: &str, max: usize| b[k].as_str().map(|s| s.trim().chars().take(max).collect::<String>()).filter(|s| !s.is_empty());
        let mut m = json!({"kind": "song", "video_id": v, "playlist_id": b["playlist_id"].as_i64()});
        for k in ["title", "artist", "album", "album_artist"] {
            if let Some(x) = clip(k, 300) { m[k] = json!(x); }
        }
        if let Some(c) = clip("cover", 2000).filter(|c| c.starts_with("https://") && net::check_url(c).is_ok()) { m["cover"] = json!(c); }
        if let Some(n) = b["track_no"].as_i64().filter(|n| (0..1000).contains(n)) { m["track_no"] = json!(n); }
        if let Some(y) = b["year"].as_i64().filter(|y| (0..10000).contains(y)) { m["year"] = json!(y); }
        if let Some(d) = b["duration"].as_f64().filter(|d| d.is_finite() && *d >= 0.0) { m["duration"] = json!(d); }
        if b["now"].as_bool() == Some(true) { m["now"] = json!(true); }
        // Played before it was downloaded: reuse a job already waiting for it, ahead of the rest.
        if b["now"].as_bool() == Some(true) {
            if let Some(id) = db::bump_song_job(&app.db.lock().unwrap(), &v).map_err(ise)? {
                return ok(json!({"jobs": [id]}));
            }
        }
        let ids = enqueue(&app, &[m])?;
        return ok(json!({"jobs": ids}));
    }
    let url = b["url"].as_str().unwrap_or("").trim().to_string();
    if url.len() > 2000 { return Err(bad("that link is too long")); }
    // Links go to yt-dlp: only the music sites this app is for, on public internet addresses.
    net::check_source(&url).map_err(bad)?;
    net::check_public(&url).await.map_err(bad)?;
    queue_room(&app, 1)?;
    if let Some((kind, id)) = spotify::parse(&url) {
        let list = spotify::fetch(&app.http, &kind, &id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
        queue_room(&app, list.tracks.len())?;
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
    let ids = enqueue(&app, &[json!({"kind": "url", "url": url, "playlist_id": b["playlist_id"].as_i64(), "new_playlist": b["new_playlist"].as_bool()})])?;
    ok(json!({"jobs": ids}))
}

async fn download_album(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let id = b["browse_id"].as_str().ok_or_else(|| bad("browse_id missing"))?;
    let a = ytm::album(&app.http, id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let wanted = b["video_ids"].as_array().map(|v| v.len()).unwrap_or(a.tracks.len()).min(a.tracks.len());
    queue_room(&app, wanted)?;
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
    queue_room(&app, 1)?;
    app.db.lock().unwrap().execute("UPDATE jobs SET status='queued', progress=0, error=NULL, finished_at=NULL, attempts=0 WHERE id=?1 AND status='failed'", [id]).map_err(ise)?;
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
const MAX_FILE: u64 = 2 << 30;
async fn upload(State(app): State<Arc<App>>, mut mp: Multipart) -> R {
    let mut added = Vec::new();
    let mut errors = Vec::new();
    let playlist: Option<i64> = None;
    let full = |e: String| err(StatusCode::INSUFFICIENT_STORAGE, e);
    disk_ok(&app).map_err(full)?;
    while let Some(mut field) = mp.next_field().await.map_err(|e| bad(e.to_string()))? {
        let name = field.file_name().unwrap_or("upload").to_string();
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !["flac", "mp3", "m4a", "opus", "ogg", "wav", "aac", "aiff", "aif", "wv", "ape", "webm", "mka"].contains(&ext.as_str()) {
            errors.push(format!("{name}: not an audio file"));
            continue;
        }
        // Removed on every way out of this loop: errors, early returns, and a visitor who goes
        // away mid-upload (the handler is dropped). Declared before the file so it drops after it.
        let dir = download::TempDir(app.paths.tmp.join(format!("upload-{}-{}", db::now(), seq())));
        tokio::fs::create_dir_all(&dir.0).await.map_err(ise)?;
        let tmp = dir.0.join(format!("src.{ext}"));
        let mut f = tokio::fs::File::create(&tmp).await.map_err(ise)?;
        let mut hash = Sha256::new();
        let mut size: u64 = 0;
        let mut checked: u64 = 0;
        while let Some(chunk) = field.chunk().await.map_err(|e| bad(e.to_string()))? {
            size += chunk.len() as u64;
            if size > MAX_FILE {
                return Err(bad(format!("{name}: larger than 2 GB")));
            }
            if size - checked > 64 << 20 {
                checked = size;
                disk_ok(&app).map_err(full)?;
            }
            hash.update(&chunk);
            f.write_all(&chunk).await.map_err(ise)?;
        }
        f.flush().await.map_err(ise)?;
        drop(f);
        let sid = format!("sha256:{}", hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>());
        let r = store_upload(&app, &tmp, &name, &ext, &sid, &dir.0).await;
        drop(dir);
        match r {
            Ok(id) => added.push(id),
            Err(e) => errors.push(scrub(&app, &format!("{name}: {e}"))),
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
    let folder = download::album_dir(&app.paths.library, &album_artist, &album);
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
        if cached.exists() {
            touch(&cached);   // the cache is trimmed least recently used first, by mtime
            return serve_file(&cached, req).await;
        }
        // One conversion per song: a second request for the same song waits on its lock and then
        // finds the cached file. At most two conversions run at a time.
        static TRANSCODES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        static RUNNING: Mutex<Option<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
        let lock = RUNNING.lock().unwrap().get_or_insert_with(HashMap::new).entry(id).or_default().clone();
        let held = lock.lock().await;
        if !cached.exists() {
            if disk_ok(&app).is_err() {
                return StatusCode::INSUFFICIENT_STORAGE.into_response();
            }
            let _slot = TRANSCODES.acquire().await.ok();
            let part = download::TempFile(app.paths.cache.join(format!("{id}.{}.part.m4a", seq())));
            let mut c = tokio::process::Command::new(&app.paths.ffmpeg);
            c.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(&path)
                .args(["-map", "0:a:0", "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]).arg(&part.0);
            match download::run_capped(c, 900, 1 << 20).await {
                Ok(o) if o.status.success() => { let _ = std::fs::rename(&part.0, &cached); }
                _ => {
                    drop(held);
                    if let Some(m) = RUNNING.lock().unwrap().as_mut() { m.remove(&id); }
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                }
            }
            let dir = app.paths.cache.clone();
            tokio::task::spawn_blocking(move || trim_cache(&dir, CACHE_MAX));
        }
        drop(held);
        if let Some(m) = RUNNING.lock().unwrap().as_mut() { m.remove(&id); }
        return serve_file(&cached, req).await;
    }
    serve_file(&path, req).await
}

fn touch(f: &Path) {
    if let Ok(file) = std::fs::File::options().write(true).open(f) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// The AAC copies kept for browsers without Opus/FLAC: at most 2 GB, least recently played go first.
const CACHE_MAX: u64 = 2 << 30;
fn trim_cache(dir: &Path, max: u64) {
    let now = std::time::SystemTime::now();
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (e.path(), e.metadata()) else { continue };
        if !m.is_file() { continue; }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let mtime = m.modified().unwrap_or(now);
        if name.ends_with(".part.m4a") {
            // a conversion that died with the server
            if now.duration_since(mtime).unwrap_or_default() > Duration::from_secs(3600) { let _ = std::fs::remove_file(&p); }
        } else if name.ends_with(".m4a") {
            files.push((mtime, m.len(), p));
        }
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= max { break; }
        if std::fs::remove_file(&p).is_ok() { total -= len; }   // one being served stays (Windows refuses)
    }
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
// YouTube changes often; yt-dlp (installed by scripts/install.ps1) self-updates once a day.
async fn keep_ytdlp_current(app: Arc<App>) {
    loop {
        if !app.paths.ytdlp.exists() {
            // Not fetched from here on purpose: Defender's ML heuristic quarantined an earlier copy of
            // this server for downloading an .exe itself. scripts/install.ps1 fetches it, SHA-256 checked.
            log!("yt-dlp is missing from {}; downloads will fail until scripts/install.ps1 is run again (it fetches yt-dlp with its SHA-256 checked)",
                app.paths.ytdlp.display());
        } else {
            let mut c = tokio::process::Command::new(&app.paths.ytdlp);
            c.args(["--ignore-config", "-U"]);
            if let Ok(o) = download::run_capped(c, 180, 1 << 20).await {
                let out = String::from_utf8_lossy(&o.stdout);
                if let Some(l) = out.lines().rev().find(|l| !l.trim().is_empty()) { log!("yt-dlp -U: {}", l.trim()); }
            }
            let mut c = tokio::process::Command::new(&app.paths.ytdlp);
            c.args(["--ignore-config", "--version"]);
            if let Ok(o) = download::run_capped(c, 60, 4096).await {
                *app.ytdlp_version.write().unwrap() = String::from_utf8_lossy(&o.stdout).trim().to_string();
            }
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn b64(b: &[u8]) -> String { base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b) }
    fn mint(pair: &Ed25519KeyPair, p: Value) -> String {
        let body = b64(p.to_string().as_bytes());
        format!("v2.{body}.{}", b64(pair.sign(format!("v2.{body}").as_bytes()).as_ref()))
    }
    fn pair() -> Ed25519KeyPair {
        let rng = ring::rand::SystemRandom::new();
        Ed25519KeyPair::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&rng).unwrap().as_ref()).unwrap()
    }

    #[test]
    fn a_v2_assertion_is_checked_against_the_key_the_pinned_host_and_the_clock() {
        let (k, other) = (pair(), pair());
        let public = k.public_key().as_ref().to_vec();
        let me = json!({"sub": "1", "login": "o", "host": HOST, "iat": 1000, "exp": 1060, "amr": ["hwk"]});
        assert_eq!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 1030.0, true).unwrap()["sub"], "1");
        assert!(sphere_auth::verify(&public, &mint(&other, me.clone()), HOST, 1030.0, true).is_none());
        assert!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 1061.0, true).is_none());
        assert!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 969.0, true).is_none());
        // a token for another site, whatever Host the request claims
        let mut west = me.clone();
        west["host"] = json!("west.spherein.space");
        assert!(sphere_auth::verify(&public, &mint(&k, west), HOST, 1030.0, true).is_none());
        // v1 is never accepted, nor a payload without amr
        assert!(sphere_auth::verify(&public, &mint(&k, me.clone()).replacen("v2", "v1", 1), HOST, 1030.0, true).is_none());
        let mut no_amr = me;
        no_amr.as_object_mut().unwrap().remove("amr");
        assert!(sphere_auth::verify(&public, &mint(&k, no_amr), HOST, 1030.0, true).is_none());
    }

    #[test]
    fn a_guest_assertion_is_signed_in_as_a_guest_and_may_not_write() {
        let k = pair();
        let dir = std::env::temp_dir().join(format!("sphere-music-key-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut der = sphere_auth::ED25519_SPKI_PREFIX.to_vec();
        der.extend_from_slice(k.public_key().as_ref());
        let pem = format!("-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n", base64::engine::general_purpose::STANDARD.encode(&der));
        assert_eq!(sphere_auth::ed25519_from_pem(&pem).unwrap(), k.public_key().as_ref());
        std::fs::write(dir.join("signing.pub"), &pem).unwrap();
        std::env::set_var("SPHERE_AUTH_PUBLIC_KEY_FILE", dir.join("signing.pub"));
        std::env::set_var("SPHERE_OWNER_IDS", "1");
        let now = db::now();
        let with = |token: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_static(HOST));
            h.insert("x-sphere-auth", HeaderValue::from_str(token).unwrap());
            h
        };
        let guest = mint(&k, json!({"sub": "1", "login": "guest", "host": HOST, "iat": now, "exp": now + 60, "amr": ["guest"]}));
        let who = signed_in(&with(&guest)).expect("a valid guest is signed in");
        assert!(who.guest && !who.local);
        // the owner, by id
        let owner = mint(&k, json!({"sub": "1", "login": "o", "host": HOST, "iat": now, "exp": now + 60, "amr": ["hwk"]}));
        let who = signed_in(&with(&owner)).expect("the owner is signed in");
        assert!(!who.guest && !who.local && who.login == "o");
        // a valid assertion for any other account is nobody, owner or guest
        let stranger = mint(&k, json!({"sub": "2", "login": "o", "host": HOST, "iat": now, "exp": now + 60, "amr": ["hwk"]}));
        assert!(signed_in(&with(&stranger)).is_none());
        let stranger_guest = mint(&k, json!({"sub": "2", "login": "guest", "host": HOST, "iat": now, "exp": now + 60, "amr": ["guest"]}));
        assert!(signed_in(&with(&stranger_guest)).is_none());
        // no owner ids configured: nobody, not everybody
        std::env::set_var("SPHERE_OWNER_IDS", "");
        assert!(signed_in(&with(&owner)).is_none());
        std::env::remove_var("SPHERE_OWNER_IDS");
        // a request claiming loopback while relayed is nobody
        let mut relayed = HeaderMap::new();
        relayed.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8860"));
        relayed.insert("x-forwarded-for", HeaderValue::from_static("1.2.3.4"));
        assert!(signed_in(&relayed).is_none());
        std::env::remove_var("SPHERE_AUTH_PUBLIC_KEY_FILE");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(guest_may(&Method::POST, "/api/tracks/12/play"));
        assert!(guest_may(&Method::PATCH, "/api/tracks/12"));
        for (m, p) in [(Method::DELETE, "/api/tracks/12"), (Method::POST, "/api/upload"), (Method::POST, "/api/download"),
            (Method::POST, "/api/download/album"), (Method::POST, "/api/jobs/clear"), (Method::POST, "/api/jobs/3/retry"),
            (Method::DELETE, "/api/jobs/3"), (Method::POST, "/api/playlists"), (Method::PATCH, "/api/playlists/1"),
            (Method::DELETE, "/api/playlists/1"), (Method::POST, "/api/playlists/1/tracks"), (Method::POST, "/api/playlists/1/move"),
            (Method::DELETE, "/api/playlists/1/entries/2"), (Method::POST, "/api/tracks/x/play"), (Method::POST, "/api/tracks/1/play/x")] {
            assert!(!guest_may(&m, p), "{m} {p}");
        }
    }

    #[test]
    fn uploads_and_streams_have_no_response_deadline() {
        assert!(no_deadline("/api/upload") && no_deadline("/stream/12"));
        for p in ["/api/state", "/api/search", "/api/uploads", "/cover/1", "/", "/healthz"] {
            assert!(!no_deadline(p), "{p}");
        }
    }

    #[test]
    fn local_paths_are_scrubbed_from_errors() {
        assert_eq!(replace_ignore_case("ERROR: c:\\users\\Bob\\x.opus: bad", "C:\\Users\\bob", "~"), "ERROR: ~\\x.opus: bad");
        assert_eq!(replace_ignore_case("a C:/D/x C:/d/y", "c:/d", "<data>"), "a <data>/x <data>/y");
    }

    #[test]
    fn the_transcode_cache_drops_the_oldest_first() {
        let dir = std::env::temp_dir().join(format!("sphere-music-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["1.m4a", "2.m4a", "3.m4a"].iter().enumerate() {
            let f = dir.join(name);
            std::fs::write(&f, vec![0u8; 1000]).unwrap();
            let file = std::fs::File::options().write(true).open(&f).unwrap();
            file.set_modified(std::time::SystemTime::now() - Duration::from_secs(100 - i as u64 * 10)).unwrap();
        }
        trim_cache(&dir, 2000);
        assert!(!dir.join("1.m4a").exists() && dir.join("2.m4a").exists() && dir.join("3.m4a").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}