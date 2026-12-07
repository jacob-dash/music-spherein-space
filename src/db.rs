// SQLite: the whole library index. Audio and covers live as plain files in the library folder;
// this only remembers where they are, what they are and which playlists hold them.
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;
        CREATE TABLE IF NOT EXISTS tracks(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL, artist TEXT NOT NULL DEFAULT '', album TEXT NOT NULL DEFAULT '',
            album_artist TEXT NOT NULL DEFAULT '', track_no INTEGER, year INTEGER,
            duration REAL NOT NULL DEFAULT 0,
            path TEXT NOT NULL, cover TEXT,
            codec TEXT NOT NULL DEFAULT '', bitrate INTEGER, sample_rate INTEGER, size INTEGER NOT NULL DEFAULT 0,
            loudness REAL,
            source TEXT NOT NULL DEFAULT '', source_id TEXT UNIQUE, source_url TEXT,
            liked INTEGER NOT NULL DEFAULT 0, plays INTEGER NOT NULL DEFAULT 0, last_played INTEGER,
            added_at INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS tracks_added ON tracks(added_at);
        CREATE TABLE IF NOT EXISTS playlists(
            id INTEGER PRIMARY KEY, name TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
            created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS playlist_tracks(
            playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
            track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            pos REAL NOT NULL, added_at INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS pt_playlist ON playlist_tracks(playlist_id, pos);
        CREATE TABLE IF NOT EXISTS jobs(
            id INTEGER PRIMARY KEY, meta TEXT NOT NULL, status TEXT NOT NULL,
            progress REAL NOT NULL DEFAULT 0, error TEXT, track_id INTEGER,
            created_at INTEGER NOT NULL, finished_at INTEGER);",
    )?;
    // v2: how many times each job has been started, so one that keeps taking the server down
    // (a crash mid-job, with panic = "abort") is not started again forever.
    let has_attempts = c.prepare("SELECT 1 FROM pragma_table_info('jobs') WHERE name='attempts'")?.exists([])?;
    if !has_attempts {
        c.execute_batch("ALTER TABLE jobs ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;")?;
    }
    requeue_interrupted(&c)?;
    Ok(c)
}

/// A job may be started this many times; one still "running" after that many starts is the
/// reason the server keeps stopping.
pub const MAX_ATTEMPTS: i64 = 3;
/// Jobs waiting or running at once, at most.
pub const MAX_QUEUED: i64 = 200;

/// At start: jobs left "running" by the last run go back in the queue, unless they have already
/// been started MAX_ATTEMPTS times.
pub fn requeue_interrupted(c: &Connection) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE jobs SET status='failed', finished_at=?2, error=?3 WHERE status='running' AND attempts>=?1",
        params![MAX_ATTEMPTS, now(), format!("stopped the server {MAX_ATTEMPTS} times; not started again (Try again to retry)")],
    )?;
    c.execute("UPDATE jobs SET status='queued', progress=0 WHERE status='running'", [])?;
    Ok(())
}

pub fn active_jobs(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT COUNT(*) FROM jobs WHERE status IN ('queued','running')", [], |r| r.get(0))
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Serialize, Clone, Debug)]
pub struct Track {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_no: Option<i64>,
    pub year: Option<i64>,
    pub duration: f64,
    #[serde(skip)]
    pub path: String,
    #[serde(skip)]
    pub cover_path: Option<String>,
    pub cover: bool,
    pub codec: String,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub size: i64,
    pub loudness: Option<f64>,
    pub source: String,
    pub source_id: Option<String>,
    pub liked: bool,
    pub liked_at: i64,
    pub plays: i64,
    pub last_played: Option<i64>,
    pub added_at: i64,
}

pub const TRACK_COLS: &str = "t.id,t.title,t.artist,t.album,t.album_artist,t.track_no,t.year,t.duration,t.path,t.cover,\
    t.codec,t.bitrate,t.sample_rate,t.size,t.loudness,t.source,t.source_id,t.liked,t.plays,t.last_played,t.added_at";

pub fn track_row(r: &Row) -> rusqlite::Result<Track> {
    let cover: Option<String> = r.get(9)?;
    Ok(Track {
        id: r.get(0)?, title: r.get(1)?, artist: r.get(2)?, album: r.get(3)?, album_artist: r.get(4)?,
        track_no: r.get(5)?, year: r.get(6)?, duration: r.get(7)?, path: r.get(8)?,
        cover: cover.is_some(), cover_path: cover,
        codec: r.get(10)?, bitrate: r.get(11)?, sample_rate: r.get(12)?, size: r.get(13)?, loudness: r.get(14)?,
        source: r.get(15)?, source_id: r.get(16)?, liked: r.get::<_, i64>(17)? != 0, liked_at: r.get(17)?, plays: r.get(18)?,
        last_played: r.get(19)?, added_at: r.get(20)?,
    })
}

pub fn track(c: &Connection, id: i64) -> rusqlite::Result<Option<Track>> {
    c.query_row(&format!("SELECT {TRACK_COLS} FROM tracks t WHERE t.id=?1"), [id], track_row).optional()
}

pub fn track_by_source(c: &Connection, source_id: &str) -> rusqlite::Result<Option<Track>> {
    c.query_row(&format!("SELECT {TRACK_COLS} FROM tracks t WHERE t.source_id=?1"), [source_id], track_row).optional()
}

pub fn all_tracks(c: &Connection) -> rusqlite::Result<Vec<Track>> {
    let mut s = c.prepare(&format!("SELECT {TRACK_COLS} FROM tracks t ORDER BY t.added_at DESC, t.id DESC"))?;
    let v = s.query_map([], track_row)?.collect();
    v
}

pub struct NewTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_no: Option<i64>,
    pub year: Option<i64>,
    pub duration: f64,
    pub path: String,
    pub cover: Option<String>,
    pub codec: String,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub size: i64,
    pub loudness: Option<f64>,
    pub source: String,
    pub source_id: Option<String>,
    pub source_url: Option<String>,
}

pub fn insert_track(c: &Connection, t: &NewTrack) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO tracks(title,artist,album,album_artist,track_no,year,duration,path,cover,codec,bitrate,sample_rate,size,
            loudness,source,source_id,source_url,added_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
        params![t.title, t.artist, t.album, t.album_artist, t.track_no, t.year, t.duration, t.path, t.cover, t.codec,
            t.bitrate, t.sample_rate, t.size, t.loudness, t.source, t.source_id, t.source_url, now()],
    )?;
    Ok(c.last_insert_rowid())
}

// ------------------------------------------------------------- playlists ----
pub fn playlists(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut s = c.prepare(
        "SELECT p.id,p.name,p.description,p.created_at,p.updated_at,
            (SELECT COUNT(*) FROM playlist_tracks pt WHERE pt.playlist_id=p.id),
            (SELECT COALESCE(SUM(t.duration),0) FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id WHERE pt.playlist_id=p.id),
            (SELECT group_concat(id) FROM (SELECT t.id FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id
                WHERE pt.playlist_id=p.id AND t.cover IS NOT NULL GROUP BY t.cover ORDER BY MIN(pt.pos) LIMIT 4))
         FROM playlists p ORDER BY p.updated_at DESC",
    )?;
    let v = s
        .query_map([], |r| {
            let covers: Option<String> = r.get(7)?;
            let covers: Vec<i64> = covers.unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect();
            Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "description": r.get::<_, String>(2)?,
                "created_at": r.get::<_, i64>(3)?, "updated_at": r.get::<_, i64>(4)?, "count": r.get::<_, i64>(5)?,
                "duration": r.get::<_, f64>(6)?, "covers": covers}))
        })?
        .collect();
    v
}

pub fn playlist_tracks(c: &Connection, id: i64) -> rusqlite::Result<Vec<Value>> {
    let mut s = c.prepare(&format!(
        "SELECT {TRACK_COLS}, pt.rowid, pt.added_at FROM playlist_tracks pt JOIN tracks t ON t.id=pt.track_id
         WHERE pt.playlist_id=?1 ORDER BY pt.pos, pt.rowid"
    ))?;
    let v = s
        .query_map([id], |r| {
            let t = track_row(r)?;
            let mut v = serde_json::to_value(&t).unwrap_or(Value::Null);
            v["entry"] = json!(r.get::<_, i64>(21)?);
            v["entry_added"] = json!(r.get::<_, i64>(22)?);
            Ok(v)
        })?
        .collect();
    v
}

pub fn add_to_playlist(c: &Connection, playlist: i64, tracks: &[i64]) -> rusqlite::Result<usize> {
    let max: f64 = c.query_row("SELECT COALESCE(MAX(pos),0) FROM playlist_tracks WHERE playlist_id=?1", [playlist], |r| r.get(0))?;
    let mut n = 0;
    for (i, t) in tracks.iter().enumerate() {
        n += c.execute(
            "INSERT INTO playlist_tracks(playlist_id,track_id,pos,added_at) SELECT ?1,?2,?3,?4
             WHERE EXISTS(SELECT 1 FROM tracks WHERE id=?2) AND EXISTS(SELECT 1 FROM playlists WHERE id=?1)",
            params![playlist, t, max + 1.0 + i as f64, now()],
        )?;
    }
    c.execute("UPDATE playlists SET updated_at=?2 WHERE id=?1", params![playlist, now()])?;
    Ok(n)
}

pub fn playlist_exists(c: &Connection, id: i64) -> bool {
    c.query_row("SELECT 1 FROM playlists WHERE id=?1", [id], |_| Ok(())).is_ok()
}

pub fn create_playlist(c: &Connection, name: &str) -> rusqlite::Result<i64> {
    c.execute("INSERT INTO playlists(name,created_at,updated_at) VALUES(?1,?2,?2)", params![name, now()])?;
    Ok(c.last_insert_rowid())
}

// ------------------------------------------------------------------ jobs ----
pub fn jobs(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut s = c.prepare(
        "SELECT id,meta,status,progress,error,track_id,created_at,finished_at FROM jobs
         ORDER BY CASE status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END, COALESCE(finished_at, created_at) DESC, id LIMIT 300",
    )?;
    let v = s
        .query_map([], |r| {
            let meta: String = r.get(1)?;
            Ok(json!({"id": r.get::<_, i64>(0)?, "meta": serde_json::from_str::<Value>(&meta).unwrap_or(Value::Null),
                "status": r.get::<_, String>(2)?, "progress": r.get::<_, f64>(3)?, "error": r.get::<_, Option<String>>(4)?,
                "track_id": r.get::<_, Option<i64>>(5)?, "created_at": r.get::<_, i64>(6)?, "finished_at": r.get::<_, Option<i64>>(7)?}))
        })?
        .collect();
    v
}

pub fn add_job(c: &Connection, meta: &Value) -> rusqlite::Result<i64> {
    c.execute("INSERT INTO jobs(meta,status,created_at) VALUES(?1,'queued',?2)", params![meta.to_string(), now()])?;
    Ok(c.last_insert_rowid())
}

/// A song someone is listening to right now: its queued or running job (moved to the front of
/// the queue), if there is one.
pub fn bump_song_job(c: &Connection, video_id: &str) -> rusqlite::Result<Option<i64>> {
    c.execute(
        "UPDATE jobs SET meta=json_set(meta,'$.now',json('true')) WHERE status='queued' AND json_extract(meta,'$.video_id')=?1",
        [video_id],
    )?;
    c.query_row(
        "SELECT id FROM jobs WHERE status IN ('queued','running') AND json_extract(meta,'$.video_id')=?1 ORDER BY id LIMIT 1",
        [video_id],
        |r| r.get(0),
    )
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_keeps_crashing_the_server_is_given_up() {
        let dir = std::env::temp_dir().join(format!("sphere-music-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("music.db");
        let _ = std::fs::remove_file(&f);
        let id = {
            let c = open(&f).unwrap();
            add_job(&c, &json!({"kind": "song", "video_id": "dQw4w9WgXcQ"})).unwrap()
        };
        // started, then the server dies while it runs: back in the queue, until the third time
        for start in 1..=MAX_ATTEMPTS {
            let c = open(&f).unwrap();
            let status: String = c.query_row("SELECT status FROM jobs WHERE id=?1", [id], |r| r.get(0)).unwrap();
            assert_eq!(status, "queued", "after {} starts", start - 1);
            assert_eq!(claim_job(&c).unwrap().unwrap().0, id);
        }
        let c = open(&f).unwrap();
        let (status, error): (String, String) = c.query_row("SELECT status, error FROM jobs WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(status, "failed");
        assert!(error.contains("stopped the server"));
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Takes the next queued job (songs being listened to first, then oldest) and marks it running.
pub fn claim_job(c: &Connection) -> rusqlite::Result<Option<(i64, Value)>> {
    let j: Option<(i64, String)> = c
        .query_row("SELECT id,meta FROM jobs WHERE status='queued' ORDER BY json_extract(meta,'$.now') IS 1 DESC, id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(match j {
        Some((id, meta)) => {
            c.execute("UPDATE jobs SET status='running', progress=0, error=NULL, attempts=attempts+1 WHERE id=?1", [id])?;
            Some((id, serde_json::from_str(&meta).unwrap_or(Value::Null)))
        }
        None => None,
    })
}
