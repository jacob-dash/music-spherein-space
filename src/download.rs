// The download queue. Each job: yt-dlp fetches the best audio stream the source has (on YouTube
// that is Opus, itag 251), ffmpeg moves it into a tagged file WITHOUT re-encoding (-c copy, so the
// stored audio is bit-for-bit what the source served), the cover is saved beside it, and the
// track's loudness is measured once so playback can level it.
use crate::{db, log, App};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

pub const WORKERS: usize = 2;

/// Starts the download workers. They take jobs only while this copy holds the leader lock, and on
/// shutdown (app.stop) a job in progress is stopped (its tools are killed) and handed back to the
/// queue without counting the start.
pub fn spawn_workers(app: Arc<App>) -> Vec<tokio::task::JoinHandle<()>> {
    (0..WORKERS).map(|_| tokio::spawn(worker(app.clone()))).collect()
}

async fn worker(app: Arc<App>) {
    let mut stop = app.stop.subscribe();
    loop {
        if *app.stop.borrow() {
            return;
        }
        if !app.leader.load(std::sync::atomic::Ordering::Relaxed) {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                _ = crate::stopped(&mut stop) => return,
            }
            continue;
        }
        let job = match app.db.claim_job().await {
            Ok(j) => j,
            Err(e) => {
                log!("could not take a job: {e}");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    _ = crate::stopped(&mut stop) => return,
                }
                continue;
            }
        };
        let Some((id, meta)) = job else {
            tokio::select! {
                _ = tokio::time::timeout(Duration::from_secs(30), app.notify.notified()) => {}
                _ = crate::stopped(&mut stop) => return,
            }
            continue;
        };
        let started = Instant::now();
        let work = async {
            match crate::disk_ok(&app) {
                Ok(()) => run(&app, id, &meta).await,
                Err(e) => Err(e),
            }
        };
        let r = tokio::select! {
            r = work => r,
            _ = crate::stopped(&mut stop) => {
                // the job's future is gone, so its yt-dlp/ffmpeg were killed (kill_on_drop)
                match app.db.requeue_job(id).await {
                    Ok(()) => log!("job {id} handed back to the queue (shutting down)"),
                    Err(e) => log!("job {id}: could not hand it back ({e}); the next start puts it back"),
                }
                return;
            }
        };
        // yt-dlp's and ffmpeg's messages can name folders on this PC; the error goes to /api/jobs.
        let r = r.map_err(|e| crate::scrub(&app, &e));
        match &r {
            Ok(Outcome::Track(t)) => log!("job {id} done in {:.1}s -> track {t}", started.elapsed().as_secs_f64()),
            Ok(Outcome::Expanded(_)) => {}
            Err(e) => log!("job {id} failed: {e}"),
        }
        save_result(&app, id, &r).await;
        if matches!(r, Ok(Outcome::Expanded(_))) {
            app.notify.notify_waiters();
        }
    }
}

/// Records a job's result, retrying while the database is away: a job left "running" would hold a
/// queue place until the next start.
async fn save_result(app: &App, id: i64, r: &Result<Outcome, String>) {
    let mut wait = Duration::from_secs(1);
    for attempt in 1..=12 {
        let saved = match r {
            Ok(Outcome::Track(t)) => app.db.job_done(id, *t).await,
            Ok(Outcome::Expanded(note)) => app.db.job_expanded(id, note).await,
            Err(e) => app.db.job_failed(id, e).await,
        };
        match saved {
            Ok(()) => return,
            Err(e) if attempt == 12 => log!("job {id}: could not save its result, giving up until the next start: {e}"),
            Err(e) => {
                log!("job {id}: could not save its result ({e}); retrying in {}s", wait.as_secs());
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
            }
        }
    }
}

pub enum Outcome {
    Track(i64),
    /// a playlist page turned into jobs; the note says how many
    Expanded(String),
}

/// A temporary folder removed when this goes out of scope, on every exit path.
pub struct TempDir(pub PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A temporary file removed when this goes out of scope, unless kept.
pub struct TempFile(pub PathBuf);
impl TempFile {
    /// The file stays (it was filled and is now in use).
    pub fn keep(mut self) {
        self.0 = PathBuf::new();
    }
}
impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// Entries taken from one playlist page, at most.
pub const MAX_EXPAND: usize = 500;
/// yt-dlp -J output read into memory, at most.
const MAX_JSON: usize = 32 << 20;

/// Runs a tool with a time limit (killed when it runs out, or when the caller goes away), stdout
/// read up to `cap` bytes (more is an error), and the last 256 KiB of stderr kept.
pub async fn run_capped(mut cmd: Command, secs: u64, cap: usize) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    hide(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let (out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let work = async move {
        // Owns the pipe: past the cap it is closed, so the tool's next write fails and it stops.
        let read_out = async move {
            let mut o = Vec::new();
            out.take(cap as u64 + 1).read_to_end(&mut o).await.map(|_| o)
        };
        let (o, e) = tokio::join!(read_out, read_tail(&mut err));
        let o = o.map_err(|e| e.to_string())?;
        if o.len() > cap {
            return Err("the tool's output was too large".to_string());   // child is killed on drop
        }
        let status = child.wait().await.map_err(|e| e.to_string())?;
        Ok(std::process::Output { status, stdout: o, stderr: e })
    };
    tokio::time::timeout(Duration::from_secs(secs), work).await.map_err(|_| format!("took longer than {secs} s"))?
}

/// Reads a pipe to its end (or the first error), keeping only the last 256-512 KiB.
async fn read_tail(r: &mut (impl tokio::io::AsyncRead + Unpin)) -> Vec<u8> {
    let (mut e, mut buf) = (Vec::new(), [0u8; 8192]);
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                e.extend_from_slice(&buf[..n]);
                if e.len() > 512 << 10 {
                    e.drain(..e.len() - (256 << 10));
                }
            }
        }
    }
    e
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}
fn n(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)).or_else(|| x.as_str().and_then(|s| s.parse().ok())))
}

async fn run(app: &Arc<App>, id: i64, meta: &Value) -> Result<Outcome, String> {
    let playlist = n(meta, "playlist_id");
    let kind = s(meta, "kind").unwrap_or_default();
    let mut meta = meta.clone();

    if kind == "match" {
        let (artist, title) = (s(&meta, "artist").unwrap_or_default(), s(&meta, "title").unwrap_or_default());
        let dur = meta["duration"].as_f64().unwrap_or(0.0);
        if let Some(t) = library_match(app, &artist, &title, dur).await {
            if let Some(p) = playlist { let _ = app.db.add_to_playlist(p, &[t]).await; }
            return Ok(Outcome::Track(t));
        }
        let song = crate::ytm::best_match(&app.http, &artist, &title, dur)
            .await?
            .ok_or_else(|| format!("no match on YouTube Music for {artist} - {title}"))?;
        meta["video_id"] = json!(song.video_id);
        // Keep the original names (they come from the user's playlist); take the album and cover from the match.
        if s(&meta, "album").is_none() {
            meta["album"] = json!(song.album);
        }
        if s(&meta, "cover").is_none() {
            meta["cover"] = json!(song.cover);
        }
        let _ = app.db.set_meta(id, &meta).await;
    }

    let (url, source_id) = if let Some(v) = s(&meta, "video_id") {
        (format!("https://music.youtube.com/watch?v={v}"), Some(format!("yt:{v}")))
    } else if let Some(u) = s(&meta, "url") {
        // Checked again here: queued jobs also come from playlist pages, not only from the form.
        crate::net::check_source(&u)?;
        crate::net::check_public(&u).await?;
        let probe = ytdlp_json(app, &["--flat-playlist", "-J", "--", &u]).await?;
        if probe["_type"].as_str() == Some("playlist") {
            return expand(app, &meta, &probe, playlist).await;
        }
        let sid = match (s(&probe, "extractor_key"), s(&probe, "id")) {
            (Some(k), Some(i)) if k.starts_with("Youtube") => Some(format!("yt:{i}")),
            (Some(k), Some(i)) => Some(format!("{}:{i}", k.to_lowercase())),
            _ => None,
        };
        let page = s(&probe, "webpage_url").filter(|p| crate::net::check_source(p).is_ok()).unwrap_or(u);
        (page, sid)
    } else {
        return Err("job has nothing to download".into());
    };

    if let Some(sid) = &source_id {
        let existing = app.db.track_by_source(sid).await.map_err(|e| e.to_string())?;
        if let Some(t) = existing {
            if let Some(p) = playlist {
                let _ = app.db.add_to_playlist(p, &[t.id]).await;
            }
            return Ok(Outcome::Track(t.id));
        }
    }

    let tmp = TempDir(app.paths.tmp.join(format!("job-{id}")));
    let _ = tokio::fs::remove_dir_all(&tmp.0).await;
    tokio::fs::create_dir_all(&tmp.0).await.map_err(|e| e.to_string())?;
    let r = fetch_and_store(app, id, &url, source_id, &meta, &tmp.0).await;
    drop(tmp);
    let track = r?;
    if let Some(p) = playlist {
        let _ = app.db.add_to_playlist(p, &[track]).await;
    }
    Ok(Outcome::Track(track))
}

/// A track already in the library with the same artist and title (and length, when known).
async fn library_match(app: &App, artist: &str, title: &str, duration: f64) -> Option<i64> {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (na, nt) = (norm(artist.split(", ").next().unwrap_or(artist)), norm(title));
    let rows = app.db.track_names().await.ok()?;
    let found = rows.into_iter()
        .find(|(_, a, t, d)| norm(t) == nt && norm(a).contains(&na) && (duration <= 0.0 || (d - duration).abs() < 4.0))
        .map(|r| r.0);
    found
}

/// What identifies a song of an imported list, for Sync: names for Spotify and Deezer songs
/// (case, spacing and punctuation ignored), the video or link for a YouTube playlist's.
pub fn song_key(artist: &str, title: &str) -> String {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    format!("{}|{}", norm(artist.split(", ").next().unwrap_or(artist)), norm(title))
}
fn entry_key(m: &Value) -> String {
    match s(m, "video_id") {
        Some(v) => format!("yt:{v}"),
        None => format!("url:{}", s(m, "url").unwrap_or_default()),
    }
}

async fn expand(app: &Arc<App>, meta: &Value, probe: &Value, playlist: Option<i64>) -> Result<Outcome, String> {
    let entries = probe["entries"].as_array().cloned().unwrap_or_default();
    // Bounded by the page size cap and by the room left in the queue.
    let room = (db::MAX_QUEUED - app.db.active_jobs().await.map_err(|e| e.to_string())?).max(0) as usize;
    let limit = MAX_EXPAND.min(room);
    if limit == 0 {
        return Err(format!("the download queue is full ({} at most); try again when it has emptied", db::MAX_QUEUED));
    }
    let sync = meta["sync"].as_bool() == Some(true);
    let mut playlist = playlist;
    let mut created = false;
    if playlist.is_none() && meta["new_playlist"].as_bool() == Some(true) {
        let name = s(probe, "title").unwrap_or_else(|| "Imported".into());
        let name = name.strip_prefix("Album - ").unwrap_or(&name).to_string();
        playlist = Some(app.db.create_playlist(&name).await.map_err(|e| e.to_string())?);
        created = true;
    }
    let album = s(probe, "title").and_then(|t| t.strip_prefix("Album - ").map(String::from));
    let mut metas = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if !sync && metas.len() >= limit { break; }
        let url = s(e, "url").or_else(|| s(e, "webpage_url"));
        let Some(url) = url.filter(|u| crate::net::check_url(u).is_ok() && crate::net::check_source(u).is_ok()) else { continue };
        let mut m = json!({"kind": "url", "url": url, "title": s(e, "title"), "playlist_id": playlist});
        if e["ie_key"].as_str().map(|k| k.starts_with("Youtube")).unwrap_or(false) {
            if let Some(v) = s(e, "id").filter(|v| v.len() == 11 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
                m = json!({"kind": "song", "video_id": v, "title": s(e, "title"), "playlist_id": playlist});
                if let Some(a) = &album {
                    m["album"] = json!(a);
                    m["track_no"] = json!(i + 1);
                }
            }
        }
        metas.push(m);
    }
    // A sync queues only what the playlist has not taken from its link before.
    let mut taken: Vec<String> = Vec::new();
    if let (true, Some(p)) = (sync, playlist) {
        let keys: Vec<String> = metas.iter().map(entry_key).collect();
        taken = app.db.take_unseen(p, &keys).await.map_err(|e| e.to_string())?;
        metas.retain(|m| taken.contains(&entry_key(m)));
        if metas.len() > limit {
            // past the room in the queue: left for the next sync
            let later: Vec<String> = metas.split_off(limit).iter().map(entry_key).collect();
            taken.retain(|k| !later.contains(k));
            app.db.forget_seen(p, &later).await.map_err(|e| e.to_string())?;
        }
        if metas.is_empty() {
            return Ok(Outcome::Expanded("no new songs in the playlist".into()));
        }
    }
    // all or none, through the same room check as the API (another request may have filled the queue meanwhile)
    let count = metas.len();
    let queued = app.db.add_jobs(&metas).await.map_err(|e| e.to_string())?;
    if let Err(room) = queued {
        if let (true, Some(p)) = (sync, playlist) {
            let _ = app.db.forget_seen(p, &taken).await;
        }
        return Err(format!("the download queue had room for only {room}; try again when it has emptied"));
    }
    if let (true, Some(p), Some(u)) = (created, playlist, s(meta, "url")) {
        let keys: Vec<String> = metas.iter().map(entry_key).collect();
        app.db.set_playlist_source(p, &u, &keys).await.map_err(|e| e.to_string())?;
    }
    let left = entries.len().saturating_sub(count);
    Ok(Outcome::Expanded(if !sync && count == limit && left > 0 {
        format!("{count} tracks queued; the rest were left out (at most {limit} at a time)")
    } else if sync {
        format!("{count} new tracks queued")
    } else {
        format!("{count} tracks queued")
    }))
}

pub async fn ytdlp_json(app: &App, args: &[&str]) -> Result<Value, String> {
    let mut cmd = crate::tool(&app.paths.ytdlp);
    cmd.args(app.ytdlp_base()).args(args);
    let out = run_capped(cmd, 120, MAX_JSON).await.map_err(|e| format!("yt-dlp: {e}"))?;
    if !out.status.success() {
        return Err(last_error(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("yt-dlp output: {e}"))
}

fn last_error(stderr: &str) -> String {
    let line = stderr.lines().rev().find(|l| l.contains("ERROR")).or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()));
    line.unwrap_or("yt-dlp failed").trim().trim_start_matches("ERROR: ").chars().take(400).collect()
}

#[cfg(windows)]
pub fn hide(cmd: &mut Command) {
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
pub fn hide(_: &mut Command) {}

async fn fetch_and_store(app: &Arc<App>, id: i64, url: &str, source_id: Option<String>, meta: &Value, tmp: &Path) -> Result<i64, String> {
    // 1. download the best audio stream as-is
    let mut cmd = crate::tool(&app.paths.ytdlp);
    cmd.args(app.ytdlp_base())
        .args(["-f", "bestaudio[acodec=opus]/bestaudio[acodec=flac]/bestaudio/best", "--no-playlist", "--write-info-json",
            "--no-mtime", "--newline", "--progress", "--progress-template", "download:PROGRESS %(progress._percent_str)s",
            "--print", "after_move:FILE %(filepath)s", "--no-simulate", "--extractor-retries", "3", "--max-filesize", "2G", "-o"])
        .arg(tmp.join("src.%(ext)s"))
        .arg("--") // whatever follows is a link, never an option
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("yt-dlp: {e}"))?;
    let mut stderr = child.stderr.take().unwrap();
    // only the tail is kept, and it is read as bytes: a long or non-UTF-8 stderr can't stall the pipe
    let err_task = tokio::spawn(async move { read_tail(&mut stderr).await });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut file: Option<PathBuf> = None;
    let mut last = Instant::now();
    let work = async {
        loop {
            match lines.next_line().await {
                Ok(Some(l)) => {
                    if let Some(p) = l.strip_prefix("PROGRESS ") {
                        if let Ok(x) = p.trim().trim_end_matches('%').trim().parse::<f64>() {
                            if last.elapsed() > Duration::from_millis(700) {
                                last = Instant::now();
                                let _ = app.db.set_progress(id, (x / 100.0 * 0.85).min(0.85)).await;
                            }
                        }
                    } else if let Some(f) = l.strip_prefix("FILE ") {
                        file = Some(PathBuf::from(f.trim()));
                    }
                }
                Ok(None) => break,
                Err(_) => continue, // a line that is not UTF-8: skip it, keep reading
            }
        }
        child.wait().await
    };
    let status = match tokio::time::timeout(Duration::from_secs(20 * 60), work).await {
        Ok(s) => s.map_err(|e| e.to_string())?,
        Err(_) => {
            let _ = child.kill().await;
            return Err("download took longer than 20 minutes".into());
        }
    };
    let stderr = String::from_utf8_lossy(&err_task.await.unwrap_or_default()).into_owned();
    if !status.success() {
        return Err(last_error(&stderr));
    }
    // yt-dlp names the file it wrote; it has to be one in this job's folder.
    let src = file.filter(|f| inside(f, tmp)).ok_or("yt-dlp finished without a file")?;
    let info: Value = tokio::fs::read(tmp.join("src.info.json")).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    set_progress(app, id, 0.88).await;

    // 2. what we have
    let probe = ffprobe(app, &src).await?;
    let codec = probe.codec.clone();
    let ext = match codec.as_str() {
        "opus" => "opus",
        "vorbis" => "ogg",
        "aac" | "alac" => "m4a",
        "mp3" => "mp3",
        "flac" => "flac",
        _ => src.extension().and_then(|e| e.to_str()).unwrap_or("mka"),
    };

    // 3. names: what the caller knew (search result / album) beats what the page says
    let uploader = s(&info, "uploader").or_else(|| s(&info, "channel")).map(|u| u.trim_end_matches(" - Topic").to_string());
    let raw_title = s(meta, "title").is_none() && s(&info, "track").is_none();
    let artist = s(meta, "artist").or_else(|| s(&info, "artist")).or_else(|| s(&info, "creator")).or(uploader).unwrap_or_default();
    let mut title = s(meta, "title").or_else(|| s(&info, "track")).or_else(|| s(&info, "title")).unwrap_or_else(|| "Unknown".into());
    let mut artist = artist;
    if raw_title {
        let (a, t) = clean_video_title(&title);
        title = t;
        if let Some(a) = a { artist = a; }
    }
    let mut album = s(meta, "album").or_else(|| s(&info, "album")).unwrap_or_default();
    let album_artist = s(meta, "album_artist").or_else(|| s(&info, "album_artist")).unwrap_or_else(|| artist.split(", ").next().unwrap_or("").to_string());
    let mut track_no = n(meta, "track_no").or_else(|| n(&info, "track_number"));
    let mut year = n(meta, "year").or_else(|| if raw_title || s(&info, "track").is_none() { None } else { n(&info, "release_year") });
    let mut cover_url = s(meta, "cover").or_else(|| s(&info, "thumbnail"));

    if !artist.is_empty() && (year.is_none() || track_no.is_none() || album.is_empty() || cover_url.is_none()) {
        if let Some(d) = crate::deezer::lookup(&app.http, &artist, &title, probe.duration, &album).await {
            if album.is_empty() && !d.album.is_empty() {
                album = d.album;
                if raw_title || cover_url.as_deref().map(|u| u.contains("i.ytimg.com")).unwrap_or(true) { cover_url = d.cover.clone().or(cover_url); }
            }
            if track_no.is_none() && album_matches(&album, &d.album_title) { track_no = d.track_no; }
            if year.is_none() { year = d.year; }
            if cover_url.is_none() { cover_url = d.cover; }
        }
    }
    let src_url = s(&info, "webpage_url").unwrap_or_else(|| url.to_string());

    // 4. place it in the library: Artist/Album/NN Title.ext
    let dir = album_dir(&app.paths.library, &album_artist, &album);
    tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
    let stem = match track_no.filter(|_| !album.is_empty()) {
        Some(nr) => format!("{nr:02} {}", safe(&title, "Track")),
        None => safe(&if album.is_empty() && !artist.is_empty() { format!("{artist} - {title}") } else { title.clone() }, "Track"),
    };
    let staged = tmp.join(format!("out.{ext}"));
    let mut tags: Vec<(String, String)> = vec![("title".into(), title.clone()), ("artist".into(), artist.clone()),
        ("album".into(), album.clone()), ("album_artist".into(), album_artist.clone()), ("comment".into(), src_url.clone())];
    if let Some(t) = track_no { tags.push(("track".into(), t.to_string())); }
    if let Some(y) = year { tags.push(("date".into(), y.to_string())); }
    let mut ff = crate::tool(&app.paths.ffmpeg);
    ff.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(&src).args(["-map", "0:a:0", "-c", "copy", "-map_metadata", "-1"]);
    for (k, v) in &tags {
        if !v.is_empty() { ff.arg("-metadata").arg(format!("{k}={v}")); }
    }
    if ext == "m4a" { ff.args(["-movflags", "+faststart"]); }
    ff.arg(&staged);
    // a stream copy: even a 2 GB file takes well under this
    let out = run_capped(ff, 600, 1 << 20).await.map_err(|e| format!("ffmpeg: {e}"))?;
    if !out.status.success() {
        return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed")));
    }
    // The name is taken (an empty file made with create_new) before the move, so two jobs can
    // never pick the same one; the placeholder goes again on every failure below.
    let dest = reserve(&dir, &stem, ext).await?;
    let placed = TempFile(dest.clone());
    move_file(&staged, &dest).await?;
    set_progress(app, id, 0.93).await;

    // 5. cover: one cover.jpg per album folder, one per track for singles
    let cover_path = if album.is_empty() { dest.with_extension("jpg") } else { dir.join("cover.jpg") };
    let cover = if cover_path.exists() {
        Some(cover_path)
    } else if let Some(u) = cover_url {
        save_cover(app, &u, &cover_path, tmp).await.then_some(cover_path)
    } else {
        None
    };

    // 6. loudness (EBU R128 integrated), measured once
    let loudness = loudness(app, &dest).await;
    let size = tokio::fs::metadata(&dest).await.map(|m| m.len() as i64).unwrap_or(0);
    let single_cover = album.is_empty().then(|| dest.with_extension("jpg"));
    let t = db::NewTrack {
        title, artist, album, album_artist, track_no, year,
        duration: if probe.duration > 0.0 { probe.duration } else { info["duration"].as_f64().unwrap_or(0.0) },
        path: dest.to_string_lossy().into_owned(),
        cover: cover.map(|c| c.to_string_lossy().into_owned()),
        codec, bitrate: probe.bitrate, sample_rate: probe.sample_rate, size, loudness,
        source: s(&info, "extractor_key").unwrap_or_else(|| "upload".into()).to_lowercase(),
        source_id, source_url: Some(src_url),
    };
    let source_id = t.source_id.clone();
    // In a task of its own that owns the file guard: if this job is stopped (shutdown) while the
    // insert is in flight, the row and the file still end up together, both kept or both gone.
    let db_app = app.clone();
    let stored = tokio::spawn(async move {
        let r = db_app.db.insert_track(&t).await;
        if matches!(r, Ok(Some(_))) {
            placed.keep();
        }
        r // otherwise `placed` drops here and the copy goes
    })
    .await
    .map_err(|e| e.to_string())?;
    match stored.map_err(|e| e.to_string())? {
        Some(id) => Ok(id),
        None => {
            // Another job stored this source meanwhile: use its track; this copy (our own file,
            // never the other one's) is already gone.
            if let Some(c) = single_cover { let _ = tokio::fs::remove_file(c).await; }
            let sid = source_id.unwrap_or_default();
            app.db.track_by_source(&sid).await.map_err(|e| e.to_string())?.map(|t| t.id).ok_or_else(|| "the track vanished while saving".to_string())
        }
    }
}

/// Whether `f` is inside `dir` (both resolved: no `..` or link gets out).
fn inside(f: &Path, dir: &Path) -> bool {
    match (std::fs::canonicalize(f), std::fs::canonicalize(dir)) {
        (Ok(f), Ok(d)) => f.starts_with(d) && f.is_file(),
        _ => false,
    }
}

/// "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)" -> (Some("Rick Astley"), "Never Gonna Give You Up")
pub fn clean_video_title(title: &str) -> (Option<String>, String) {
    let mut t = title.trim().to_string();
    let junk = ["official video", "official music video", "official audio", "official lyric video", "lyric video", "lyrics",
        "official visualizer", "visualizer", "audio", "music video", "hd", "hq", "4k", "remaster", "4k remaster", "official", "video"];
    loop {
        let trimmed = t.trim_end();
        let close = match trimmed.chars().last() { Some(')') => '(', Some(']') => '[', _ => break };
        let Some(open) = trimmed.rfind(close) else { break };
        let inner = trimmed[open + 1..trimmed.len() - 1].trim().to_lowercase();
        if junk.iter().any(|j| inner == *j || (inner.starts_with("official") && inner.len() < 40) || inner.ends_with("remaster") || inner.ends_with("remastered")) {
            t = trimmed[..open].trim_end().to_string();
        } else { break; }
    }
    let mut artist = None;
    for sep in [" - ", " – ", " — "] {
        if let Some(i) = t.find(sep) {
            let (a, rest) = (t[..i].trim().to_string(), t[i + sep.len()..].trim().to_string());
            if !a.is_empty() && !rest.is_empty() {
                artist = Some(a);
                t = rest;
            }
            break;
        }
    }
    (artist, t.trim_matches('"').to_string())
}

fn album_matches(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && (a.contains(&b) || b.contains(&a))
}

async fn set_progress(app: &App, id: i64, p: f64) {
    let _ = app.db.set_progress(id, p).await;
}

pub struct Probe {
    pub codec: String,
    pub duration: f64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub tags: Value,
    pub has_picture: bool,
}

pub async fn ffprobe(app: &App, f: &Path) -> Result<Probe, String> {
    let mut c = crate::tool(&app.paths.ffprobe);
    // The file is untrusted (an upload, or whatever a link served). ffprobe may read this one
    // file and nothing over the network, and only real audio containers are accepted: playlist
    // formats (HLS, concat, SDP...) make ffmpeg open other files and addresses they name.
    c.args(["-protocol_whitelist", "file", "-v", "error", "-show_entries", "format=format_name,duration,bit_rate:format_tags:stream=codec_type,codec_name,sample_rate,bit_rate:stream_tags:stream_disposition=attached_pic", "-of", "json"])
        .arg(f);
    let out = run_capped(c, 60, 4 << 20).await.map_err(|e| format!("ffprobe: {e}"))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "ffprobe could not read the file".to_string())?;
    const CONTAINERS: &[&str] = &["flac", "mp3", "mov", "mp4", "m4a", "ogg", "wav", "w64", "aac", "aiff", "wv", "ape", "matroska", "webm",
        "mpegts", "flv", "asf", "caf", "ac3", "eac3"];
    let format = v["format"]["format_name"].as_str().unwrap_or("");
    if !format.split(',').any(|f| CONTAINERS.contains(&f)) {
        return Err(if format.is_empty() { "ffprobe could not read the file".into() } else { format!("not an audio file ({format})") });
    }
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let a = streams.iter().find(|s| s["codec_type"] == "audio").ok_or("no audio stream in the file")?;
    let has_picture = streams.iter().any(|s| s["codec_type"] == "video");
    let mut tags = serde_json::Map::new();
    for src in [&v["format"]["tags"], &a["tags"]] {
        if let Some(m) = src.as_object() {
            for (k, x) in m {
                tags.entry(k.to_lowercase()).or_insert(x.clone());
            }
        }
    }
    let num = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok());
    Ok(Probe {
        codec: a["codec_name"].as_str().unwrap_or("").to_string(),
        duration: num(&v["format"]["duration"]).unwrap_or(0.0),
        bitrate: num(&a["bit_rate"]).or_else(|| num(&v["format"]["bit_rate"])).map(|b| b as i64),
        sample_rate: num(&a["sample_rate"]).map(|b| b as i64),
        tags: Value::Object(tags),
        has_picture,
    })
}

/// File extensions taken as audio (uploads, and files a rescan finds in the library).
pub const AUDIO_EXT: &[&str] = &["flac", "mp3", "m4a", "opus", "ogg", "wav", "aac", "aiff", "aif", "wv", "ape", "webm", "mka"];

/// A file's names from its tags; the file name (`stem`) when it has no title.
pub struct Names {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_no: Option<i64>,
    pub year: Option<i64>,
}

pub fn names_from_tags(p: &Probe, stem: &str) -> Names {
    let tag = |k: &str| p.tags[k].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let artist = tag("artist").unwrap_or_default();
    Names {
        title: tag("title").unwrap_or_else(|| stem.to_string()),
        album: tag("album").unwrap_or_default(),
        album_artist: tag("album_artist").or_else(|| tag("albumartist")).unwrap_or_else(|| artist.clone()),
        track_no: tag("track").and_then(|t| t.split('/').next()?.trim().parse().ok()),
        year: tag("date").or_else(|| tag("year")).and_then(|d| d.get(..4)?.parse().ok()),
        artist,
    }
}

pub async fn loudness(app: &App, f: &Path) -> Option<f64> {
    let mut c = crate::tool(&app.paths.ffmpeg);
    c.args(["-nostdin", "-hide_banner", "-nostats", "-protocol_whitelist", "file", "-i"]).arg(f).args(["-vn", "-af", "ebur128=framelog=quiet", "-f", "null", "-"]);
    let out = run_capped(c, 300, 1 << 20).await.ok()?;
    let err = String::from_utf8_lossy(&out.stderr);
    let summary = &err[err.rfind("Summary:")?..];
    let line = summary.lines().find(|l| l.trim_start().starts_with("I:"))?;
    line.trim().trim_start_matches("I:").trim().trim_end_matches("LUFS").trim().parse().ok()
}

/// Saves a cover as a square JPEG (YouTube video thumbnails are 16:9 with bars).
pub async fn save_cover(app: &App, url: &str, dest: &Path, tmp: &Path) -> bool {
    // The URL can come from the visitor or from a page yt-dlp read: public addresses only (the
    // client also refuses private addresses on lookup and on redirects), at most 20 MB, and it
    // has to be an image before ffmpeg sees it.
    if crate::net::check_url(url).is_err() { return false; }
    let Ok(r) = app.http.get(url).timeout(Duration::from_secs(30)).send().await else { return false };
    if !r.status().is_success() { return false; }
    let Ok(bytes) = crate::net::body_capped(r, 20 << 20).await else { return false };
    let image = bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()));
    if !image { return false; }
    let raw = tmp.join("cover.src");
    if tokio::fs::write(&raw, &bytes).await.is_err() { return false; }
    encode_cover(app, &raw, dest).await
}

/// Encodes beside `dest` and renames into place, so two jobs for one album never leave a
/// half-written cover.jpg.
pub async fn encode_cover(app: &App, src: &Path, dest: &Path) -> bool {
    let part = TempFile(dest.with_extension(format!("{}.part.jpg", crate::seq())));
    let mut c = crate::tool(&app.paths.ffmpeg);
    c.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(src)
        .args(["-map", "0:v:0", "-frames:v", "1", "-vf", "crop='min(iw,ih)':'min(iw,ih)',scale='min(1200,iw)':-2:flags=lanczos", "-q:v", "2", "-update", "1"])
        .arg(&part.0);
    if !matches!(run_capped(c, 60, 1 << 20).await, Ok(o) if o.status.success()) {
        return false;
    }
    tokio::fs::rename(&part.0, dest).await.is_ok() && dest.exists()
}

/// File-system-safe name for Windows (no reserved characters or device names, no trailing dot).
pub fn safe(name: &str, fallback: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    if s.chars().count() > 90 {
        s = s.chars().take(90).collect::<String>().trim_end_matches(['.', ' ']).to_string();
    }
    if s.is_empty() || reserved(&s) {
        return fallback.to_string();
    }
    s
}

/// A Windows device name, whatever follows it: "CON", "con.txt", "CON .x", "COM¹", "CONIN$".
/// Windows drops trailing spaces from the part before the first dot when it matches these.
fn reserved(name: &str) -> bool {
    let upper = name.to_uppercase();
    let base = upper.split('.').next().unwrap_or("").trim_end_matches([' ', '.']);
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base) {
        return true;
    }
    let digit = |rest: &str| matches!(rest, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}");
    base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")).is_some_and(digit)
}

/// The longest full path a library file may have: under Windows' classic 260, so every player
/// and Explorer can open it.
const MAX_PATH: usize = 240;

/// <root>\<artist>\<album>, the two names shortened when the root is deep enough that a file
/// in there would not fit under MAX_PATH.
pub fn album_dir(root: &Path, artist: &str, album: &str) -> PathBuf {
    let (a, b) = (safe(artist, "Unknown Artist"), safe(album, "Singles"));
    let room = MAX_PATH.saturating_sub(root.to_string_lossy().chars().count() + 2 + 60);   // 60 left for the file name
    let each = (room / 2).clamp(12, 90);
    let cut = |s: &str, fb: &str| {
        let t: String = s.chars().take(each).collect::<String>().trim_end_matches(['.', ' ']).to_string();
        if t.is_empty() || reserved(&t) { fb.to_string() } else { t }
    };
    root.join(cut(&a, "Unknown Artist")).join(cut(&b, "Singles"))
}

/// `stem` shortened so a file in `dir` stays under MAX_PATH, and never a device name.
fn fit_stem(dir: &Path, stem: &str, ext: &str) -> String {
    let room = MAX_PATH.saturating_sub(dir.to_string_lossy().chars().count() + 1 + ext.len() + 1 + 6);   // 6: " (999)"
    let stem: String = stem.chars().take(room.max(8)).collect::<String>().trim_end_matches(['.', ' ']).to_string();
    if stem.is_empty() || reserved(&stem) { "Track".into() } else { stem }
}

/// The n-th candidate name: "stem.ext", then "stem (2).ext", ...
fn candidate(dir: &Path, stem: &str, ext: &str, n: usize) -> PathBuf {
    if n < 2 { dir.join(format!("{stem}.{ext}")) } else { dir.join(format!("{stem} ({n}).{ext}")) }
}

/// A free file name in `dir`, the stem shortened so the whole path stays under MAX_PATH (not taken: see `reserve`).
#[cfg(test)]
pub fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let stem = fit_stem(dir, stem, ext);
    (1..).map(|n| candidate(dir, &stem, ext, n)).find(|p| !p.exists()).unwrap()
}

/// Like `unique`, but the name is taken: an empty file is created with create_new, which only one
/// caller can win, so concurrent jobs and uploads always end up with different files.
pub async fn reserve(dir: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    let stem = fit_stem(dir, stem, ext);
    for n in 1..10_000 {
        let p = candidate(dir, &stem, ext, n);
        match tokio::fs::OpenOptions::new().write(true).create_new(true).open(&p).await {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("saving the file: {e}")),
        }
    }
    Err("no free file name in that album folder".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_are_never_file_names() {
        for n in ["CON", "con", "con.txt", "CON .x", "Con  .flac", "NUL.", "COM1", "com9.opus", "COM\u{b9}", "lpt\u{b3}.mp3", "LPT0",
            "CONIN$", "conout$.txt", "AUX . x"] {
            assert_eq!(safe(n, "Track"), "Track", "{n:?}");
        }
        for n in ["Conan", "COM10", "Console", "LPT", "Nullsleep", "COMa"] {
            assert_eq!(safe(n, "Track"), n, "{n:?}");
        }
        assert_eq!(safe("a<b>:c?.", "x"), "a_b__c_");
    }

    #[test]
    fn library_paths_stay_short() {
        let root = Path::new("C:\\Music\\Sphere Music");
        let long = "x".repeat(300);
        let dir = album_dir(root, &long, &long);
        let p = unique(&dir, &long, "opus");
        assert!(p.to_string_lossy().chars().count() <= MAX_PATH, "{} chars", p.to_string_lossy().chars().count());
        let deep = PathBuf::from(format!("C:\\{}", "d".repeat(150)));
        let p = unique(&album_dir(&deep, &long, &long), &long, "flac");
        assert!(p.to_string_lossy().chars().count() <= MAX_PATH + 6, "{} chars", p.to_string_lossy().chars().count());
    }

    #[tokio::test]
    async fn two_reservations_never_get_the_same_name() {
        let d = std::env::temp_dir().join(format!("sphere-music-reserve-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = tokio::join!(reserve(&d, "Song", "opus"), reserve(&d, "Song", "opus"));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert_ne!(a, b);
        assert!(a.exists() && b.exists());
        assert_eq!(reserve(&d, "Song", "opus").await.unwrap(), d.join("Song (3).opus"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A command line for this system's shell.
    fn shell(windows: &str, unix: &str) -> Command {
        let (sh, flag, line) = if cfg!(windows) { ("cmd", "/C", windows) } else { ("sh", "-c", unix) };
        let mut c = Command::new(sh);
        c.args([flag, line]);
        c
    }

    #[tokio::test]
    async fn a_tool_that_runs_too_long_is_stopped() {
        let _env = crate::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let c = shell("ping -n 30 127.0.0.1 >NUL", "exec sleep 30");
        let t = Instant::now();
        assert!(run_capped(c, 1, 1024).await.is_err());
        // not at once either: that would be a shell that didn't start
        assert!((Duration::from_millis(900)..Duration::from_secs(5)).contains(&t.elapsed()));
    }

    #[tokio::test]
    async fn too_much_output_is_refused() {
        let _env = crate::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let c = shell("for /L %i in (1,1,5000) do @echo 0123456789012345678901234567890123456789",
            "i=0; while [ $i -lt 5000 ]; do echo 0123456789012345678901234567890123456789; i=$((i+1)); done");
        let r = run_capped(c, 20, 1000).await;
        assert!(matches!(r, Err(e) if e.contains("too large")));
    }

    #[test]
    fn temp_dirs_are_removed_on_drop() {
        let d = std::env::temp_dir().join(format!("sphere-music-tmp-test-{}", std::process::id()));
        std::fs::create_dir_all(d.join("x")).unwrap();
        std::fs::write(d.join("x").join("f"), b"1").unwrap();
        { let _g = TempDir(d.clone()); }
        assert!(!d.exists());
    }
}

pub async fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(from, to).await.map_err(|e| format!("saving the file: {e}"))?;
    let _ = tokio::fs::remove_file(from).await;
    Ok(())
}
