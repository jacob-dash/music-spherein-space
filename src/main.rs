#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]
// sphere-music: music.spherein.space. A private Spotify-style library.
//
//   browser ─► Cloudflare ─► cloudflared ─► sphere-auth (8700, enforce) ─► here (127.0.0.1:8860)
//
// Search comes from YouTube Music, audio from yt-dlp (original stream, never re-encoded),
// files live in the library folder, the index in PostgreSQL (DATABASE_URL).
mod db;
#[cfg(feature = "legacy")]
mod legacy;
mod deezer;
mod download;
mod dupes;
mod listening;
mod lyrics;
mod mixes;
mod net;
mod owners;
mod scan;
mod similar;
mod sphere_auth;
mod sphere_errors;
mod sphere_kit;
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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The log: one file per UTC day (server-YYYY-MM-DD.log in the data folder), the last LOG_DAYS kept.
struct LogFiles {
    dir: PathBuf,
    day: String,
    file: Option<std::fs::File>,
}
const LOG_DAYS: i64 = 14;
static LOG: std::sync::OnceLock<Mutex<LogFiles>> = std::sync::OnceLock::new();
/// Appends to the day's log file (there is no console in release builds), or stdout without one.
pub fn log_line(msg: &str) {
    let now = stamp();
    let line = format!("{now} {msg}\n");
    let Some(log) = LOG.get() else {
        print!("{line}");
        return;
    };
    use std::io::Write;
    let Ok(mut l) = log.lock() else { return };
    if l.day != now[..10] {
        l.day = now[..10].to_string();
        let name = format!("server-{}.log", l.day);
        l.file = std::fs::OpenOptions::new().create(true).append(true).open(l.dir.join(name)).ok();
        prune_logs(&l.dir);
    }
    if let Some(f) = l.file.as_mut() {
        let _ = f.write_all(line.as_bytes());
    }
}
fn prune_logs(dir: &Path) {
    let cutoff = format!("server-{}.log", &stamp_at(db::now() - LOG_DAYS * 86400)[..10]);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // server-YYYY-MM-DD.log names sort by date
        if name.len() == "server-0000-00-00.log".len() && name.starts_with("server-") && name.ends_with(".log") && name < cutoff {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn stamp() -> String {
    stamp_at(db::now())
}

pub fn stamp_at(t: i64) -> String {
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
    /// yt-dlp's --js-runtimes value ("node:<path>", "quickjs:<path>"), for YouTube's challenges
    pub js_runtime: Option<String>,
}

pub struct App {
    pub db: db::Db,
    /// the schema is in place and the database answered once since start
    pub ready: AtomicBool,
    pub http: reqwest::Client,
    pub paths: Paths,
    pub notify: tokio::sync::Notify,
    pub ytdlp_version: RwLock<String>,
    /// net.rs proxy every yt-dlp request goes through
    pub proxy_port: u16,
    /// this copy holds the leader lock: it runs the downloads
    pub leader: AtomicBool,
    /// true once the server is shutting down (SIGTERM, Ctrl-C)
    pub stop: tokio::sync::watch::Sender<bool>,
    /// the download workers, waited for on shutdown
    pub workers: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    /// the last (or running) library rescan
    pub scan: Mutex<scan::Report>,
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
        if let Some(js) = &self.paths.js_runtime {
            v.push("--js-runtimes".into());
            v.push(js.clone());
        }
        v.push("--ffmpeg-location".into());
        v.push(self.paths.ffmpeg.to_string_lossy().into_owned());
        v
    }
}

/// Environment variables an outside tool may see. Everything else this server holds (DATABASE_URL,
/// MUSIC_LOCAL_TOKEN, PG*, proxies...) stays out of yt-dlp, ffmpeg and the JS runtime yt-dlp starts.
const TOOL_ENV: &[&str] = &["PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "TEMP", "TMP", "TMPDIR", "HOME",
    "USERPROFILE", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "LANG", "LC_ALL",
    "LC_CTYPE", "TZ"];

/// A command for an outside tool, started with a clean environment (TOOL_ENV only).
pub fn tool(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    let mut c = tokio::process::Command::new(program);
    c.env_clear();
    for (k, v) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| TOOL_ENV.iter().any(|x| x.eq_ignore_ascii_case(k))) {
            c.env(k, v);
        }
    }
    c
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
#[cfg(unix)]
pub fn free_bytes(p: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    // SAFETY: a NUL-terminated path and a zeroed struct the call fills in.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}
#[cfg(not(any(windows, unix)))]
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

/// DATABASE_URL, else the DATABASE_URL line of SPHERE_MUSIC_DB_ENV (default on Windows:
/// Infrastructure\data\sphere-k8s\secrets\music.env, the file the cluster kit writes).
fn database_url() -> Option<String> {
    if let Ok(u) = std::env::var("DATABASE_URL") {
        if !u.is_empty() { return Some(u); }
    }
    let file = std::env::var("SPHERE_MUSIC_DB_ENV").map(PathBuf::from).ok().or_else(|| {
        std::env::var("USERPROFILE").ok().map(|h| Path::new(&h).join("Desktop").join("Infrastructure").join("data").join("sphere-k8s").join("secrets").join("music.env"))
    })?;
    let text = std::fs::read_to_string(file).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
}

/// Connects (retrying until the database answers) and applies the migrations; until then /healthz
/// answers 503. Then `lead` takes over.
async fn bring_up_database(app: Arc<App>) {
    let mut wait = Duration::from_secs(1);
    loop {
        match app.db.migrate().await {
            Ok(()) => break,
            Err(e) => {
                log!("database not ready ({e}); retrying in {}s", wait.as_secs());
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(30));
            }
        }
    }
    app.ready.store(true, Ordering::Relaxed);
    log!("database ready");
    lead(app).await;
}

/// Holds the leader lock while it can. The first time this copy gets it: jobs the last leader left
/// "running" go back in the queue, its leftover job folders go, and the workers start. Without the
/// lock (another copy has it) the site still answers; only downloads wait.
async fn lead(app: Arc<App>) {
    let mut stop = app.stop.subscribe();
    let (mut first, mut said_waiting) = (true, false);
    loop {
        match app.db.try_leader().await {
            Ok(Some(conn)) => {
                if first {
                    let mut wait = Duration::from_secs(1);
                    while let Err(e) = app.db.requeue_interrupted().await {
                        log!("could not put interrupted jobs back ({e}); retrying");
                        tokio::time::sleep(wait).await;
                        wait = (wait * 2).min(Duration::from_secs(30));
                    }
                    clean_tmp(&app.paths.tmp);
                    *app.workers.lock().unwrap() = download::spawn_workers(app.clone());
                    first = false;
                }
                app.leader.store(true, Ordering::Relaxed);
                said_waiting = false;
                log!("holding the leader lock: this copy runs the downloads");
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                        _ = crate::stopped(&mut stop) => return,
                    }
                    let alive = tokio::time::timeout(Duration::from_secs(5), conn.simple_query("SELECT 1")).await;
                    if !matches!(alive, Ok(Ok(_))) {
                        break;
                    }
                }
                app.leader.store(false, Ordering::Relaxed);
                log!("lost the leader lock (database connection dropped); downloads wait until it is back");
            }
            Ok(None) => {
                if !said_waiting {
                    log!("another copy holds the leader lock; downloads wait here until it lets go");
                    said_waiting = true;
                }
            }
            Err(e) => log!("leader lock: {e}"),
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            _ = crate::stopped(&mut stop) => return,
        }
    }
}

/// The leader's start: job folders belong to it (every job is queued again), uploads only once
/// they are old enough that no other copy can still be writing them.
fn clean_tmp(tmp: &Path) {
    let now = std::time::SystemTime::now();
    for e in std::fs::read_dir(tmp).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old = e.metadata().and_then(|m| m.modified()).ok()
            .is_some_and(|t| now.duration_since(t).unwrap_or_default() > Duration::from_secs(6 * 3600));
        if name.starts_with("job-") || old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Resolves once the server is shutting down (the guard `wait_for` hands back is dropped in here,
/// so callers can select on this from Send futures).
pub async fn stopped(rx: &mut tokio::sync::watch::Receiver<bool>) {
    let _ = rx.wait_for(|s| *s).await;
}

/// SIGTERM (Kubernetes, tini) or Ctrl-C.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    let data = std::env::var("SPHERE_MUSIC_DATA").map(PathBuf::from).unwrap_or_else(|_| Path::new(&local).join("sphere-music"));
    let library = std::env::var("MUSIC_LIBRARY").map(PathBuf::from).unwrap_or_else(|_| {
        Path::new(&std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Music").join("Sphere Music")
    });
    let tool = |env: &str, name: &str| std::env::var(env).map(PathBuf::from).unwrap_or_else(|_| real_tool(name));
    let paths = Paths {
        tmp: std::env::var("SPHERE_MUSIC_TMP").map(PathBuf::from).unwrap_or_else(|_| data.join("tmp")),
        cache: data.join("cache"),
        ytdlp: data.join("bin").join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }),
        ffmpeg: tool("MUSIC_FFMPEG", "ffmpeg"),
        ffprobe: tool("MUSIC_FFPROBE", "ffprobe"),
        js_runtime: std::env::var("MUSIC_JS_RUNTIME").ok().filter(|s| !s.is_empty())
            .or_else(|| which("node.exe").or_else(|| which("node")).map(|n| format!("node:{}", n.display()))),
        library,
        data,
    };
    let url = database_url().unwrap_or_else(|| {
        eprintln!("DATABASE_URL is not set (and no music.env was found)");
        std::process::exit(2);
    });
    let database = db::Db::new(&url, paths.library.clone()).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });

    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--import-legacy") {
        #[cfg(feature = "legacy")]
        {
            let Some(dir) = args.get(i + 1) else { eprintln!("--import-legacy <old data folder>"); std::process::exit(2) };
            let flag = |f: &str| args.iter().any(|a| a == f);
            match legacy::import(&database, Path::new(dir), flag("--mirror"), flag("--rename")).await {
                Ok(()) => std::process::exit(0),
                Err(e) => { eprintln!("import failed: {e}"); std::process::exit(1) }
            }
        }
        #[cfg(not(feature = "legacy"))]
        {
            let _ = i;
            eprintln!("this build has no SQLite importer: cargo build --release --features legacy");
            std::process::exit(2);
        }
    }

    for d in [&paths.data, &paths.library, &paths.tmp, &paths.cache, &paths.data.join("bin")] {
        std::fs::create_dir_all(d).expect("creating data folders");
    }
    // SPHERE_MUSIC_LOG=stdout (containers): no log file, the runtime keeps stdout.
    if std::env::var("SPHERE_MUSIC_LOG").as_deref() != Ok("stdout") {
        let _ = LOG.set(Mutex::new(LogFiles { dir: paths.data.clone(), day: String::new(), file: None }));
    }
    std::panic::set_hook(Box::new(|p| log_line(&format!("panic: {p}"))));
    sphere_errors::init("music", sphere_errors::Options {
        build: sphere_kit::build_info()["commit"].as_str().map(str::to_string),
        messages: true,
        spool: Some(paths.data.join("errors.spool")),
    });
    sphere_errors::install_panic_hook();
    let _ = LOCAL_TOKEN.set(local_token(&paths.data));
    // A fresh volume gets the yt-dlp the image ships (it updates itself daily from there).
    if let (false, Ok(seed)) = (paths.ytdlp.exists(), std::env::var("MUSIC_YTDLP_SEED")) {
        match std::fs::copy(&seed, &paths.ytdlp) {
            Ok(_) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&paths.ytdlp, std::fs::Permissions::from_mode(0o755));
                }
            }
            Err(e) => log!("could not copy yt-dlp from {seed}: {e}"),
        }
    }
    trim_cache(&paths.cache, CACHE_MAX);
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .dns_resolver(Arc::new(net::PublicDns))
        .redirect(net::redirects())
        .build()
        .unwrap();
    let proxy_port = net::start_proxy().await.expect("starting the download proxy");
    let app = Arc::new(App { db: database, ready: AtomicBool::new(false), http, paths, notify: tokio::sync::Notify::new(),
        ytdlp_version: RwLock::new(String::new()), proxy_port, leader: AtomicBool::new(false),
        stop: tokio::sync::watch::channel(false).0, workers: Mutex::new(Vec::new()), scan: Mutex::new(scan::Report::default()) });
    log!("library {} | data {} | ffmpeg {} | ffprobe {} | js {:?}", app.paths.library.display(), app.paths.data.display(),
        app.paths.ffmpeg.display(), app.paths.ffprobe.display(), app.paths.js_runtime);

    sphere_errors::start(app.db.error_writer());
    tokio::spawn(keep_ytdlp_current(app.clone()));
    tokio::spawn(bring_up_database(app.clone()));
    let router = app_router(app.clone());

    let port = std::env::var("SPHERE_MUSIC_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT);
    // 127.0.0.1 on Windows; SPHERE_MUSIC_BIND=0.0.0.0 in a pod (the gateway reaches it by Service).
    let bind = std::env::var("SPHERE_MUSIC_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = tokio::net::TcpListener::bind((bind.as_str(), port)).await.expect("the port is taken");
    log!("listening on http://{bind}:{port}");
    serve(listener, router, stop_signal()).await;

    // Shutting down: no new connections; a running download is stopped and handed back to the
    // queue (not counted as a failed start), within the pod's grace period.
    log!("shutting down");
    let _ = app.stop.send(true);
    let workers = std::mem::take(&mut *app.workers.lock().unwrap());
    let all = async {
        for w in workers {
            let _ = w.await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(10), all).await.is_err() {
        log!("the workers did not finish within 10 s; the next start puts their jobs back");
    }
    log!("stopped");
}

/// Every route, behind the guard and the time limits.
fn app_router(app: Arc<App>) -> Router {
    let api = Router::new()
        .route("/api/state", get(state))
        .route("/api/tracks/{id}", axum::routing::patch(track_patch).delete(track_delete))
        .route("/api/tracks/{id}/play", post(track_played))
        .route("/api/plays", post(listening::plays_add))
        .route("/api/history", get(listening::history))
        .route("/api/lookback", get(listening::look_back))
        .route("/api/mixes", get(listening::mixes_get))
        .route("/api/session", get(listening::session_get).put(listening::session_put))
        .route("/api/session/take", post(listening::session_take))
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
        .route("/api/playlists/{id}/sync", post(playlist_sync))
        .route("/api/lyrics", get(lyrics_get))
        .route("/api/radio", get(radio))
        .route("/api/similar", get(similar::similar))
        .route("/api/library/scan", get(scan_report).post(scan_start))
        .route("/api/library/missing", post(scan_remove_missing))
        .route("/api/duplicates", get(duplicates))
        .route("/api/duplicates/merge", post(duplicates_merge))
        .route("/api/upload", post(upload).layer(DefaultBodyLimit::max(4 << 30)))
        .route("/", get(|| async { asset("index.html") }))
        .route("/{file}", get(|UrlPath(f): UrlPath<String>| async move { asset(&f) }))
        // JSON and the page's own files shrink about tenfold; never streams or covers (ranges, already compressed)
        .layer(tower_http::compression::CompressionLayer::new().gzip(true));

    Router::new()
        .merge(api)
        .route("/stream/{id}", get(stream))
        .route("/cover/{id}", get(cover))
        .route("/healthz", get(healthz))
        .route("/livez", get(livez))
        .layer(middleware::from_fn(guard))
        .layer(middleware::from_fn(deadline))
        .layer(middleware::from_fn(record_errors))
        // outermost: every answer gets them, refusals and time-outs included
        .layer(middleware::from_fn(security_headers))
        .with_state(app)
}

// ------------------------------------------------------------ timeouts ----
// axum::serve sets no hyper timer, so hyper's header-read timeout never fires there: a client
// could hold a connection open forever by sending headers a byte at a time. This is the same
// loop with a timer. HEADER_READ covers only the request head (and idle keep-alive), never a body.
const HEADER_READ: Duration = Duration::from_secs(30);
// Time from the request head to the response head on ordinary routes. Not the body either way:
// a long download or a slow upload body is never cut by it.
const RESPONSE_START: Duration = Duration::from_secs(120);

/// Connections open at once, at most (the gateway keeps far fewer; this only bounds a flood).
const MAX_CONNECTIONS: usize = 512;

async fn serve(listener: tokio::net::TcpListener, router: Router, stop: impl std::future::Future<Output = ()>) {
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    tokio::pin!(stop);
    loop {
        let slot = tokio::select! {
            s = slots.clone().acquire_owned() => s.expect("the semaphore is never closed"),
            _ = &mut stop => return,
        };
        let (sock, peer) = tokio::select! {
            r = listener.accept() => match r {
                Ok(x) => x,
                Err(e) => {
                    log!("accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
            _ = &mut stop => return,
        };
        let router = router.clone();
        tokio::spawn(async move {
            let _slot = slot;
            // Which address the connection came from: only a loopback peer can be "this PC" (see signed_in).
            let peer = Peer(peer.ip().is_loopback());
            let svc = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                let mut req = req.map(axum::body::Body::new);
                req.extensions_mut().insert(peer);
                router.clone().oneshot(req)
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
// Loopback Host from a loopback peer = this PC; its writes also need the token in <data>\local-token.txt
// (or MUSIC_LOCAL_TOKEN). In a pod the only loopback peer is `kubectl port-forward`: the gateway and other
// pods come from pod addresses and are never "this PC", whatever Host they send.
const OPEN: &[&str] = &["/healthz", "/livez", "/manifest.json", "/icon.svg", "/icon-192.png", "/icon-512.png", "/apple-touch-icon.png", "/favicon.ico"];

/// Who a request is from, as the guard decided. Every route behind the guard can rely on it.
#[derive(Clone, Debug)]
pub struct Who {
    pub login: String,
    pub guest: bool,
    pub local: bool,
    /// an api.spherein.space key acting for the owner (amr "api"): it may only read
    pub api: bool,
}

/// Whether the connection came from a loopback address (set per connection in serve()).
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub bool);

static LOCAL_TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// The secret local tools send (X-Music-Token) to write over loopback; made once, kept in the data folder.
fn local_token(data: &Path) -> String {
    if let Ok(s) = std::env::var("MUSIC_LOCAL_TOKEN") {
        let s = s.trim().to_string();
        if s.len() >= 32 && s.chars().all(|c| c.is_ascii_hexdigit()) { return s; }
    }
    let f = data.join("local-token.txt");
    if let Ok(s) = std::fs::read_to_string(&f) {
        let s = s.trim().to_string();
        if s.len() >= 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            owner_only(&f); // a file made before this check existed
            return s;
        }
    }
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("no system randomness");
    let s: String = b.iter().map(|x| format!("{x:02x}")).collect();
    if let Err(e) = std::fs::write(&f, &s) { log!("could not write local-token.txt: {e}"); }
    owner_only(&f);
    s
}

/// Makes a secret file readable by this account only (mode 600 / an ACL with just the owner).
fn owner_only(f: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o600)) {
            log!("could not restrict {}: {e}", f.display());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(d), Ok(u)) => format!("{d}\\{u}"),
            (_, Ok(u)) => u,
            _ => return,
        };
        let ok = std::process::Command::new("icacls").arg(f).args(["/inheritance:r", "/grant:r"]).arg(format!("{user}:F"))
            .creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
            .status().is_ok_and(|s| s.success());
        if !ok {
            log!("could not restrict {} to this account (icacls)", f.display());
        }
    }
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

/// A browser request that some other page made: Origin is present and is not the address the request was sent to,
/// or Sec-Fetch-Site is present and not same-origin / none (typed address, bookmark). Scripts send neither. Without
/// this, any web page open on this PC could read the library from 127.0.0.1 as the owner.
fn from_another_site(headers: &HeaderMap) -> bool {
    let text = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).filter(|v| !v.is_empty());
    let own = text("host").map(|h| format!("http://{}", h.to_ascii_lowercase()));
    let foreign_origin = text("origin").is_some_and(|o| own.as_deref() != Some(o));
    let foreign_site = text("sec-fetch-site").is_some_and(|s| s != "same-origin" && s != "none");
    foreign_origin || foreign_site
}

fn signed_in(headers: &HeaderMap, peer: Peer) -> Option<Who> {
    let host = host_of(headers)?;
    if loopback(&host) {
        if !peer.0 {
            // A loopback Host from another machine or pod: someone pretending to be this PC.
            return None;
        }
        // "This PC" means a direct request. Anything relayed by Cloudflare, the gateway or another
        // proxy carries one of these and is never trusted on the Host name alone.
        let relayed = ["forwarded", "x-forwarded-for", "x-forwarded-host", "x-real-ip", "cf-connecting-ip", "cf-ray", "via"]
            .iter().any(|h| headers.contains_key(*h));
        return (!relayed && !from_another_site(headers)).then(|| Who { login: "local".into(), guest: false, local: true, api: false });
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
    let api = p["amr"].as_array().is_some_and(|a| a.iter().any(|m| m.as_str() == Some("api")));
    Some(Who { login, guest, local: false, api })
}

/// A track as a guest sees it: none of the owner's listening data (plays, last played, likes); `liked` is the
/// guest links' own set.
fn guest_view(t: &mut Value, likes: &HashMap<i64, i64>) {
    let liked_at = t["id"].as_i64().and_then(|id| likes.get(&id).copied());
    t["plays"] = json!(0);
    t["last_played"] = Value::Null;
    t["liked"] = json!(liked_at.is_some());
    t["liked_at"] = json!(liked_at.unwrap_or(0));
}

fn forbidden(msg: &str) -> Response {
    (StatusCode::FORBIDDEN, [(header::CACHE_CONTROL, "no-store")], Json(json!({"error": msg}))).into_response()
}

async fn guard(mut req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let open = OPEN.contains(&path.as_str());
    let peer = req.extensions().get::<Peer>().copied().unwrap_or(Peer(false));
    let who = signed_in(req.headers(), peer);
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
            if w.api {
                return forbidden("API keys can only read");
            }
        }
    } else if who.as_ref().is_some_and(|w| w.guest) && guest_lookup(&path) && !guest_lookup_allowed() {
        // Each of these is a request to YouTube Music or LRCLIB from this PC's address: guests share a small budget.
        return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60"), (header::CACHE_CONTROL, "no-store")],
            Json(json!({"error": "too many searches from guest links; wait a minute"}))).into_response();
    } else if who.as_ref().is_some_and(|w| w.guest) && owner_reads(&path) {
        // Download history names sources and links, scans and duplicates are library upkeep, and what the owner
        // listens to is nobody else's business.
        return forbidden("guest links can listen and like songs, nothing else");
    } else if cross && (path.starts_with("/stream/") || path.starts_with("/cover/")) {
        // Another site embedding a stream (or making the server transcode one) with your sign-in.
        return forbidden("cross-site request");
    }
    if let Some(w) = who {
        req.extensions_mut().insert(w);
    }
    next.run(req).await
}

/// Reads that ask an outside service (YouTube Music, LRCLIB): guests share a budget for them.
fn guest_lookup(path: &str) -> bool {
    path == "/api/search" || path.starts_with("/api/album/") || path == "/api/radio" || path == "/api/similar" || path == "/api/lyrics"
}

/// Reads only the owner may make (guests get 403).
fn owner_reads(path: &str) -> bool {
    let under = |p: &str| path == p || path.starts_with(&format!("{p}/"));
    ["/api/jobs", "/api/library", "/api/duplicates", "/api/history", "/api/lookback", "/api/mixes", "/api/session"].into_iter().any(under)
}

/// Searches and album pages guest links may open per minute, all guests together.
const GUEST_LOOKUPS_PER_MIN: u32 = 30;
fn guest_lookup_allowed() -> bool {
    static WINDOW: Mutex<(i64, u32)> = Mutex::new((0, 0));
    let minute = db::now() / 60;
    let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if w.0 != minute {
        *w = (minute, 0);
    }
    w.1 += 1;
    w.1 <= GUEST_LOOKUPS_PER_MIN
}

/// sphere_errors::report, or a test's own: (kind, message, method, route, traceparent).
type Report = fn(&str, &str, &str, &str, &str);

/// Records every 500 in sphere_errors, under the route's template (never the path that was asked for).
async fn record_errors(req: Request, next: Next) -> Response {
    record_with(sphere_errors::report, req, next).await
}
async fn record_with(report: Report, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let route = req.extensions().get::<axum::extract::MatchedPath>().map(|m| m.as_str().to_string()).unwrap_or_default();
    let trace = req.headers().get("traceparent").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let res = next.run(req).await;
    if res.status() == StatusCode::INTERNAL_SERVER_ERROR {
        let (kind, message) = res.extensions().get::<sphere_errors::Note>().map_or(("Answered500", ""), |n| (n.kind, n.message.as_str()));
        report(kind, message, method.as_str(), &route, &trace);
    }
    res
}

async fn security_headers(req: Request, next: Next) -> Response {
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
        HeaderValue::from_static("default-src 'none'; script-src 'self'; worker-src 'self'; frame-src https://www.youtube.com; style-src 'self'; connect-src 'self'; media-src 'self' blob:; \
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
const VERSIONED: [&str; 5] = ["app.js", "core.js", "tv.js", "sphere-ui.css", "style.css"];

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
    // the player's rules without the page (queue, recovery, listening), loaded before app.js; tests/web tests it
    "core.js" => "text/javascript; charset=utf-8",
    // the shared TV / remote-control script (auth-spherein-space clients/tv.js)
    "tv.js" => "text/javascript; charset=utf-8",
    // the service worker (offline lists): not versioned, so a new build reaches every browser
    "sw.js" => "text/javascript; charset=utf-8",
    "style.css" => "text/css; charset=utf-8",
    // the shared spherein.space tokens (auth-spherein-space clients/sphere-ui.css), linked before style.css
    "sphere-ui.css" => "text/css; charset=utf-8",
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
    let mut r = err(StatusCode::INTERNAL_SERVER_ERROR, "something went wrong on the server (see the server log)");
    r.extensions_mut().insert(sphere_errors::Note { kind: "InternalError", message: e.to_string() });
    r
}
fn ok(v: Value) -> R {
    Ok(Json(v).into_response())
}

async fn healthz(State(app): State<Arc<App>>, who: Option<Extension<Who>>) -> Response {
    // The database must answer: a server that can't reach it is not healthy (it never starts empty).
    let counts = if app.ready.load(Ordering::Relaxed) {
        tokio::time::timeout(Duration::from_secs(4), app.db.counts()).await.ok().and_then(Result::ok)
    } else {
        None
    };
    let v = app.ytdlp_version.read().unwrap().clone();
    let ok = counts.is_some() && app.paths.ytdlp.exists();
    let (tracks, queued) = counts.unwrap_or((-1, -1));
    // The path is open (health checks); the details are only for this PC and signed-in visitors.
    let details = who.is_some().then(|| json!({"tracks": tracks, "queue": queued, "yt_dlp": v, "database": app.ready.load(Ordering::Relaxed)}));
    let body = healthz_body(ok, details);
    (if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

/// The cluster's liveness probe: the process answers, nothing more. /healthz (readiness) asks the database, and a
/// PostgreSQL restart must take the pod out of the Service, never restart it in a loop (that fixes nothing).
async fn livez() -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(json!({"ok": true}))).into_response()
}

/// The /healthz body: `ok` and which build runs for everyone, plus the details when given.
fn healthz_body(ok: bool, details: Option<Value>) -> Value {
    let mut body = details.unwrap_or_else(|| json!({}));
    body["ok"] = json!(ok);
    body["build"] = sphere_kit::build_info();
    body
}

/// Playlists as this visitor may see them: the link one was imported from is the owner's.
async fn playlists_for(app: &App, who: &Who) -> Result<Vec<Value>, Response> {
    let mut list = app.db.playlists().await.map_err(ise)?;
    if who.guest {
        for p in &mut list {
            p["source_url"] = Value::Null;
            p["synced_at"] = Value::Null;
        }
    }
    Ok(list)
}

#[derive(Deserialize)]
struct StateQ {
    since: Option<i64>,
}
/// The library. With `since` (the `rev` of an earlier answer): only tracks added or changed after
/// it, and the ids of tracks deleted after it (`partial`). Guests always get everything: their
/// likes live apart and don't move a track's `rev`.
async fn state(State(app): State<Arc<App>>, Extension(who): Extension<Who>, Query(q): Query<StateQ>) -> R {
    // read first: a change made while this answer is built comes again next time
    let rev = app.db.rev().await.map_err(ise)?;
    let since = q.since.filter(|s| !who.guest && *s > 0);
    let (tracks, deleted) = match since {
        Some(s) => app.db.changes_since(s).await.map_err(ise)?,
        None => (app.db.all_tracks().await.map_err(ise)?, Vec::new()),
    };
    let playlists = playlists_for(&app, &who).await?;
    let active = app.db.active_jobs().await.map_err(ise)?;
    let size = app.db.library_bytes().await.map_err(ise)?;
    // Where the files live on disk is only shown on this PC.
    let path = who.local.then(|| app.paths.library.display().to_string());
    let mut tracks = serde_json::to_value(&tracks).map_err(ise)?;
    if who.guest {
        let likes = app.db.guest_likes().await.map_err(ise)?;
        for t in tracks.as_array_mut().into_iter().flatten() {
            guest_view(t, &likes);
        }
    }
    ok(json!({"tracks": tracks, "deleted": deleted, "partial": since.is_some(), "rev": rev, "playlists": playlists,
        "active_jobs": active, "library_bytes": size, "library_path": path, "user": who.login.clone(), "guest": who.guest,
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
    app.db.track(id).await.map_err(ise)?.ok_or_else(|| err(StatusCode::NOT_FOUND, "no such track"))?;
    if who.guest {
        if let Some(l) = p.liked {
            app.db.set_guest_like(id, l).await.map_err(ise)?;
        }
        let mut v = serde_json::to_value(app.db.track(id).await.map_err(ise)?).map_err(ise)?;
        guest_view(&mut v, &app.db.guest_likes().await.map_err(ise)?);
        return ok(v);
    }
    // The same limits as a download's fields; everything is checked before anything is written.
    let text = |v: &Option<String>| v.as_ref().map(|v| v.trim().chars().take(300).collect::<String>());
    let edit = db::TrackEdit {
        liked: p.liked,
        title: text(&p.title),
        artist: text(&p.artist),
        album: text(&p.album),
        album_artist: text(&p.album_artist),
        track_no: p.track_no,
        year: p.year,
    };
    if edit.title.as_deref().is_some_and(str::is_empty) {
        return Err(bad("title can't be empty"));
    }
    if edit.track_no.is_some_and(|n| !(0..1000).contains(&n)) {
        return Err(bad("track number must be 0-999"));
    }
    if edit.year.is_some_and(|y| !(0..10000).contains(&y)) {
        return Err(bad("year must be 0-9999"));
    }
    app.db.edit_track(id, &edit).await.map_err(ise)?;
    ok(json!(app.db.track(id).await.map_err(ise)?))
}

async fn track_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    let t = app.db.delete_track(id).await.map_err(ise)?.ok_or_else(|| err(StatusCode::NOT_FOUND, "no such track"))?;
    remove_track_files(&app, &t).await;
    ok(json!({"ok": true}))
}

/// The files of a track already gone from the index: its audio (unless another track still points
/// at the same file), its AAC copies, its cover when nothing else uses it, and album / artist
/// folders left empty (never the library root).
pub async fn remove_track_files(app: &App, t: &Track) {
    let file = PathBuf::from(&t.path);
    if !app.db.path_in_use(&t.path).await.unwrap_or(true) {
        let _ = tokio::fs::remove_file(&file).await;
    }
    remove_copies(app, t.id).await;
    if let Some(cv) = &t.cover_path {
        if !app.db.cover_in_use(cv).await.unwrap_or(true) { let _ = tokio::fs::remove_file(cv).await; }
    }
    let mut dir = file.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        if !d.starts_with(&app.paths.library) || d == app.paths.library || tokio::fs::remove_dir(&d).await.is_err() { break; }
        dir = d.parent().map(Path::to_path_buf);
    }
}

/// A page from before play events (a tab left open, the rollback build's) still counts its plays here.
async fn track_played(State(app): State<Arc<App>>, Extension(who): Extension<Who>, UrlPath(id): UrlPath<i64>) -> R {
    if who.guest {
        // The owner's play counts and recently played are not a guest's to change.
        return ok(json!({"ok": true}));
    }
    app.db.played(id).await.map_err(ise)?;
    ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    #[serde(default)]
    r#type: String,
}
async fn search(State(app): State<Arc<App>>, Query(q): Query<SearchQ>) -> R {
    let query = q.q.trim();
    if query.is_empty() { return ok(json!({"songs": [], "albums": []})); }
    if q.r#type == "albums" {
        let albums = ytm::search_albums(&app.http, query).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
        return ok(json!({"albums": albums}));
    }
    let songs = ytm::search_songs(&app.http, query).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let (lib, queued) = (app.db.library_index().await.map_err(ise)?, app.db.queued_index().await.map_err(ise)?);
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
    let (lib, queued) = (app.db.library_index().await.map_err(ise)?, app.db.queued_index().await.map_err(ise)?);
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

fn queue_full(room: i64) -> Response {
    err(StatusCode::TOO_MANY_REQUESTS,
        format!("the download queue holds {} songs at most and has room for {}; wait for it to empty", db::MAX_QUEUED, room.max(0)))
}

/// Room left in the download queue, or the answer to give when there is none (or no disk space).
async fn queue_room(app: &App, wanted: usize) -> Result<i64, Response> {
    disk_ok(app).map_err(|e| err(StatusCode::INSUFFICIENT_STORAGE, e))?;
    let active = app.db.active_jobs().await.map_err(ise)?;
    let room = db::MAX_QUEUED - active;
    if (wanted as i64) > room {
        return Err(queue_full(room));
    }
    Ok(room)
}

async fn enqueue(app: &App, metas: &[Value]) -> Result<Vec<i64>, Response> {
    disk_ok(app).map_err(|e| err(StatusCode::INSUFFICIENT_STORAGE, e))?;
    let ids = app.db.add_jobs(metas).await.map_err(ise)?.map_err(queue_full)?;
    app.notify.notify_waiters();
    Ok(ids)
}

/// One song (from search: video_id + names), or any link yt-dlp understands, or a Spotify link.
async fn download_one(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    if let Some(p) = b["playlist_id"].as_i64() {
        if !app.db.playlist_exists(p).await.map_err(ise)? { return Err(bad("no such playlist")); }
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
            if let Some(id) = app.db.bump_song_job(&v).await.map_err(ise)? {
                return ok(json!({"jobs": [id]}));
            }
        }
        let ids = enqueue(&app, &[m]).await?;
        return ok(json!({"jobs": ids}));
    }
    let url = b["url"].as_str().unwrap_or("").trim().to_string();
    if url.len() > 2000 { return Err(bad("that link is too long")); }
    // Links go to yt-dlp: only the music sites this app is for, on public internet addresses.
    net::check_source(&url).map_err(bad)?;
    net::check_public(&url).await.map_err(bad)?;
    queue_room(&app, 1).await?;
    let list = if let Some((kind, id)) = spotify::parse(&url) {
        Some(spotify::fetch(&app.http, &kind, &id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?)
    } else if let Some((kind, id)) = deezer::parse(&url) {
        Some(deezer::fetch_list(&app.http, &kind, &id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?)
    } else if deezer::is_deezer(&url) {
        return Err(bad("open that Deezer link in a browser and paste the full deezer.com/track, /album or /playlist address"));
    } else {
        None
    };
    // A Spotify or Deezer list: each track is matched on YouTube Music.
    if let Some(list) = list {
        queue_room(&app, list.tracks.len()).await?;
        let mut playlist = b["playlist_id"].as_i64();
        let mut created = false;
        if playlist.is_none() && b["new_playlist"].as_bool() == Some(true) && list.kind != "track" {
            playlist = Some(app.db.create_playlist(&list.name).await.map_err(ise)?);
            created = true;
        }
        let ids = enqueue(&app, &list_metas(&list, playlist, None)).await?;
        if let (true, Some(p)) = (created, playlist) {
            // a playlist made from the link remembers it, and which songs it took, for Sync
            let keys: Vec<String> = list.tracks.iter().map(|(a, t, _)| download::song_key(a, t)).collect();
            app.db.set_playlist_source(p, &url, &keys).await.map_err(ise)?;
        }
        return ok(json!({"jobs": ids, "playlist_id": playlist, "name": list.name}));
    }
    let ids = enqueue(&app, &[json!({"kind": "url", "url": url, "playlist_id": b["playlist_id"].as_i64(), "new_playlist": b["new_playlist"].as_bool()})]).await?;
    ok(json!({"jobs": ids}))
}

/// Match jobs for a Spotify or Deezer list (each song found on YouTube Music by the worker); with
/// `only`, just the songs whose keys are in it.
fn list_metas(list: &spotify::List, playlist: Option<i64>, only: Option<&[String]>) -> Vec<Value> {
    let album = (list.kind == "album").then(|| list.name.clone());
    list.tracks.iter().enumerate().filter(|(_, (a, t, _))| only.is_none_or(|o| o.contains(&download::song_key(a, t)))).map(|(i, (artist, title, dur))| {
        let mut m = json!({"kind": "match", "artist": artist, "title": title, "duration": dur, "playlist_id": playlist});
        if let Some(a) = &album { m["album"] = json!(a); m["track_no"] = json!(i + 1); }
        m
    }).collect()
}

/// Sync a playlist with the link it was imported from: songs added there since are queued into it
/// (songs removed there stay here). Spotify and Deezer lists are compared here; a YouTube playlist
/// is read by a download job, which queues what is new.
async fn playlist_sync(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    let url = app.db.playlist_source(id).await.map_err(ise)?.ok_or_else(|| bad("this playlist wasn't imported from a link"))?;
    net::check_source(&url).map_err(bad)?;
    net::check_public(&url).await.map_err(bad)?;
    queue_room(&app, 1).await?;
    let list = if let Some((kind, lid)) = spotify::parse(&url) {
        Some(spotify::fetch(&app.http, &kind, &lid).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?)
    } else if let Some((kind, lid)) = deezer::parse(&url) {
        Some(deezer::fetch_list(&app.http, &kind, &lid).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?)
    } else {
        None
    };
    let Some(list) = list else {
        let ids = enqueue(&app, &[json!({"kind": "url", "url": url, "playlist_id": id, "sync": true})]).await?;
        return ok(json!({"jobs": ids, "checking": true}));
    };
    let keys: Vec<String> = list.tracks.iter().map(|(a, t, _)| download::song_key(a, t)).collect();
    let fresh = app.db.take_unseen(id, &keys).await.map_err(ise)?;
    if fresh.is_empty() {
        return ok(json!({"jobs": [], "name": list.name}));
    }
    match enqueue(&app, &list_metas(&list, Some(id), Some(&fresh))).await {
        Ok(ids) => ok(json!({"jobs": ids, "name": list.name})),
        Err(e) => {
            // not queued: the next sync tries them again
            app.db.forget_seen(id, &fresh).await.map_err(ise)?;
            Err(e)
        }
    }
}

async fn download_album(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let id = b["browse_id"].as_str().ok_or_else(|| bad("browse_id missing"))?;
    let a = ytm::album(&app.http, id).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let wanted = b["video_ids"].as_array().map(|v| v.len()).unwrap_or(a.tracks.len()).min(a.tracks.len());
    queue_room(&app, wanted).await?;
    let mut playlist = b["playlist_id"].as_i64();
    if playlist.is_none() && b["new_playlist"].as_bool() == Some(true) {
        playlist = Some(app.db.create_playlist(&a.title).await.map_err(ise)?);
    }
    let only: Option<Vec<String>> = b["video_ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect());
    let metas: Vec<Value> = a.tracks.iter().filter_map(|t| {
        let vid = t.video_id.clone()?;
        if let Some(o) = &only { if !o.contains(&vid) { return None; } }
        Some(json!({"kind": "song", "video_id": vid, "title": t.title, "artist": t.artist, "album": a.title, "album_artist": a.artist,
            "track_no": t.track_no, "year": a.year, "cover": a.cover, "duration": t.duration, "playlist_id": playlist}))
    }).collect();
    let ids = enqueue(&app, &metas).await?;
    ok(json!({"jobs": ids, "playlist_id": playlist}))
}

async fn jobs(State(app): State<Arc<App>>) -> R {
    ok(json!({"jobs": app.db.jobs().await.map_err(ise)?}))
}
async fn jobs_clear(State(app): State<Arc<App>>) -> R {
    app.db.clear_jobs().await.map_err(ise)?;
    ok(json!({"ok": true}))
}
async fn job_retry(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    queue_room(&app, 1).await?;
    app.db.retry_job(id).await.map_err(ise)?;
    app.notify.notify_waiters();
    ok(json!({"ok": true}))
}
async fn job_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.delete_job(id).await.map_err(ise)?;
    ok(json!({"ok": true}))
}

async fn playlists(State(app): State<Arc<App>>, Extension(who): Extension<Who>) -> R {
    ok(json!({"playlists": playlists_for(&app, &who).await?}))
}
async fn playlist_create(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let name = b["name"].as_str().unwrap_or("").trim();
    let name = if name.is_empty() { "New playlist" } else { name };
    let id = app.db.create_playlist(&name.chars().take(120).collect::<String>()).await.map_err(ise)?;
    if let Some(ts) = b["track_ids"].as_array() {
        let ids: Vec<i64> = ts.iter().filter_map(|x| x.as_i64()).collect();
        app.db.add_to_playlist(id, &ids).await.map_err(ise)?;
    }
    ok(json!({"id": id}))
}
async fn playlist_get(State(app): State<Arc<App>>, Extension(who): Extension<Who>, UrlPath(id): UrlPath<i64>) -> R {
    let p = playlists_for(&app, &who).await?.into_iter().find(|p| p["id"] == id).ok_or_else(|| err(StatusCode::NOT_FOUND, "no such playlist"))?;
    let mut tracks = app.db.playlist_tracks(id).await.map_err(ise)?;
    if who.guest {
        let likes = app.db.guest_likes().await.map_err(ise)?;
        tracks.iter_mut().for_each(|t| guest_view(t, &likes));
    }
    ok(json!({"playlist": p, "tracks": tracks}))
}
async fn playlist_patch(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    if let Some(n) = b["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        app.db.rename_playlist(id, &n.chars().take(120).collect::<String>()).await.map_err(ise)?;
    }
    if let Some(d) = b["description"].as_str() {
        app.db.describe_playlist(id, &d.chars().take(500).collect::<String>()).await.map_err(ise)?;
    }
    ok(json!({"ok": true}))
}
async fn playlist_delete(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>) -> R {
    app.db.delete_playlist(id).await.map_err(ise)?;
    ok(json!({"ok": true}))
}
async fn playlist_add(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    let ids: Vec<i64> = b["track_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
    if !app.db.playlist_exists(id).await.map_err(ise)? { return Err(err(StatusCode::NOT_FOUND, "no such playlist")); }
    let n = app.db.add_to_playlist(id, &ids).await.map_err(ise)?;
    ok(json!({"added": n}))
}
async fn playlist_remove(State(app): State<Arc<App>>, UrlPath((id, entry)): UrlPath<(i64, i64)>) -> R {
    app.db.remove_entry(id, entry).await.map_err(ise)?;
    ok(json!({"ok": true}))
}
/// Moves one entry before another (or to the end when `before` is null).
async fn playlist_move(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Json(b): Json<Value>) -> R {
    let entry = b["entry"].as_i64().ok_or_else(|| bad("entry missing"))?;
    if !app.db.move_entry(id, entry, b["before"].as_i64()).await.map_err(ise)? {
        return Err(bad("not in this playlist"));
    }
    ok(json!({"ok": true}))
}

// ---------------------------------------------------------------- lyrics ----
#[derive(Deserialize)]
struct LyricsQ {
    #[serde(default)]
    artist: String,
    title: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    duration: f64,
}
/// Lyrics for a song by its names (so songs still playing from YouTube have them too): time-synced
/// LRC text when LRCLIB has it, plain text otherwise. Cached, misses included.
async fn lyrics_get(State(app): State<Arc<App>>, Query(q): Query<LyricsQ>) -> R {
    let clip = |s: &str| s.trim().chars().take(300).collect::<String>();
    let (artist, title, album) = (clip(&q.artist), clip(&q.title), clip(&q.album));
    if title.is_empty() {
        return Err(bad("title missing"));
    }
    let duration = if q.duration.is_finite() && q.duration > 0.0 { q.duration.min(86400.0) } else { 0.0 };
    let key = lyrics::key(&artist, &title, duration);
    let cached = app.db.lyrics(&key).await.map_err(ise)?.filter(|l| lyrics::fresh(l, db::now()));
    let l = match cached {
        Some(l) => l,
        None => {
            let l = lyrics::fetch(&app.http, &artist, &title, &album, duration).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
            app.db.put_lyrics(&key, &l).await.map_err(ise)?;
            l
        }
    };
    let mut res = Json(json!({"found": l.found, "synced": l.synced, "plain": l.plain, "instrumental": l.instrumental})).into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    Ok(res)
}

// ----------------------------------------------------------------- radio ----
#[derive(Deserialize)]
struct RadioQ {
    video_id: Option<String>,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    duration: f64,
}
/// Songs like this one (YouTube Music's radio for it). A song from YouTube gives its video id; any
/// other (an upload, a file) is first found on YouTube Music by its names.
async fn radio(State(app): State<Arc<App>>, Query(q): Query<RadioQ>) -> R {
    let vid = match q.video_id.filter(|v| ytm::valid_id(v)) {
        Some(v) => v,
        None => {
            let title: String = q.title.trim().chars().take(300).collect();
            if title.is_empty() {
                return Err(bad("video_id or title missing"));
            }
            let artist: String = q.artist.trim().chars().take(300).collect();
            ytm::best_match(&app.http, &artist, &title, q.duration).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?
                .ok_or_else(|| err(StatusCode::NOT_FOUND, "couldn't find this song on YouTube Music"))?
                .video_id
        }
    };
    let songs = ytm::radio(&app.http, &vid).await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    let (lib, queued) = (app.db.library_index().await.map_err(ise)?, app.db.queued_index().await.map_err(ise)?);
    let songs: Vec<Value> = songs.into_iter().map(|s| {
        let mut v = json!(s);
        v["track_id"] = json!(lib.get(&format!("yt:{}", s.video_id)));
        v["queued"] = json!(queued.contains_key(&s.video_id));
        v
    }).collect();
    ok(json!({"video_id": vid, "songs": songs}))
}

// ---------------------------------------------------------------- rescan ----
async fn scan_report(State(app): State<Arc<App>>) -> R {
    let r = app.scan.lock().unwrap_or_else(|e| e.into_inner()).clone();
    ok(json!(r))
}
async fn scan_start(State(app): State<Arc<App>>) -> R {
    if !scan::start(&app) {
        return Err(err(StatusCode::CONFLICT, "a scan is already running"));
    }
    Ok((StatusCode::ACCEPTED, Json(json!({"ok": true}))).into_response())
}
/// Removes tracks a scan found without a file (the owner confirmed them); a file that is back is kept.
async fn scan_remove_missing(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let ids: Vec<i64> = b["ids"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    if ids.is_empty() || ids.len() > 10_000 {
        return Err(bad("ids: between 1 and 10000 track ids"));
    }
    let (removed, kept) = scan::remove_missing(&app, &ids).await.map_err(ise)?;
    ok(json!({"removed": removed, "kept": kept}))
}

// ------------------------------------------------------------ duplicates ----
async fn duplicates(State(app): State<Arc<App>>) -> R {
    let tracks = app.db.all_tracks().await.map_err(ise)?;
    let groups: Vec<Value> = dupes::groups(&tracks).into_iter().map(|g| json!(g)).collect();
    ok(json!({"groups": groups}))
}
/// Keeps one copy of a song and folds the others into it (playlists, plays, likes), then deletes them.
async fn duplicates_merge(State(app): State<Arc<App>>, Json(b): Json<Value>) -> R {
    let keep = b["keep"].as_i64().ok_or_else(|| bad("keep missing"))?;
    let remove: Vec<i64> = b["remove"].as_array().map(|a| a.iter().filter_map(Value::as_i64).filter(|r| *r != keep).collect()).unwrap_or_default();
    if remove.is_empty() || remove.len() > 50 {
        return Err(bad("remove: between 1 and 50 other track ids"));
    }
    let gone = app.db.merge_tracks(keep, &remove).await.map_err(ise)?;
    if gone.is_empty() && app.db.track(keep).await.map_err(ise)?.is_none() {
        return Err(err(StatusCode::NOT_FOUND, "no such track"));
    }
    for t in &gone {
        remove_track_files(&app, t).await;
    }
    ok(json!({"removed": gone.iter().map(|t| t.id).collect::<Vec<_>>()}))
}

// --------------------------------------------------------------- uploads ----
// Local files (FLAC, ALAC, WAV, MP3...) are kept byte-for-byte; only indexed.
const MAX_FILE: u64 = 2 << 30;
/// An upload whose body stalls this long is dropped (the gateway has its own limit too).
const BODY_IDLE: Duration = Duration::from_secs(120);
async fn upload(State(app): State<Arc<App>>, mut mp: Multipart) -> R {
    let mut added = Vec::new();
    let mut errors = Vec::new();
    let full = |e: String| err(StatusCode::INSUFFICIENT_STORAGE, e);
    let idle = || err(StatusCode::REQUEST_TIMEOUT, "the upload stalled");
    disk_ok(&app).map_err(full)?;
    while let Some(mut field) = tokio::time::timeout(BODY_IDLE, mp.next_field()).await.map_err(|_| idle())?.map_err(|e| bad(e.to_string()))? {
        let name = field.file_name().unwrap_or("upload").to_string();
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if !download::AUDIO_EXT.contains(&ext.as_str()) {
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
        let mut too_big = false;
        while let Some(chunk) = tokio::time::timeout(BODY_IDLE, field.chunk()).await.map_err(|_| idle())?.map_err(|e| bad(e.to_string()))? {
            size += chunk.len() as u64;
            if size > MAX_FILE {
                // read past the rest of this file without keeping it; the others still count
                too_big = true;
                continue;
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
        if too_big {
            errors.push(format!("{name}: larger than 2 GB"));
            continue;
        }
        let sid = format!("sha256:{}", hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>());
        let r = store_upload(&app, &tmp, &name, &ext, &sid).await;
        drop(dir);
        match r {
            Ok(id) => added.push(id),
            Err(e) => errors.push(scrub(&app, &format!("{name}: {e}"))),
        }
    }
    ok(json!({"added": added, "errors": errors}))
}

async fn store_upload(app: &App, tmp: &Path, name: &str, ext: &str, sid: &str) -> Result<i64, String> {
    if let Some(t) = app.db.track_by_source(sid).await.map_err(|e| e.to_string())? {
        return Ok(t.id);
    }
    let p = download::ffprobe(app, tmp).await?;
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("Track").to_string();
    let download::Names { title, artist, album, album_artist, track_no, year } = download::names_from_tags(&p, &stem);
    let folder = download::album_dir(&app.paths.library, &album_artist, &album);
    tokio::fs::create_dir_all(&folder).await.map_err(|e| e.to_string())?;
    let file_stem = match track_no.filter(|_| !album.is_empty()) {
        Some(n) => format!("{n:02} {}", download::safe(&title, "Track")),
        None => download::safe(&stem, "Track"),
    };
    // the name is taken before the move, so two uploads at once never share a file
    let dest = download::reserve(&folder, &file_stem, ext).await?;
    let placed = download::TempFile(dest.clone());
    download::move_file(tmp, &dest).await?;
    let cover_path = if album.is_empty() { dest.with_extension("jpg") } else { folder.join("cover.jpg") };
    let cover = if cover_path.exists() || (p.has_picture && download::encode_cover(app, &dest, &cover_path).await) {
        Some(cover_path)
    } else {
        None
    };
    let loudness = download::loudness(app, &dest).await;
    let size = tokio::fs::metadata(&dest).await.map(|m| m.len() as i64).unwrap_or(0);
    let t = db::NewTrack {
        title, artist, album, album_artist, track_no, year, duration: p.duration,
        path: dest.to_string_lossy().into_owned(), cover: cover.map(|c| c.to_string_lossy().into_owned()),
        codec: p.codec, bitrate: p.bitrate, sample_rate: p.sample_rate, size, loudness,
        source: "upload".into(), source_id: Some(sid.to_string()), source_url: None,
    };
    match app.db.insert_track(&t).await.map_err(|e| e.to_string())? {
        Some(id) => {
            placed.keep();
            Ok(id)
        }
        // the same file was uploaded twice at once: the other copy won, this one goes
        None => app.db.track_by_source(sid).await.map_err(|e| e.to_string())?.map(|t| t.id).ok_or_else(|| "the track vanished while saving".into()),
    }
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
    level: Option<u8>,
}

/// The loudness every song is brought down to (the page does the same with its volume, gainFor in app.js).
const LEVEL_LUFS: f64 = -14.0;

/// Which copy a request needs instead of the stored file: the end of its name in the cache, and the gain in dB baked
/// into it. `?fmt=aac` is for browsers that can't play the file, `?level=1` for those that ignore the page's volume.
fn copy_for(q: &StreamQ, codec: &str, loudness: Option<f64>) -> Option<(&'static str, f64)> {
    // under half a dB nobody hears, and a copy costs quality and time
    let gain = loudness.map(|l| LEVEL_LUFS - l).filter(|g| q.level == Some(1) && *g <= -0.5);
    match gain {
        Some(g) => Some(("level.m4a", g)),
        None if q.fmt.as_deref() == Some("aac") && !["aac", "mp3"].contains(&codec) => Some(("m4a", 0.0)),
        None => None,
    }
}

/// A track's copies in the cache, stale once its file changes or goes.
pub async fn remove_copies(app: &App, id: i64) {
    for end in ["m4a", "level.m4a"] {
        let _ = tokio::fs::remove_file(app.paths.cache.join(format!("{id}.{end}"))).await;
    }
}

/// The stored file as-is (HTTP ranges, so seeking works), or a 256 kbit/s AAC copy, made once and cached (copy_for).
async fn stream(State(app): State<Arc<App>>, UrlPath(id): UrlPath<i64>, Query(q): Query<StreamQ>, req: Request) -> Response {
    let t = match app.db.track(id).await {
        Ok(Some(t)) => t,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        // never "no such song": the player passes over a song that is gone, but waits for a server in trouble
        Err(e) => {
            log!("stream {id}: {e}");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let path = PathBuf::from(&t.path);
    if let Some((end, gain)) = copy_for(&q, &t.codec, t.loudness) {
        // The stored file will do when only the loudness was asked for; a browser that can't play it needs the copy.
        let needed = q.fmt.is_some();
        // Converting runs ffmpeg and fills the cache: the owner's alone (a guest gets the stored file).
        if req.extensions().get::<Who>().is_none_or(|w| w.guest) {
            return if needed { forbidden("converted streams are for the owner") } else { serve_file(&path, req).await };
        }
        let cached = app.paths.cache.join(format!("{id}.{end}"));
        if cached.exists() {
            // the cache is trimmed least recently used first, by mtime
            let c = cached.clone();
            let _ = tokio::task::spawn_blocking(move || touch(&c)).await;
            return serve_file(&cached, req).await;
        }
        // In a task of its own: a phone that hangs up meanwhile (locked, or on to another song) finds the copy next time.
        let made = tokio::spawn(make_copy(app.clone(), id, path.clone(), cached.clone(), gain)).await.unwrap_or(Err(StatusCode::INTERNAL_SERVER_ERROR));
        return match made {
            Ok(()) => serve_file(&cached, req).await,
            Err(e) if needed => e.into_response(),
            Err(_) => serve_file(&path, req).await,
        };
    }
    serve_file(&path, req).await
}

/// One conversion per song: a second request for the same song waits on its lock and then finds the cached file.
/// At most two conversions run at a time.
async fn make_copy(app: Arc<App>, id: i64, path: PathBuf, cached: PathBuf, gain: f64) -> Result<(), StatusCode> {
    static TRANSCODES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    static RUNNING: Mutex<Option<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    let lock = RUNNING.lock().unwrap().get_or_insert_with(HashMap::new).entry(cached.clone()).or_default().clone();
    let held = lock.lock().await;
    let made = async {
        if cached.exists() { return Ok(()); }
        if disk_ok(&app).is_err() { return Err(StatusCode::INSUFFICIENT_STORAGE); }
        let _slot = TRANSCODES.acquire().await.ok();
        let part = download::TempFile(app.paths.cache.join(format!("{id}.{}.part.m4a", seq())));
        let mut c = tool(&app.paths.ffmpeg);
        // The fast coder takes half the time (somebody may be waiting) and costs 0.4 dB at this bitrate.
        c.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(&path)
            .args(["-map", "0:a:0", "-af", &format!("volume={gain:.2}dB"), "-c:a", "aac", "-aac_coder", "fast", "-b:a", "256k", "-movflags", "+faststart"]).arg(&part.0);
        match download::run_capped(c, 900, 1 << 20).await {
            Ok(o) if o.status.success() => { let _ = tokio::fs::rename(&part.0, &cached).await; }
            _ => return Err(StatusCode::INTERNAL_SERVER_ERROR),
        }
        let dir = app.paths.cache.clone();
        tokio::task::spawn_blocking(move || trim_cache(&dir, CACHE_MAX));
        Ok(())
    }.await;
    drop(held);
    if let Some(m) = RUNNING.lock().unwrap().as_mut() { m.remove(&cached); }
    made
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
    let t = app.db.track(id).await;
    match t {
        Ok(Some(Track { cover_path: Some(c), .. })) => serve_file(Path::new(&c), req).await,
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
use db::Track;

// ---------------------------------------------------------------- yt-dlp ----
// YouTube changes often; yt-dlp (installed by scripts/install.ps1) self-updates once a day. Most
// failed downloads are YouTube changes the next yt-dlp handles, so after an update the copy that
// runs downloads queues the last week's failures again (each once per yt-dlp version).
async fn keep_ytdlp_current(app: Arc<App>) {
    loop {
        if !app.paths.ytdlp.exists() {
            // Not fetched from here on purpose: Defender's ML heuristic quarantined an earlier copy of
            // this server for downloading an .exe itself. scripts/install.ps1 fetches it, SHA-256 checked.
            log!("yt-dlp is missing from {}; downloads will fail until scripts/install.ps1 is run again (it fetches yt-dlp with its SHA-256 checked)",
                app.paths.ytdlp.display());
        } else {
            let before = ytdlp_version(&app).await;
            let mut c = tool(&app.paths.ytdlp);
            c.args(["--ignore-config", "-U"]);
            if let Ok(o) = download::run_capped(c, 180, 1 << 20).await {
                let out = String::from_utf8_lossy(&o.stdout);
                if let Some(l) = out.lines().rev().find(|l| !l.trim().is_empty()) { log!("yt-dlp -U: {}", l.trim()); }
            }
            let after = ytdlp_version(&app).await;
            *app.ytdlp_version.write().unwrap() = after.clone();
            if ytdlp_updated(&before, &after) {
                retry_failed(&app, &after).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
    }
}

async fn ytdlp_version(app: &App) -> String {
    let mut c = tool(&app.paths.ytdlp);
    c.args(["--ignore-config", "--version"]);
    match download::run_capped(c, 60, 4096).await {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => String::new(),
    }
}

/// Whether yt-dlp really changed (both versions known and different).
fn ytdlp_updated(before: &str, after: &str) -> bool {
    !before.is_empty() && !after.is_empty() && before != after
}

/// Queues recent failed downloads again after a yt-dlp update, on the copy that runs downloads
/// (at start the leader lock may take a moment, so it waits for it up to two minutes).
async fn retry_failed(app: &Arc<App>, version: &str) {
    for _ in 0..24 {
        if app.leader.load(Ordering::Relaxed) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    if !app.leader.load(Ordering::Relaxed) {
        return;
    }
    match app.db.retry_after_update(version).await {
        Ok(0) => {}
        Ok(n) => {
            log!("yt-dlp updated to {version}: {n} failed downloads queued again");
            app.notify.notify_waiters();
        }
        Err(e) => log!("yt-dlp updated, but failed downloads could not be queued again: {e}"),
    }
}

/// Tests that change or read the process environment take this, so they never run at the same time.
#[cfg(test)]
pub static ENV_LOCK: Mutex<()> = Mutex::new(());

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
    fn the_page_links_the_shared_tokens_before_its_own_styles_by_content_version() {
        let html = INDEX_HTML.as_str();
        let (ui, own) = (html.find("\"/sphere-ui.css?v=").expect("sphere-ui.css linked"), html.find("\"/style.css?v=").expect("style.css linked"));
        assert!(ui < own, "sphere-ui.css comes first, so style.css can override a token");
        assert!(web_file("sphere-ui.css").is_some_and(|(ty, body)| ty.starts_with("text/css") && !body.is_empty()));
    }

    /// A handler that fails is reported under its route's template, never the path or the query, and other answers are not.
    #[tokio::test]
    async fn a_500_is_reported_under_its_route_without_the_path_or_the_query() {
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn note(kind: &str, message: &str, method: &str, route: &str, trace: &str) {
            SEEN.lock().unwrap().push(format!("{kind}|{message}|{method} {route}|{trace}"));
        }
        let router = Router::new()
            .route("/api/thing/{id}", get(|| async { ise("no column x") }))
            .route("/api/bare", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
            .route("/api/fine", get(|| async { "ok" }))
            .layer(middleware::from_fn(|req: Request, next: Next| record_with(note, req, next)));
        for (path, status) in [("/api/thing/77001?q=secretword", 500), ("/api/bare", 500), ("/api/fine", 200), ("/api/none", 404)] {
            let req = axum::http::Request::get(path).header("traceparent", "tp").body(axum::body::Body::empty()).unwrap();
            assert_eq!(router.clone().oneshot(req).await.unwrap().status().as_u16(), status, "{path}");
        }
        assert_eq!(*SEEN.lock().unwrap(), ["InternalError|no column x|GET /api/thing/{id}|tp", "Answered500||GET /api/bare|tp"]);
    }

    #[test]
    fn a_v2_assertion_is_checked_against_the_key_the_pinned_host_and_the_clock() {
        let (k, other) = (pair(), pair());
        let public = k.public_key().as_ref().to_vec();
        let me = json!({"sub": "1", "login": "o", "host": HOST, "iat": 1000, "exp": 1060, "amr": ["hwk"]});
        assert_eq!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 1030.0, true).unwrap()["sub"], "1");
        assert!(sphere_auth::verify(&public, &mint(&other, me.clone()), HOST, 1030.0, true).is_none());
        // taken up to CLOCK_SLACK (30 s) past exp, refused after that
        assert!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 1061.0, true).is_some());
        assert!(sphere_auth::verify(&public, &mint(&k, me.clone()), HOST, 1091.0, true).is_none());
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
        let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
        let who = signed_in(&with(&guest), Peer(true)).expect("a valid guest is signed in");
        assert!(who.guest && !who.local);
        // the owner, by id
        let owner = mint(&k, json!({"sub": "1", "login": "o", "host": HOST, "iat": now, "exp": now + 60, "amr": ["hwk"]}));
        let who = signed_in(&with(&owner), Peer(true)).expect("the owner is signed in");
        assert!(!who.guest && !who.local && !who.api && who.login == "o");
        // an API key acting for the owner is marked, so the guard lets it read only
        let key = mint(&k, json!({"sub": "1", "login": "o", "host": HOST, "iat": now, "exp": now + 60, "amr": ["api"]}));
        assert!(signed_in(&with(&key), Peer(true)).expect("an API key is signed in").api);
        // a valid assertion for any other account is nobody, owner or guest
        let stranger = mint(&k, json!({"sub": "2", "login": "o", "host": HOST, "iat": now, "exp": now + 60, "amr": ["hwk"]}));
        assert!(signed_in(&with(&stranger), Peer(true)).is_none());
        let stranger_guest = mint(&k, json!({"sub": "2", "login": "guest", "host": HOST, "iat": now, "exp": now + 60, "amr": ["guest"]}));
        assert!(signed_in(&with(&stranger_guest), Peer(true)).is_none());
        // no owner ids configured: nobody, not everybody
        std::env::set_var("SPHERE_OWNER_IDS", "");
        assert!(signed_in(&with(&owner), Peer(true)).is_none());
        std::env::remove_var("SPHERE_OWNER_IDS");
        // a request claiming loopback while relayed is nobody
        let mut relayed = HeaderMap::new();
        relayed.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8860"));
        relayed.insert("x-forwarded-for", HeaderValue::from_static("1.2.3.4"));
        assert!(signed_in(&relayed, Peer(true)).is_none());
        std::env::remove_var("SPHERE_AUTH_PUBLIC_KEY_FILE");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(guest_may(&Method::POST, "/api/tracks/12/play"));
        assert!(guest_may(&Method::PATCH, "/api/tracks/12"));
        for (m, p) in [(Method::DELETE, "/api/tracks/12"), (Method::POST, "/api/upload"), (Method::POST, "/api/download"),
            (Method::POST, "/api/download/album"), (Method::POST, "/api/jobs/clear"), (Method::POST, "/api/jobs/3/retry"),
            (Method::DELETE, "/api/jobs/3"), (Method::POST, "/api/playlists"), (Method::PATCH, "/api/playlists/1"),
            (Method::DELETE, "/api/playlists/1"), (Method::POST, "/api/playlists/1/tracks"), (Method::POST, "/api/playlists/1/move"),
            (Method::DELETE, "/api/playlists/1/entries/2"), (Method::POST, "/api/plays"), (Method::PUT, "/api/session"), (Method::POST, "/api/session/take"), (Method::POST, "/api/tracks/x/play"), (Method::POST, "/api/tracks/1/play/x")] {
            assert!(!guest_may(&m, p), "{m} {p}");
        }
    }

    #[test]
    fn loopback_requests_from_other_sites_are_nobody() {
        let req = |pairs: &[(&'static str, &'static str)]| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_static("127.0.0.1:8860"));
            for (k, v) in pairs {
                h.insert(*k, HeaderValue::from_static(v));
            }
            signed_in(&h, Peer(true))
        };
        assert!(req(&[]).is_some_and(|w| w.local), "a script on this PC");
        assert!(req(&[("origin", "http://127.0.0.1:8860"), ("sec-fetch-site", "same-origin")]).is_some(), "the page itself");
        assert!(req(&[("sec-fetch-site", "none")]).is_some(), "a typed address");
        assert!(req(&[("origin", "https://evil.example")]).is_none());
        assert!(req(&[("origin", "http://127.0.0.1:8861")]).is_none());
        assert!(req(&[("sec-fetch-site", "cross-site")]).is_none());
        assert!(req(&[("sec-fetch-site", "same-site")]).is_none());
    }

    #[test]
    fn a_loopback_host_from_another_address_is_nobody() {
        // In a pod: the gateway or another pod sending Host: localhost is not this PC.
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("localhost:8860"));
        assert!(signed_in(&h, Peer(false)).is_none());
        assert!(signed_in(&h, Peer(true)).is_some_and(|w| w.local));
    }

    #[test]
    fn guests_see_none_of_the_owners_listening_data() {
        let mut t = json!({"id": 5, "title": "x", "plays": 9, "last_played": 100, "liked": true, "liked_at": 50});
        guest_view(&mut t, &HashMap::new());
        assert_eq!((t["plays"].clone(), t["last_played"].clone(), t["liked"].clone(), t["liked_at"].clone()), (json!(0), Value::Null, json!(false), json!(0)));
        assert_eq!(t["title"], "x");
        let mut t = json!({"id": 5, "liked": false, "liked_at": 0});
        guest_view(&mut t, &HashMap::from([(5, 77)]));
        assert_eq!((t["liked"].clone(), t["liked_at"].clone()), (json!(true), json!(77)));
    }

    #[test]
    fn healthz_names_the_build_and_keeps_details_for_signed_in_callers() {
        let open = healthz_body(true, None);
        assert_eq!(open.as_object().map(|o| o.len()), Some(2), "{open}");
        assert_eq!(open["ok"], true);
        assert!(["env", "compiled", "none"].contains(&open["build"]["source"].as_str().unwrap_or("")), "{open}");
        let full = healthz_body(false, Some(json!({"tracks": 3, "queue": 0})));
        assert_eq!((full["ok"].clone(), full["tracks"].clone()), (json!(false), json!(3)));
        assert!(full["build"].is_object());
    }

    #[tokio::test]
    async fn livez_answers_anyone_without_the_database() {
        use tower::ServiceExt;
        // The liveness probe comes from the kubelet: no sign-in, no Host the guard knows, not loopback.
        let router: Router = Router::new().route("/livez", get(livez)).layer(middleware::from_fn(guard));
        let mut req = axum::http::Request::builder().uri("/livez").body(axum::body::Body::empty()).unwrap();
        req.extensions_mut().insert(Peer(false));
        let res = router.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1024).await.unwrap()).unwrap();
        assert_eq!(body, json!({"ok": true}));
    }

    #[test]
    fn uploads_and_streams_have_no_response_deadline() {
        assert!(no_deadline("/api/upload") && no_deadline("/stream/12"));
        for p in ["/api/state", "/api/search", "/api/uploads", "/cover/1", "/", "/healthz"] {
            assert!(!no_deadline(p), "{p}");
        }
    }

    #[test]
    fn tools_never_see_the_servers_secrets() {
        let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("DATABASE_URL", "postgresql://u:secret@h/db");
        std::env::set_var("MUSIC_LOCAL_TOKEN", "00");
        let c = tool("yt-dlp");
        let envs: Vec<String> = c.as_std().get_envs().filter(|(_, v)| v.is_some()).map(|(k, _)| k.to_string_lossy().to_uppercase()).collect();
        std::env::remove_var("DATABASE_URL");
        std::env::remove_var("MUSIC_LOCAL_TOKEN");
        assert!(envs.contains(&"PATH".to_string()), "{envs:?}");
        assert!(!envs.iter().any(|k| k == "DATABASE_URL" || k == "MUSIC_LOCAL_TOKEN"), "{envs:?}");
    }

    #[test]
    fn failed_downloads_are_retried_only_after_a_real_update() {
        assert!(ytdlp_updated("2026.11.01", "2026.12.10"));
        assert!(!ytdlp_updated("2026.12.10", "2026.12.10"), "no change");
        assert!(!ytdlp_updated("", "2026.12.10"), "the first run knows no earlier version");
        assert!(!ytdlp_updated("2026.12.10", ""), "a failed --version is not an update");
    }

    #[test]
    fn upkeep_reads_are_the_owners_and_outside_lookups_share_the_guest_budget() {
        for p in ["/api/jobs", "/api/jobs/3", "/api/library/scan", "/api/duplicates", "/api/history", "/api/lookback", "/api/mixes", "/api/session"] {
            assert!(owner_reads(p), "{p}");
        }
        for p in ["/api/jobsx", "/api/state", "/api/lyrics", "/api/libraryx"] {
            assert!(!owner_reads(p), "{p}");
        }
        for p in ["/api/search", "/api/album/MPRE", "/api/radio", "/api/similar", "/api/lyrics"] {
            assert!(guest_lookup(p), "{p}");
        }
        assert!(!guest_lookup("/api/state"));
    }

    #[test]
    fn guest_lookups_share_a_budget() {
        let allowed = (0..GUEST_LOOKUPS_PER_MIN * 3).filter(|_| guest_lookup_allowed()).count() as u32;
        // a minute boundary can fall inside the loop, so up to twice the budget, never all of them
        assert!((GUEST_LOOKUPS_PER_MIN..=GUEST_LOOKUPS_PER_MIN * 2).contains(&allowed), "{allowed}");
    }

    #[test]
    fn local_paths_are_scrubbed_from_errors() {
        assert_eq!(replace_ignore_case("ERROR: c:\\users\\Bob\\x.opus: bad", "C:\\Users\\bob", "~"), "ERROR: ~\\x.opus: bad");
        assert_eq!(replace_ignore_case("a C:/D/x C:/d/y", "c:/d", "<data>"), "a <data>/x <data>/y");
    }

    #[test]
    fn only_loud_songs_or_unplayable_files_need_a_copy() {
        let q = |fmt: Option<&str>, level| StreamQ { fmt: fmt.map(Into::into), level };
        assert_eq!(copy_for(&q(None, None), "opus", Some(-8.0)), None);
        assert_eq!(copy_for(&q(Some("aac"), None), "opus", Some(-8.0)), Some(("m4a", 0.0)));
        assert_eq!(copy_for(&q(Some("aac"), None), "mp3", Some(-8.0)), None);
        assert_eq!(copy_for(&q(None, Some(1)), "mp3", Some(-8.0)), Some(("level.m4a", -6.0)));
        assert_eq!(copy_for(&q(Some("aac"), Some(1)), "opus", Some(-8.0)), Some(("level.m4a", -6.0)));
        // quiet songs are never turned up, and one not measured yet stays as it is
        for l in [Some(-20.0), Some(-13.8), None] {
            assert_eq!(copy_for(&q(None, Some(1)), "opus", l), None);
            assert_eq!(copy_for(&q(Some("aac"), Some(1)), "opus", l), Some(("m4a", 0.0)));
        }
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

    /// The library upkeep routes against the test database and a throwaway library folder, through
    /// the real router as this PC (no port, no leader lock, no downloads): a rescan indexes new
    /// files, /api/state?since sends only the changes, duplicates merge, a vanished file is removed
    /// once confirmed. Needs MUSIC_TEST_DATABASE_URL and ffmpeg/ffprobe on PATH.
    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // ENV_LOCK is held on purpose while the tools run
    async fn rescan_incremental_state_and_duplicates_end_to_end() {
        let Some((database, _held)) = db::tests::test_db().await else { return };
        // the tools start with this process's environment: not while another test changes it
        let _env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let lib = database.lib().to_path_buf();
        let data = std::env::temp_dir().join(format!("sphere-music-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&lib);
        let _ = std::fs::remove_dir_all(&data);
        for d in [lib.join("Band").join("Album"), lib.join("Other"), data.join("cache"), data.join("tmp")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let paths = Paths { data: data.clone(), library: lib.clone(), tmp: data.join("tmp"), cache: data.join("cache"),
            ytdlp: data.join("yt-dlp"), ffmpeg: real_tool("ffmpeg"), ffprobe: real_tool("ffprobe"), js_runtime: None };
        // three short FLAC files, two of them the same song
        for (file, title, freq) in [("Band/Album/01 Song.flac", "Song", 440), ("Band/Album/Song (2).flac", "Song", 450), ("Other/Tune.flac", "Tune", 500)] {
            let mut c = tool(&paths.ffmpeg);
            c.args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", &format!("sine=frequency={freq}:duration=3"), "-c:a", "flac",
                "-metadata", &format!("title={title}"), "-metadata", "artist=Band", "-metadata", "album=Album"]).arg(lib.join(file));
            assert!(download::run_capped(c, 60, 1 << 20).await.unwrap().status.success(), "ffmpeg made {file}");
            // older than the scan's "recently changed" window
            let f = std::fs::File::options().write(true).open(lib.join(file)).unwrap();
            f.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600)).unwrap();
        }
        let app = Arc::new(App { db: database, ready: AtomicBool::new(true), http: reqwest::Client::new(), paths, notify: tokio::sync::Notify::new(),
            ytdlp_version: RwLock::new(String::new()), proxy_port: 0, leader: AtomicBool::new(false),
            stop: tokio::sync::watch::channel(false).0, workers: Mutex::new(Vec::new()), scan: Mutex::new(scan::Report::default()) });
        let _ = LOCAL_TOKEN.set("ab".repeat(32));
        let token = LOCAL_TOKEN.get().unwrap().clone();
        let router = app_router(app.clone());
        let call = |method: Method, uri: String, body: Option<Value>| {
            let router = router.clone();
            let token = token.clone();
            async move {
                let mut b = axum::http::Request::builder().method(method).uri(uri).header(header::HOST, "127.0.0.1:8860")
                    .header(header::ACCEPT_ENCODING, "gzip").header("x-music-token", token);
                if body.is_some() { b = b.header(header::CONTENT_TYPE, "application/json"); }
                let mut req = b.body(axum::body::Body::from(body.map(|v| v.to_string()).unwrap_or_default())).unwrap();
                req.extensions_mut().insert(Peer(true));
                let res = router.oneshot(req).await.unwrap();
                let (status, enc) = (res.status(), res.headers().get(header::CONTENT_ENCODING).map(|v| v.to_str().unwrap().to_string()));
                let bytes = axum::body::to_bytes(res.into_body(), 64 << 20).await.unwrap();
                let text = if enc.as_deref() == Some("gzip") {
                    let mut s = String::new();
                    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut s).unwrap();
                    s
                } else { String::from_utf8_lossy(&bytes).into_owned() };
                (status, enc, serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text)))
            }
        };
        let scan_to_end = || async {
            let (s, _, _) = call(Method::POST, "/api/library/scan".into(), Some(json!({}))).await;
            assert_eq!(s, StatusCode::ACCEPTED);
            for _ in 0..600 {
                if !app.scan.lock().unwrap().running { break; }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            app.scan.lock().unwrap().clone()
        };

        let (s, enc, st) = call(Method::GET, "/api/state".into(), None).await;
        assert_eq!((s, enc.as_deref()), (StatusCode::OK, Some("gzip")), "JSON is compressed");
        assert_eq!(st["tracks"].as_array().unwrap().len(), 0);
        let rev0 = st["rev"].as_i64().unwrap();

        let r = scan_to_end().await;
        assert_eq!((r.files, r.added, r.errors.len()), (3, 3, 0), "{:?}", r.errors);
        let (_, _, st) = call(Method::GET, format!("/api/state?since={rev0}"), None).await;
        // a database that never had a track answers rev 0, and since=0 is a full load
        assert_eq!(st["partial"], json!(rev0 > 0));
        assert_eq!(st["tracks"].as_array().unwrap().len(), 3);
        let rev1 = st["rev"].as_i64().unwrap();
        assert_eq!(scan_to_end().await.added, 0, "a second scan finds nothing new");

        let (_, _, d) = call(Method::GET, "/api/duplicates".into(), None).await;
        let group = d["groups"].as_array().unwrap();
        assert_eq!(group.len(), 1, "{d}");
        let ids: Vec<i64> = group[0].as_array().unwrap().iter().map(|t| t["id"].as_i64().unwrap()).collect();
        let lose = app.db.track(ids[1]).await.unwrap().unwrap();
        let (s, _, m) = call(Method::POST, "/api/duplicates/merge".into(), Some(json!({"keep": ids[0], "remove": [ids[1]]}))).await;
        assert_eq!((s, m["removed"].clone()), (StatusCode::OK, json!([ids[1]])));
        assert!(!Path::new(&lose.path).exists(), "the removed copy's file is deleted");
        assert!(Path::new(&app.db.track(ids[0]).await.unwrap().unwrap().path).exists(), "the kept one's stays");
        let (_, _, st) = call(Method::GET, format!("/api/state?since={rev1}"), None).await;
        assert!(st["deleted"].as_array().unwrap().contains(&json!(ids[1])), "{st}");

        // a file deleted outside the page: listed, removed only when confirmed
        let tune = app.db.all_tracks().await.unwrap().into_iter().find(|t| t.title == "Tune").unwrap();
        std::fs::remove_file(&tune.path).unwrap();
        let r = scan_to_end().await;
        assert_eq!(r.missing.iter().map(|m| m.id).collect::<Vec<_>>(), vec![tune.id]);
        assert!(app.db.track(tune.id).await.unwrap().is_some(), "nothing is removed by the scan itself");
        let (_, _, x) = call(Method::POST, "/api/library/missing".into(), Some(json!({"ids": [tune.id, ids[0]]}))).await;
        assert_eq!((x["removed"].clone(), x["kept"].clone()), (json!([tune.id]), json!([ids[0]])), "a track whose file is there is kept");

        // streams are never compressed (ranges); the service worker is served as a script
        let (s, enc, _) = call(Method::GET, format!("/stream/{}", ids[0]), None).await;
        assert_eq!((s, enc), (StatusCode::OK, None));

        // a browser that ignores the page's volume gets a loud song's copy, turned down by what it is over -14 LUFS
        let tone = lib.join("Loud.wav");
        let mut c = tool(&app.paths.ffmpeg);
        c.args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=997:duration=5", "-af", "volume=14dB"]).arg(&tone);
        assert!(download::run_capped(c, 60, 1 << 20).await.unwrap().status.success());
        let was = download::loudness(&app, &tone).await.unwrap();
        assert!(was > -13.0, "the test's song is a loud one ({was})");
        let loud = app.db.insert_track(&db::NewTrack {
            title: "Loud".into(), artist: "Band".into(), album: String::new(), album_artist: String::new(), track_no: None, year: None, duration: 5.0,
            path: tone.to_string_lossy().into_owned(), cover: None, codec: "pcm_s16le".into(), bitrate: None, sample_rate: Some(44100),
            size: std::fs::metadata(&tone).unwrap().len() as i64, loudness: Some(was), source: "file".into(), source_id: None, source_url: None,
        }).await.unwrap().unwrap();
        let copy = app.paths.cache.join(format!("{loud}.level.m4a"));
        // a phone that hangs up while its copy is made finds it there the next time
        let gone = tokio::time::timeout(Duration::from_millis(20), call(Method::GET, format!("/stream/{loud}?level=1"), None)).await;
        assert!(gone.is_err() && !copy.exists(), "hung up before the copy was there");
        for _ in 0..200 {
            if copy.exists() { break; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(copy.exists(), "the copy is finished without the one who asked");
        let (s, _, _) = call(Method::GET, format!("/stream/{loud}?level=1"), None).await;
        assert_eq!(s, StatusCode::OK);
        let now = download::loudness(&app, &copy).await.unwrap();
        assert!((now + 14.0).abs() < 0.7, "levelled to {now} LUFS");
        let _ = call(Method::DELETE, format!("/api/tracks/{loud}"), None).await;
        assert!(!copy.exists(), "the copy goes with the song");

        let (s, _, sw) = call(Method::GET, "/sw.js".into(), None).await;
        assert!(s == StatusCode::OK && sw.as_str().unwrap().contains("music-offline"));

        let _ = std::fs::remove_dir_all(&lib);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Not a check: the real router on a loopback port with a library of made-up songs, for the browser runs
    /// (tests/browser/run.mjs starts it and kills it). Test database only; no leader lock, no downloads.
    #[tokio::test]
    #[ignore = "started by tests/browser/run.mjs"]
    async fn serve_for_the_browser_runs() {
        let (database, _held) = db::tests::test_db().await.expect("MUSIC_TEST_DATABASE_URL");
        let port: u16 = std::env::var("MUSIC_BROWSER_PORT").unwrap().parse().unwrap();
        let data = PathBuf::from(std::env::var("MUSIC_BROWSER_DATA").unwrap());
        for d in ["cache", "tmp"] {
            std::fs::create_dir_all(data.join(d)).unwrap();
        }
        let lib = database.lib().join("browser");
        std::fs::create_dir_all(&lib).unwrap();
        let paths = Paths { data: data.clone(), library: lib.clone(), tmp: data.join("tmp"), cache: data.join("cache"),
            ytdlp: data.join("yt-dlp"), ffmpeg: real_tool("ffmpeg"), ffprobe: real_tool("ffprobe"), js_runtime: None };
        // Uncompressed and long, so the browser never holds a whole song; the last two are short enough to end.
        for (n, secs) in [120u32, 120, 120, 120, 120, 120, 5, 5].into_iter().enumerate() {
            let file = lib.join(format!("{n}.wav"));
            let mut c = tool(&paths.ffmpeg);
            c.args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", &format!("sine=frequency={}:duration={secs}", 200 + n * 40),
                "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"]).arg(&file);
            assert!(download::run_capped(c, 60, 1 << 20).await.unwrap().status.success());
            database.insert_track(&db::NewTrack {
                title: format!("Song {}", n + 1), artist: if n % 2 == 0 { "Even" } else { "Odd" }.into(), album: "Tones".into(),
                album_artist: "Various".into(), track_no: Some(n as i64 + 1), year: Some(2020), duration: secs as f64,
                path: file.to_string_lossy().into_owned(), cover: None, codec: "pcm_s16le".into(), bitrate: Some(1_536_000),
                sample_rate: Some(48000), size: std::fs::metadata(&file).unwrap().len() as i64, loudness: Some(-8.0),
                source: "file".into(), source_id: Some(format!("file:{n}")), source_url: None,
            }).await.unwrap();
        }
        // nothing here asks YouTube Music: every request ends at a port where nobody listens
        let http = reqwest::Client::builder().proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap()).build().unwrap();
        let app = Arc::new(App { db: database, ready: AtomicBool::new(true), http, paths, notify: tokio::sync::Notify::new(),
            ytdlp_version: RwLock::new(String::new()), proxy_port: 0, leader: AtomicBool::new(false),
            stop: tokio::sync::watch::channel(false).0, workers: Mutex::new(Vec::new()), scan: Mutex::new(scan::Report::default()) });
        let _ = LOCAL_TOKEN.set("ab".repeat(32));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        serve(listener, app_router(app), std::future::pending()).await;
    }
}