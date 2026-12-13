// Lyrics from LRCLIB (lrclib.net, free, no key): time-synced (LRC) where it has them, plain text
// otherwise. Fetched by the server, never by the page, so the CSP stays closed and a listener's
// address is not sent anywhere; every answer, misses included, is cached in the `lyrics` table.
use crate::db::{self, CachedLyrics};
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://lrclib.net/api";
/// LRCLIB asks clients to name themselves.
const AGENT: &str = "sphere-music/1.0";
/// A miss is asked again after this long (LRCLIB grows).
pub const MISS_TTL: i64 = 7 * 86400;

/// The cache key: names as LRCLIB matches them (case and spacing ignored), length to the second.
pub fn key(artist: &str, title: &str, duration: f64) -> String {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    format!("{}\n{}\n{}", norm(primary(artist)), norm(title), duration.round() as i64)
}

/// The first of several artists ("A, B" -> "A"): LRCLIB lists songs under the main one.
pub fn primary(artist: &str) -> &str {
    artist.split(", ").next().unwrap_or(artist).trim()
}

/// Whether a cached answer is still good.
pub fn fresh(l: &CachedLyrics, now: i64) -> bool {
    l.found || now - l.fetched_at < MISS_TTL
}

fn from_record(v: &Value) -> CachedLyrics {
    let text = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(100_000).collect::<String>());
    let (synced, plain) = (text("syncedLyrics"), text("plainLyrics"));
    let instrumental = v["instrumental"].as_bool().unwrap_or(false);
    CachedLyrics { found: synced.is_some() || plain.is_some() || instrumental, synced, plain, instrumental, fetched_at: db::now() }
}

/// The best search result: within 5 s of the length, time-synced first.
pub fn pick(results: &[Value], duration: f64) -> Option<&Value> {
    let close = |v: &&Value| duration <= 0.0 || v["duration"].as_f64().is_some_and(|d| (d - duration).abs() <= 5.0);
    let has = |v: &&Value, k: &str| v[k].as_str().is_some_and(|s| !s.trim().is_empty());
    results.iter().filter(close).find(|v| has(v, "syncedLyrics")).or_else(|| results.iter().filter(close).find(|v| has(v, "plainLyrics")))
}

async fn get(http: &reqwest::Client, url: reqwest::Url) -> Result<Option<Value>, String> {
    let r = http.get(url).header(reqwest::header::USER_AGENT, AGENT).timeout(Duration::from_secs(15)).send().await
        .map_err(|e| format!("LRCLIB: {e}"))?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(format!("LRCLIB answered {}", r.status()));
    }
    let body = crate::net::body_capped(r, 4 << 20).await.map_err(|e| format!("LRCLIB: {e}"))?;
    serde_json::from_slice(&body).map(Some).map_err(|e| format!("LRCLIB: {e}"))
}

/// Asks LRCLIB: the exact record first (names and length), then a search. Err: LRCLIB could not be
/// reached (nothing is cached then); Ok with found=false: it has none.
pub async fn fetch(http: &reqwest::Client, artist: &str, title: &str, album: &str, duration: f64) -> Result<CachedLyrics, String> {
    let artist = primary(artist);
    let mut url = reqwest::Url::parse(&format!("{API}/get")).map_err(|e| e.to_string())?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("artist_name", artist).append_pair("track_name", title);
        if !album.is_empty() {
            q.append_pair("album_name", album);
        }
        if duration > 0.0 {
            q.append_pair("duration", &(duration.round() as i64).to_string());
        }
    }
    if let Some(v) = get(http, url).await? {
        let l = from_record(&v);
        if l.found {
            return Ok(l);
        }
    }
    let mut url = reqwest::Url::parse(&format!("{API}/search")).map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("artist_name", artist).append_pair("track_name", title);
    let results = get(http, url).await?.and_then(|v| v.as_array().cloned()).unwrap_or_default();
    Ok(match pick(&results, duration) {
        Some(v) => from_record(v),
        None => CachedLyrics { found: false, synced: None, plain: None, instrumental: false, fetched_at: db::now() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_ignore_case_spacing_and_featured_artists() {
        assert_eq!(key("Daft Punk, Pharrell", " Get  Lucky ", 248.4), key("daft punk", "get lucky", 248.0));
        assert_ne!(key("Daft Punk", "Get Lucky", 248.0), key("Daft Punk", "Get Lucky", 369.0));
    }

    #[test]
    fn a_search_result_must_be_about_as_long_and_synced_wins() {
        let r = vec![
            json!({"id": 1, "duration": 300.0, "syncedLyrics": "[00:01.00] far"}),
            json!({"id": 2, "duration": 249.0, "plainLyrics": "plain"}),
            json!({"id": 3, "duration": 246.0, "syncedLyrics": "[00:01.00] near"}),
        ];
        assert_eq!(pick(&r, 248.0).unwrap()["id"], 3);
        assert_eq!(pick(&r[..2], 248.0).unwrap()["id"], 2);
        assert!(pick(&r[..1], 248.0).is_none());
    }

    #[test]
    fn misses_expire_hits_do_not() {
        let miss = CachedLyrics { found: false, synced: None, plain: None, instrumental: false, fetched_at: 1000 };
        assert!(fresh(&miss, 1000 + MISS_TTL - 1));
        assert!(!fresh(&miss, 1000 + MISS_TTL + 1));
        let hit = CachedLyrics { found: true, ..miss };
        assert!(fresh(&hit, 1000 + MISS_TTL * 10));
        let l = from_record(&json!({"plainLyrics": "  ", "syncedLyrics": null, "instrumental": true}));
        assert!(l.found && l.instrumental && l.plain.is_none());
    }

    /// Asks LRCLIB itself (network): `cargo test -- --ignored live_`.
    #[tokio::test]
    #[ignore]
    async fn live_lyrics_are_found_and_misses_are_misses() {
        let http = reqwest::Client::new();
        let l = fetch(&http, "Daft Punk, Pharrell Williams", "Get Lucky", "Random Access Memories", 369.0).await.unwrap();
        assert!(l.found && l.synced.as_deref().is_some_and(|s| s.starts_with('[')), "synced lyrics expected");
        let miss = fetch(&http, "zzqx nobody", "no such song zzqx 9137", "", 100.0).await.unwrap();
        assert!(!miss.found);
    }
}
