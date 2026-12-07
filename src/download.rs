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

pub fn spawn_workers(app: Arc<App>) {
    for _ in 0..WORKERS {
        let app = app.clone();
        tokio::spawn(async move {
            loop {
                let job = { db::claim_job(&app.db.lock().unwrap()).ok().flatten() };
                match job {
                    Some((id, meta)) => {
                        let started = Instant::now();
                        let r = run(&app, id, &meta).await;
                        let c = app.db.lock().unwrap();
                        match r {
                            Ok(Outcome::Track(t)) => {
                                let _ = c.execute("UPDATE jobs SET status='done', progress=1, track_id=?2, finished_at=?3 WHERE id=?1",
                                    rusqlite::params![id, t, db::now()]);
                                log!("job {id} done in {:.1}s -> track {t}", started.elapsed().as_secs_f64());
                            }
                            Ok(Outcome::Expanded(n)) => {
                                let _ = c.execute("UPDATE jobs SET status='expanded', progress=1, error=?2, finished_at=?3 WHERE id=?1",
                                    rusqlite::params![id, format!("{n} tracks queued"), db::now()]);
                                app.notify.notify_waiters();
                            }
                            Err(e) => {
                                log!("job {id} failed: {e}");
                                let _ = c.execute("UPDATE jobs SET status='failed', error=?2, finished_at=?3 WHERE id=?1",
                                    rusqlite::params![id, e, db::now()]);
                            }
                        }
                    }
                    None => {
                        let _ = tokio::time::timeout(Duration::from_secs(30), app.notify.notified()).await;
                    }
                }
            }
        });
    }
}

pub enum Outcome {
    Track(i64),
    Expanded(usize),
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
        if let Some(t) = library_match(app, &artist, &title, dur) {
            if let Some(p) = playlist { let _ = db::add_to_playlist(&app.db.lock().unwrap(), p, &[t]); }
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
        let _ = app.db.lock().unwrap().execute("UPDATE jobs SET meta=?2 WHERE id=?1", rusqlite::params![id, meta.to_string()]);
    }

    let (url, source_id) = if let Some(v) = s(&meta, "video_id") {
        (format!("https://music.youtube.com/watch?v={v}"), Some(format!("yt:{v}")))
    } else if let Some(u) = s(&meta, "url") {
        // Checked again here: queued jobs also come from playlist pages, not only from the form.
        crate::net::check_public(&u).await?;
        let probe = ytdlp_json(app, &["--flat-playlist", "-J", "--", &u]).await?;
        if probe["_type"].as_str() == Some("playlist") {
            return expand(app, &meta, &probe, playlist);
        }
        let sid = match (s(&probe, "extractor_key"), s(&probe, "id")) {
            (Some(k), Some(i)) if k.starts_with("Youtube") => Some(format!("yt:{i}")),
            (Some(k), Some(i)) => Some(format!("{}:{i}", k.to_lowercase())),
            _ => None,
        };
        (s(&probe, "webpage_url").unwrap_or(u), sid)
    } else {
        return Err("job has nothing to download".into());
    };

    if let Some(sid) = &source_id {
        let existing = db::track_by_source(&app.db.lock().unwrap(), sid).map_err(|e| e.to_string())?;
        if let Some(t) = existing {
            if let Some(p) = playlist {
                let _ = db::add_to_playlist(&app.db.lock().unwrap(), p, &[t.id]);
            }
            return Ok(Outcome::Track(t.id));
        }
    }

    let tmp = app.paths.tmp.join(format!("job-{id}"));
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    tokio::fs::create_dir_all(&tmp).await.map_err(|e| e.to_string())?;
    let r = fetch_and_store(app, id, &url, source_id, &meta, &tmp).await;
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    let track = r?;
    if let Some(p) = playlist {
        let _ = db::add_to_playlist(&app.db.lock().unwrap(), p, &[track]);
    }
    Ok(Outcome::Track(track))
}

/// A track already in the library with the same artist and title (and length, when known).
fn library_match(app: &App, artist: &str, title: &str, duration: f64) -> Option<i64> {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (na, nt) = (norm(artist.split(", ").next().unwrap_or(artist)), norm(title));
    let c = app.db.lock().unwrap();
    let mut q = c.prepare("SELECT id, artist, title, duration FROM tracks").ok()?;
    let rows = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?))).ok()?;
    let found = rows.filter_map(Result::ok)
        .find(|(_, a, t, d)| norm(t) == nt && norm(a).contains(&na) && (duration <= 0.0 || (d - duration).abs() < 4.0))
        .map(|r| r.0);
    found
}

fn expand(app: &Arc<App>, meta: &Value, probe: &Value, playlist: Option<i64>) -> Result<Outcome, String> {
    let entries = probe["entries"].as_array().cloned().unwrap_or_default();
    let c = app.db.lock().unwrap();
    let mut playlist = playlist;
    if playlist.is_none() && meta["new_playlist"].as_bool() == Some(true) {
        let name = s(probe, "title").unwrap_or_else(|| "Imported".into());
        let name = name.strip_prefix("Album - ").unwrap_or(&name).to_string();
        playlist = Some(db::create_playlist(&c, &name).map_err(|e| e.to_string())?);
    }
    let album = s(probe, "title").and_then(|t| t.strip_prefix("Album - ").map(String::from));
    let mut count = 0;
    for (i, e) in entries.iter().enumerate() {
        let url = s(e, "url").or_else(|| s(e, "webpage_url"));
        let Some(url) = url.filter(|u| crate::net::check_url(u).is_ok()) else { continue };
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
        db::add_job(&c, &m).map_err(|e| e.to_string())?;
        count += 1;
    }
    Ok(Outcome::Expanded(count))
}

pub async fn ytdlp_json(app: &App, args: &[&str]) -> Result<Value, String> {
    let mut cmd = Command::new(&app.paths.ytdlp);
    cmd.args(app.ytdlp_base()).args(args).kill_on_drop(true).stdin(Stdio::null());
    hide(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(120), cmd.output())
        .await
        .map_err(|_| "yt-dlp took too long".to_string())?
        .map_err(|e| format!("yt-dlp: {e}"))?;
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
    let mut cmd = Command::new(&app.paths.ytdlp);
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
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s).await;
        s
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut file: Option<PathBuf> = None;
    let mut last = Instant::now();
    let read = async {
        while let Ok(Some(l)) = lines.next_line().await {
            if let Some(p) = l.strip_prefix("PROGRESS ") {
                if let Ok(x) = p.trim().trim_end_matches('%').trim().parse::<f64>() {
                    if last.elapsed() > Duration::from_millis(700) {
                        last = Instant::now();
                        let _ = app.db.lock().unwrap().execute("UPDATE jobs SET progress=?2 WHERE id=?1",
                            rusqlite::params![id, (x / 100.0 * 0.85).min(0.85)]);
                    }
                }
            } else if let Some(f) = l.strip_prefix("FILE ") {
                file = Some(PathBuf::from(f.trim()));
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(20 * 60), read).await.is_err() {
        let _ = child.kill().await;
        return Err("download took longer than 20 minutes".into());
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr = err_task.await.unwrap_or_default();
    if !status.success() {
        return Err(last_error(&stderr));
    }
    let src = file.filter(|f| f.exists()).ok_or("yt-dlp finished without a file")?;
    let info: Value = std::fs::read(tmp.join("src.info.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    set_progress(app, id, 0.88);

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
    let dir = app.paths.library.join(safe(&album_artist, "Unknown Artist")).join(safe(&album, "Singles"));
    tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
    let stem = match track_no.filter(|_| !album.is_empty()) {
        Some(nr) => format!("{nr:02} {}", safe(&title, "Track")),
        None => safe(&if album.is_empty() && !artist.is_empty() { format!("{artist} - {title}") } else { title.clone() }, "Track"),
    };
    let dest = unique(&dir, &stem, ext);
    let staged = tmp.join(format!("out.{ext}"));
    let mut tags: Vec<(String, String)> = vec![("title".into(), title.clone()), ("artist".into(), artist.clone()),
        ("album".into(), album.clone()), ("album_artist".into(), album_artist.clone()), ("comment".into(), src_url.clone())];
    if let Some(t) = track_no { tags.push(("track".into(), t.to_string())); }
    if let Some(y) = year { tags.push(("date".into(), y.to_string())); }
    let mut ff = Command::new(&app.paths.ffmpeg);
    ff.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(&src).args(["-map", "0:a:0", "-c", "copy", "-map_metadata", "-1"]);
    for (k, v) in &tags {
        if !v.is_empty() { ff.arg("-metadata").arg(format!("{k}={v}")); }
    }
    if ext == "m4a" { ff.args(["-movflags", "+faststart"]); }
    ff.arg(&staged).kill_on_drop(true);
    hide(&mut ff);
    let out = ff.output().await.map_err(|e| format!("ffmpeg: {e}"))?;
    if !out.status.success() {
        return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("failed")));
    }
    move_file(&staged, &dest).await?;
    set_progress(app, id, 0.93);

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
    let t = db::NewTrack {
        title, artist, album, album_artist, track_no, year,
        duration: if probe.duration > 0.0 { probe.duration } else { info["duration"].as_f64().unwrap_or(0.0) },
        path: dest.to_string_lossy().into_owned(),
        cover: cover.map(|c| c.to_string_lossy().into_owned()),
        codec, bitrate: probe.bitrate, sample_rate: probe.sample_rate, size, loudness,
        source: s(&info, "extractor_key").unwrap_or_else(|| "upload".into()).to_lowercase(),
        source_id, source_url: Some(src_url),
    };
    let r = db::insert_track(&app.db.lock().unwrap(), &t);
    match r {
        Ok(id) => Ok(id),
        Err(e) => {
            let _ = std::fs::remove_file(&dest);
            Err(e.to_string())
        }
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

fn set_progress(app: &App, id: i64, p: f64) {
    let _ = app.db.lock().unwrap().execute("UPDATE jobs SET progress=?2 WHERE id=?1", rusqlite::params![id, p]);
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
    let mut c = Command::new(&app.paths.ffprobe);
    // The file is untrusted (an upload, or whatever a link served). ffprobe may read this one
    // file and nothing over the network, and only real audio containers are accepted: playlist
    // formats (HLS, concat, SDP...) make ffmpeg open other files and addresses they name.
    c.args(["-protocol_whitelist", "file", "-v", "error", "-show_entries", "format=format_name,duration,bit_rate:format_tags:stream=codec_type,codec_name,sample_rate,bit_rate:stream_tags:stream_disposition=attached_pic", "-of", "json"])
        .arg(f)
        .kill_on_drop(true);
    hide(&mut c);
    let out = c.output().await.map_err(|e| format!("ffprobe: {e}"))?;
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

pub async fn loudness(app: &App, f: &Path) -> Option<f64> {
    let mut c = Command::new(&app.paths.ffmpeg);
    c.args(["-nostdin", "-hide_banner", "-nostats", "-protocol_whitelist", "file", "-i"]).arg(f).args(["-vn", "-af", "ebur128=framelog=quiet", "-f", "null", "-"]).kill_on_drop(true);
    hide(&mut c);
    let out = tokio::time::timeout(Duration::from_secs(120), c.output()).await.ok()?.ok()?;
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
    let Ok(mut r) = app.http.get(url).timeout(Duration::from_secs(30)).send().await else { return false };
    if !r.status().is_success() { return false; }
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        match r.chunk().await {
            Ok(Some(c)) if bytes.len() + c.len() <= 20 << 20 => bytes.extend_from_slice(&c),
            Ok(None) => break,
            _ => return false,
        }
    }
    let image = bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()));
    if !image { return false; }
    let raw = tmp.join("cover.src");
    if tokio::fs::write(&raw, &bytes).await.is_err() { return false; }
    encode_cover(app, &raw, dest).await
}

pub async fn encode_cover(app: &App, src: &Path, dest: &Path) -> bool {
    let mut c = Command::new(&app.paths.ffmpeg);
    c.args(["-nostdin", "-v", "error", "-y", "-protocol_whitelist", "file", "-i"]).arg(src)
        .args(["-map", "0:v:0", "-frames:v", "1", "-vf", "crop='min(iw,ih)':'min(iw,ih)',scale='min(1200,iw)':-2:flags=lanczos", "-q:v", "2", "-update", "1"])
        .arg(dest)
        .kill_on_drop(true);
    hide(&mut c);
    matches!(c.output().await, Ok(o) if o.status.success()) && dest.exists()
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
    let upper = s.to_uppercase();
    let base = upper.split('.').next().unwrap_or("");
    if s.is_empty() || ["CON", "PRN", "AUX", "NUL"].contains(&base)
        || ((base.starts_with("COM") || base.starts_with("LPT")) && base.len() == 4)
    {
        return fallback.to_string();
    }
    s
}

pub fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({i}).{ext}"));
        i += 1;
    }
    p
}

pub async fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if tokio::fs::rename(from, to).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(from, to).await.map_err(|e| format!("saving the file: {e}"))?;
    let _ = tokio::fs::remove_file(from).await;
    Ok(())
}
