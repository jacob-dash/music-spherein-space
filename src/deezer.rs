// Deezer's public catalogue API (no key): fills in album, track number, year and cover
// when the source page did not say. Best effort; any failure just leaves the gaps.
use serde_json::Value;
use std::time::Duration;

pub struct Info {
    pub album: String,
    pub album_title: String,
    pub track_no: Option<i64>,
    pub year: Option<i64>,
    pub cover: Option<String>,
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

async fn get(http: &reqwest::Client, url: &str) -> Option<Value> {
    let r = http.get(url).timeout(Duration::from_secs(10)).send().await.ok()?;
    let v: Value = r.json().await.ok()?;
    if v.get("error").is_some() { None } else { Some(v) }
}

pub async fn lookup(http: &reqwest::Client, artist: &str, title: &str, duration: f64, album: &str) -> Option<Info> {
    let first_artist = artist.split(", ").next().unwrap_or(artist);
    let q = format!("artist:\"{}\" track:\"{}\"", first_artist.replace('"', ""), title.replace('"', ""));
    let url = reqwest::Url::parse_with_params("https://api.deezer.com/search", &[("q", q.as_str()), ("limit", "10")]).ok()?;
    let v = get(http, url.as_str()).await?;
    let (na, nt, nal) = (norm(first_artist), norm(title), norm(album));
    let pick = v["data"].as_array()?.iter().filter(|t| {
        let d = t["duration"].as_f64().unwrap_or(0.0);
        let tt = norm(t["title"].as_str().unwrap_or(""));
        (duration <= 0.0 || (d - duration).abs() <= 4.0)
            && norm(t["artist"]["name"].as_str().unwrap_or("")).contains(&na)
            && (tt.contains(&nt) || nt.contains(&tt))
    })
    .max_by_key(|t| {
        let al = norm(t["album"]["title"].as_str().unwrap_or(""));
        (!nal.is_empty() && (al == nal)) as i32
    })?
    .clone();
    let id = pick["id"].as_i64()?;
    let full = get(http, &format!("https://api.deezer.com/track/{id}")).await.unwrap_or(Value::Null);
    let album_title = pick["album"]["title"].as_str().unwrap_or("").to_string();
    Some(Info {
        album: album_title.clone(),
        album_title,
        track_no: full["track_position"].as_i64(),
        year: full["release_date"].as_str().or(full["album"]["release_date"].as_str()).and_then(|d| d.get(..4)?.parse().ok()),
        cover: pick["album"]["cover_xl"].as_str().map(String::from),
    })
}
