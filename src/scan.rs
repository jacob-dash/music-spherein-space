// Library rescan: the library folder is plain files, so files can arrive, change or go without
// this server knowing (copied in by hand, edited in a tag editor, deleted in Explorer). A scan
// walks the folder and
//   - indexes audio files the index does not know (tags, cover, loudness, as an upload),
//   - re-reads files whose size changed (codec, length, loudness; names, likes and plays stay),
//   - lists tracks whose file is gone. Those are removed only when the owner confirms, and a
//     folder that looks unmounted (no audio at all, or most of the library gone) removes nothing.
// Files changed in the last few minutes are left for the next scan: a download or upload may still
// be writing them, and it indexes them itself.
use crate::{db, download, log, App};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Files changed more recently than this are skipped.
const RECENT: Duration = Duration::from_secs(15 * 60);
/// Files looked at, at most, in one scan.
const MAX_FILES: usize = 200_000;
/// Errors kept in the report, at most.
const MAX_ERRORS: usize = 50;

#[derive(Serialize, Clone, Default)]
pub struct Report {
    pub running: bool,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// audio files found
    pub files: u64,
    /// of them looked at so far
    pub checked: u64,
    pub added: u64,
    pub updated: u64,
    /// left for the next scan (changed in the last 15 minutes)
    pub recent: u64,
    pub missing: Vec<Missing>,
    pub errors: Vec<String>,
    /// why nothing may be removed (the folder looks unmounted)
    pub refused: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Missing {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// Whether a file name is one a scan indexes: an audio extension, not a partial or hidden file.
pub fn is_candidate(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = Path::new(&lower).extension().and_then(|e| e.to_str()).unwrap_or("");
    !lower.starts_with('.') && !lower.contains(".part") && download::AUDIO_EXT.contains(&ext)
}

/// A stored (relative) path as compared: Windows file names ignore case.
fn path_key(rel: &str) -> String {
    if cfg!(windows) { rel.to_lowercase() } else { rel.to_string() }
}

/// Why removing missing tracks would be a mistake, if it would: an empty folder, or most of the
/// library gone at once, is a folder that is not mounted, not songs that were deleted.
pub fn refusal(files: usize, tracks: usize, missing: usize) -> Option<String> {
    if tracks > 0 && files == 0 {
        return Some("the library folder has no audio files at all; is it mounted? Nothing was marked for removal".into());
    }
    if missing > 20 && missing * 2 > tracks {
        return Some(format!("{missing} of {tracks} files are gone at once; is the library folder mounted? Nothing was marked for removal"));
    }
    None
}

/// Every audio file under `root` (size, modified), symlinks and hidden folders not followed.
fn walk(root: &Path) -> std::io::Result<Vec<(PathBuf, u64, SystemTime)>> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    std::fs::read_dir(root)?;   // an unreadable root is an error, not an empty library
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if !name.starts_with('.') {
                    dirs.push(e.path());
                }
            } else if ft.is_file() && is_candidate(&name) {
                let Ok(m) = e.metadata() else { continue };
                out.push((e.path(), m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
                if out.len() >= MAX_FILES {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

/// Starts a scan in the background. False: one is already running.
pub fn start(app: &Arc<App>) -> bool {
    {
        let mut r = app.scan.lock().unwrap_or_else(|e| e.into_inner());
        if r.running {
            return false;
        }
        *r = Report { running: true, started_at: Some(db::now()), ..Default::default() };
    }
    let app = app.clone();
    tokio::spawn(async move {
        let result = run(&app).await;
        let mut r = app.scan.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = result {
            r.errors.push(crate::scrub(&app, &e));
        }
        r.running = false;
        r.finished_at = Some(db::now());
        log!("library scan: {} files, {} added, {} updated, {} missing, {} left for later, {} errors", r.files, r.added, r.updated,
            r.missing.len(), r.recent, r.errors.len());
    });
    true
}

fn report(app: &App, f: impl FnOnce(&mut Report)) {
    f(&mut app.scan.lock().unwrap_or_else(|e| e.into_inner()));
}

async fn run(app: &Arc<App>) -> Result<(), String> {
    let lib = app.paths.library.clone();
    let files = tokio::task::spawn_blocking(move || walk(&lib)).await.map_err(|e| e.to_string())?
        .map_err(|e| format!("reading the library folder: {e}"))?;
    let tracks = app.db.all_tracks().await.map_err(|e| e.to_string())?;
    report(app, |r| r.files = files.len() as u64);

    // Which tracks are gone, decided before anything is added.
    let missing: Vec<Missing> = tracks.iter().filter(|t| !Path::new(&t.path).exists())
        .map(|t| Missing { id: t.id, title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone() }).collect();
    let refused = refusal(files.len(), tracks.len(), missing.len());
    report(app, |r| {
        r.refused = refused.clone();
        if refused.is_none() {
            r.missing = missing;
        }
    });
    if refused.is_some() {
        return Ok(());
    }

    let known: HashMap<String, (i64, i64)> = tracks.iter().map(|t| (path_key(&db::to_rel(&app.paths.library, &t.path)), (t.id, t.size))).collect();
    let now = SystemTime::now();
    for (path, size, modified) in files {
        if *app.stop.borrow() {
            return Err("stopped: the server is shutting down".into());
        }
        let rel = db::to_rel(&app.paths.library, &path.to_string_lossy());
        let recent = now.duration_since(modified).unwrap_or_default() < RECENT;
        let outcome = match known.get(&path_key(&rel)) {
            Some((_, old)) if *old == size as i64 => Ok(None),
            _ if recent => Ok(Some("recent")),
            Some((id, _)) => reread(app, *id, &path, size).await.map(|_| Some("updated")),
            None => index_file(app, &path, &rel).await.map(|_| Some("added")),
        };
        report(app, |r| {
            r.checked += 1;
            match outcome {
                Ok(Some("added")) => r.added += 1,
                Ok(Some("updated")) => r.updated += 1,
                Ok(Some(_)) => r.recent += 1,
                Ok(None) => {}
                Err(e) if r.errors.len() < MAX_ERRORS => r.errors.push(crate::scrub(app, &format!("{rel}: {e}"))),
                Err(_) => {}
            }
        });
    }
    Ok(())
}

/// A known file whose size changed: what it is now.
async fn reread(app: &App, id: i64, path: &Path, size: u64) -> Result<(), String> {
    let p = download::ffprobe(app, path).await?;
    let loudness = download::loudness(app, path).await;
    let info = db::FileInfo { size: size as i64, duration: p.duration, codec: p.codec, bitrate: p.bitrate, sample_rate: p.sample_rate, loudness };
    app.db.update_file_info(id, &info).await.map_err(|e| e.to_string())?;
    // an AAC copy made from the old file is stale
    let _ = tokio::fs::remove_file(app.paths.cache.join(format!("{id}.m4a"))).await;
    Ok(())
}

/// A new file, indexed where it is (it is not moved or renamed): names from its tags, the
/// album's cover.jpg / folder.jpg or the file's own picture, loudness measured once.
async fn index_file(app: &App, path: &Path, rel: &str) -> Result<i64, String> {
    let p = download::ffprobe(app, path).await?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Track").to_string();
    let n = download::names_from_tags(&p, &stem);
    let dir = path.parent().unwrap_or(&app.paths.library).to_path_buf();
    let single = path.with_extension("jpg");
    let shared = ["cover.jpg", "folder.jpg"].iter().map(|f| dir.join(f)).find(|f| f.exists());
    let cover = if single.exists() {
        Some(single)
    } else if let Some(c) = shared {
        Some(c)
    } else if p.has_picture && dir != app.paths.library {
        let dest = if n.album.is_empty() { single } else { dir.join("cover.jpg") };
        download::encode_cover(app, path, &dest).await.then_some(dest)
    } else {
        None
    };
    let loudness = download::loudness(app, path).await;
    let size = tokio::fs::metadata(path).await.map(|m| m.len() as i64).unwrap_or(0);
    let sid = format!("file:{rel}");
    let t = db::NewTrack {
        title: n.title, artist: n.artist, album: n.album, album_artist: n.album_artist, track_no: n.track_no, year: n.year,
        duration: p.duration, path: path.to_string_lossy().into_owned(), cover: cover.map(|c| c.to_string_lossy().into_owned()),
        codec: p.codec, bitrate: p.bitrate, sample_rate: p.sample_rate, size, loudness,
        source: "file".into(), source_id: Some(sid.clone()), source_url: None,
    };
    match app.db.insert_track(&t).await.map_err(|e| e.to_string())? {
        Some(id) => Ok(id),
        None => app.db.track_by_source(&sid).await.map_err(|e| e.to_string())?.map(|t| t.id).ok_or_else(|| "the track vanished while saving".into()),
    }
}

/// Removes tracks the owner confirmed as gone, but only those whose file is still missing.
/// Returns (removed, kept because the file is back).
pub async fn remove_missing(app: &App, ids: &[i64]) -> Result<(Vec<i64>, Vec<i64>), String> {
    let (mut removed, mut kept) = (Vec::new(), Vec::new());
    for &id in ids {
        let Some(t) = app.db.track(id).await.map_err(|e| e.to_string())? else { continue };
        if Path::new(&t.path).exists() {
            kept.push(id);
            continue;
        }
        if let Some(t) = app.db.delete_track(id).await.map_err(|e| e.to_string())? {
            crate::remove_track_files(app, &t).await;
            removed.push(id);
        }
    }
    report(app, |r| r.missing.retain(|m| !removed.contains(&m.id)));
    Ok((removed, kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_audio_files_are_indexed() {
        for n in ["01 Song.opus", "x.FLAC", "a b.m4a", "t.mp3"] {
            assert!(is_candidate(n), "{n}");
        }
        for n in ["cover.jpg", "src.part.m4a", "1.123.part.jpg", ".hidden.flac", "notes.txt", "song.opus.tmp"] {
            assert!(!is_candidate(n), "{n}");
        }
    }

    #[test]
    fn an_unmounted_folder_removes_nothing() {
        assert!(refusal(0, 10, 10).is_some(), "no audio at all");
        assert!(refusal(5, 100, 95).is_some(), "most of the library gone at once");
        assert!(refusal(90, 100, 10).is_none(), "a few deleted songs");
        assert!(refusal(5, 30, 15).is_none(), "half of a small library is not over the line");
        assert!(refusal(0, 0, 0).is_none(), "an empty library is just empty");
    }

    #[test]
    fn the_walk_finds_audio_in_subfolders_and_skips_the_rest() {
        let d = std::env::temp_dir().join(format!("sphere-music-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("A").join("B")).unwrap();
        std::fs::create_dir_all(d.join(".trash")).unwrap();
        for f in ["A/B/01 x.opus", "A/B/cover.jpg", "A/y.flac", ".trash/z.mp3", "A/B/w.1.part.m4a"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let mut found: Vec<String> = walk(&d).unwrap().into_iter().map(|(p, _, _)| db::to_rel(&d, &p.to_string_lossy())).collect();
        found.sort();
        assert_eq!(found, ["A/B/01 x.opus", "A/y.flac"]);
        assert!(walk(&d.join("nope")).is_err(), "a folder that isn't there is an error, not an empty library");
        let _ = std::fs::remove_dir_all(&d);
    }
}
