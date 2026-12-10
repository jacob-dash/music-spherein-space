// One-shot import of the old SQLite index (music.db) into PostgreSQL:
//
//   sphere-music --import-legacy <old data folder> [--mirror] [--rename]
//
// Every row is upserted by its id, so running it again changes nothing (idempotent). Ids are
// kept: track, playlist and job numbers stay the same (open browser tabs and links still work);
// SQLite's playlist_tracks rowid becomes `entry`. Absolute Windows paths inside the library become
// library-relative ("Artist/Album/01 x.opus"), so the same rows work on Windows and in a pod.
//   --mirror  also deletes PostgreSQL rows that are not in the SQLite file (the cutover uses it,
//             with the cluster app stopped, so PostgreSQL ends up an exact copy)
//   --rename  after the counts match, renames music.db (and -wal/-shm) to music.before-postgres.db
// Built only with `--features legacy` (rusqlite, bundled SQLite).
use crate::db::{Db, DbErr, Res};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

/// The library prefixes a stored Windows path may start with (any case, either slash).
fn library_prefixes(lib: &Path) -> Vec<String> {
    let mut v = vec![lib.to_string_lossy().into_owned()];
    if let Ok(home) = std::env::var("USERPROFILE") {
        v.push(format!("{home}\\Music\\Sphere Music"));
        v.push(format!("{home}\\Desktop\\Infrastructure\\data\\Music\\Sphere Music"));
    }
    if let Ok(extra) = std::env::var("MUSIC_LEGACY_LIBRARY") {
        v.extend(extra.split(';').filter(|s| !s.is_empty()).map(String::from));
    }
    v.into_iter().map(|p| p.replace('/', "\\").trim_end_matches('\\').to_lowercase()).collect()
}

/// "C:\Users\x\Music\Sphere Music\A\B\01.opus" -> "A/B/01.opus"; anything else stays as it is.
pub fn relative(prefixes: &[String], stored: &str) -> String {
    let norm = stored.replace('/', "\\");
    let lower = norm.to_lowercase();
    for p in prefixes {
        if lower.starts_with(p.as_str()) && lower[p.len()..].starts_with('\\') {
            return norm[p.len() + 1..].replace('\\', "/");
        }
    }
    stored.to_string()
}

pub async fn import(db: &Db, dir: &Path, mirror: bool, rename: bool) -> Res<()> {
    let file = dir.join("music.db");
    if !file.is_file() {
        return Err(DbErr(format!("no music.db in {}", dir.display())));
    }
    db.migrate().await?;
    let prefixes = library_prefixes(db.lib());
    let e = |e: rusqlite::Error| DbErr(format!("sqlite: {e}"));
    // Read-write so that closing it folds the WAL into music.db (the app must be stopped).
    let lite = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(e)?;
    let has_guest = lite.prepare("SELECT 1 FROM sqlite_master WHERE name='guest_likes'").map_err(e)?.exists([]).map_err(e)?;
    let has_attempts = lite.prepare("SELECT 1 FROM pragma_table_info('jobs') WHERE name='attempts'").map_err(e)?.exists([]).map_err(e)?;

    type TrackRow = (i64, String, String, String, String, Option<i64>, Option<i64>, f64, String, Option<String>, String, Option<i64>,
        Option<i64>, i64, Option<f64>, String, Option<String>, Option<String>, i64, i64, Option<i64>, i64);
    let tracks: Vec<TrackRow> = {
        let mut s = lite
            .prepare("SELECT id,title,artist,album,album_artist,track_no,year,duration,path,cover,codec,bitrate,sample_rate,size,loudness,
                source,source_id,source_url,liked,plays,last_played,added_at FROM tracks ORDER BY id")
            .map_err(e)?;
        let v = s
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?,
                    r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?, r.get(16)?, r.get(17)?, r.get(18)?, r.get(19)?, r.get(20)?,
                    r.get(21)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        v
    };
    let playlists: Vec<(i64, String, String, i64, i64)> = {
        let mut s = lite.prepare("SELECT id,name,description,created_at,updated_at FROM playlists ORDER BY id").map_err(e)?;
        let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        v
    };
    let entries: Vec<(i64, i64, i64, f64, i64)> = {
        let mut s = lite.prepare("SELECT rowid,playlist_id,track_id,pos,added_at FROM playlist_tracks ORDER BY rowid").map_err(e)?;
        let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        v
    };
    let jobs: Vec<(i64, String, String, f64, Option<String>, Option<i64>, i64, Option<i64>, i64)> = {
        let sql = format!(
            "SELECT id,meta,status,progress,error,track_id,created_at,finished_at,{} FROM jobs ORDER BY id",
            if has_attempts { "attempts" } else { "0" }
        );
        let mut s = lite.prepare(&sql).map_err(e)?;
        let v = s
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        v
    };
    let guest: Vec<(i64, i64)> = if has_guest {
        let mut s = lite.prepare("SELECT track_id, liked_at FROM guest_likes").map_err(e)?;
        let v = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        v
    } else {
        Vec::new()
    };
    drop(lite);

    let mut c = db.client().await?;
    let tx = c.transaction().await?;
    let mut outside = 0;
    for t in &tracks {
        let path = relative(&prefixes, &t.8);
        let cover = t.9.as_deref().map(|c| relative(&prefixes, c));
        if path == t.8 {
            outside += 1;
        }
        tx.execute(
            "INSERT INTO tracks(id,title,artist,album,album_artist,track_no,year,duration,path,cover,codec,bitrate,sample_rate,size,loudness,
                source,source_id,source_url,liked,plays,last_played,added_at)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22)
             ON CONFLICT (id) DO UPDATE SET title=EXCLUDED.title, artist=EXCLUDED.artist, album=EXCLUDED.album,
                album_artist=EXCLUDED.album_artist, track_no=EXCLUDED.track_no, year=EXCLUDED.year, duration=EXCLUDED.duration,
                path=EXCLUDED.path, cover=EXCLUDED.cover, codec=EXCLUDED.codec, bitrate=EXCLUDED.bitrate, sample_rate=EXCLUDED.sample_rate,
                size=EXCLUDED.size, loudness=EXCLUDED.loudness, source=EXCLUDED.source, source_id=EXCLUDED.source_id,
                source_url=EXCLUDED.source_url, liked=EXCLUDED.liked, plays=EXCLUDED.plays, last_played=EXCLUDED.last_played,
                added_at=EXCLUDED.added_at",
            &[&t.0, &t.1, &t.2, &t.3, &t.4, &t.5, &t.6, &t.7, &path, &cover, &t.10, &t.11, &t.12, &t.13, &t.14, &t.15, &t.16, &t.17,
                &t.18, &t.19, &t.20, &t.21],
        )
        .await?;
    }
    for p in &playlists {
        tx.execute(
            "INSERT INTO playlists(id,name,description,created_at,updated_at) VALUES($1,$2,$3,$4,$5)
             ON CONFLICT (id) DO UPDATE SET name=EXCLUDED.name, description=EXCLUDED.description,
                created_at=EXCLUDED.created_at, updated_at=EXCLUDED.updated_at",
            &[&p.0, &p.1, &p.2, &p.3, &p.4],
        )
        .await?;
    }
    for p in &entries {
        tx.execute(
            "INSERT INTO playlist_tracks(entry,playlist_id,track_id,pos,added_at) VALUES($1,$2,$3,$4,$5)
             ON CONFLICT (entry) DO UPDATE SET playlist_id=EXCLUDED.playlist_id, track_id=EXCLUDED.track_id,
                pos=EXCLUDED.pos, added_at=EXCLUDED.added_at",
            &[&p.0, &p.1, &p.2, &p.3, &p.4],
        )
        .await?;
    }
    for j in &jobs {
        let meta: serde_json::Value = serde_json::from_str(&j.1).unwrap_or(serde_json::Value::Null);
        tx.execute(
            "INSERT INTO jobs(id,meta,status,progress,error,track_id,created_at,finished_at,attempts) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
             ON CONFLICT (id) DO UPDATE SET meta=EXCLUDED.meta, status=EXCLUDED.status, progress=EXCLUDED.progress, error=EXCLUDED.error,
                track_id=EXCLUDED.track_id, created_at=EXCLUDED.created_at, finished_at=EXCLUDED.finished_at, attempts=EXCLUDED.attempts",
            &[&j.0, &meta, &j.2, &j.3, &j.4, &j.5, &j.6, &j.7, &j.8],
        )
        .await?;
    }
    for g in &guest {
        tx.execute(
            "INSERT INTO guest_likes(track_id, liked_at) VALUES($1,$2) ON CONFLICT (track_id) DO UPDATE SET liked_at=EXCLUDED.liked_at",
            &[&g.0, &g.1],
        )
        .await?;
    }
    if mirror {
        let ids = |v: Vec<i64>| v;
        tx.execute("DELETE FROM guest_likes WHERE NOT (track_id = ANY($1))", &[&ids(guest.iter().map(|g| g.0).collect())]).await?;
        tx.execute("DELETE FROM playlist_tracks WHERE NOT (entry = ANY($1))", &[&ids(entries.iter().map(|g| g.0).collect())]).await?;
        tx.execute("DELETE FROM jobs WHERE NOT (id = ANY($1))", &[&ids(jobs.iter().map(|g| g.0).collect())]).await?;
        tx.execute("DELETE FROM playlists WHERE NOT (id = ANY($1))", &[&ids(playlists.iter().map(|g| g.0).collect())]).await?;
        tx.execute("DELETE FROM tracks WHERE NOT (id = ANY($1))", &[&ids(tracks.iter().map(|g| g.0).collect())]).await?;
    }
    // New rows continue after the imported ids.
    for (table, col) in [("tracks", "id"), ("playlists", "id"), ("playlist_tracks", "entry"), ("jobs", "id")] {
        tx.execute(
            &format!("SELECT setval(pg_get_serial_sequence('{table}','{col}'), GREATEST((SELECT COALESCE(MAX({col}),0) FROM {table}), 1), (SELECT COUNT(*)>0 FROM {table}))"),
            &[],
        )
        .await?;
    }
    tx.commit().await?;

    // Verify: every SQLite row is in PostgreSQL.
    let count = |t: &str| format!("SELECT COUNT(*) FROM {t}");
    let mut wrong = Vec::new();
    for (t, n) in [("tracks", tracks.len()), ("playlists", playlists.len()), ("playlist_tracks", entries.len()), ("jobs", jobs.len()), ("guest_likes", guest.len())] {
        let got: i64 = c.query_one(&count(t), &[]).await?.get(0);
        let ok = if mirror { got == n as i64 } else { got >= n as i64 };
        println!("{t}: sqlite {n}, postgres {got}{}", if ok { "" } else { "  MISMATCH" });
        if !ok {
            wrong.push(t);
        }
    }
    if outside > 0 {
        println!("note: {outside} track path(s) are outside the library and were kept absolute");
    }
    if !wrong.is_empty() {
        return Err(DbErr(format!("import incomplete: {}", wrong.join(", "))));
    }
    if rename {
        for (from, to) in [("music.db", "music.before-postgres.db"), ("music.db-wal", "music.before-postgres.db-wal"), ("music.db-shm", "music.before-postgres.db-shm")] {
            let f = dir.join(from);
            if f.exists() {
                std::fs::rename(&f, dir.join(to)).map_err(|e| DbErr(format!("renaming {from}: {e}")))?;
            }
        }
        println!("renamed music.db to music.before-postgres.db");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_library_paths_become_relative() {
        let p = vec!["d:\\media\\sphere music".to_string()];
        assert_eq!(relative(&p, "D:\\Media\\Sphere Music\\Johnny Cash\\Unearthed\\cover.jpg"), "Johnny Cash/Unearthed/cover.jpg");
        assert_eq!(relative(&p, "D:/Media/Sphere Music/A/x.opus"), "A/x.opus");
        assert_eq!(relative(&p, "D:\\Media\\Sphere Musicals\\x.opus"), "D:\\Media\\Sphere Musicals\\x.opus");
        assert_eq!(relative(&p, "D:\\x.flac"), "D:\\x.flac");
    }
}
