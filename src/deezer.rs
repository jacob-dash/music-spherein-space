// Deezer's public catalogue API (no key). Two uses:
//   lookup()  fills in album, track number, year and cover when the source page did not say
//             (best effort; any failure just leaves the gaps);
//   parse() + fetch_list()  turn a pasted deezer.com track/album/playlist link into a track list
//             that is matched on YouTube Music, like a Spotify link. Deezer's own audio is never touched.
use serde_json::Value;
use std::time::Duration;

pub struct Info {
    pub album: String,
    pub album_title: String,
    pub track_no: Option<i64>,
    pub year: Option<i64>,
    pub cover: Option<String>,
}

/// Tracks taken from one Deezer playlist, at most (the download queue holds fewer anyway).
const MAX_TRACKS: usize = 500;

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

async fn get(http: &reqwest::Client, url: &str) -> Option<Value> {
    get_checked(http, url).await.ok()
}

/// One API answer; Deezer reports errors (unknown id, quota) as `{"error": {...}}` with status 200.
async fn get_checked(http: &reqwest::Client, url: &str) -> Result<Value, String> {
    let r = http.get(url).timeout(Duration::from_secs(10)).send().await.map_err(|e| format!("Deezer: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("Deezer answered {}", r.status()));
    }
    let body = crate::net::body_capped(r, 4 << 20).await.map_err(|e| format!("Deezer: {e}"))?;
    let v: Value = serde_json::from_slice(&body).map_err(|e| format!("Deezer: {e}"))?;
    match v.get("error") {
        Some(e) => Err(format!("Deezer: {}", e["message"].as_str().unwrap_or("not found"))),
        None => Ok(v),
    }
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

/// "https://www.deezer.com/en/playlist/123?utm=x" -> ("playlist", "123"). Short share links
/// (link.deezer.com, deezer.page.link) are not followed: they return None.
pub fn parse(url: &str) -> Option<(String, String)> {
    let u = reqwest::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if host != "deezer.com" && host != "www.deezer.com" {
        return None;
    }
    let parts: Vec<&str> = u.path_segments()?.filter(|p| !p.is_empty()).collect();
    // an optional two-letter language segment first ("/en/", "/fr/")
    let parts = match parts.first() {
        Some(l) if l.len() == 2 && l.chars().all(|c| c.is_ascii_alphabetic()) => &parts[1..],
        _ => &parts[..],
    };
    let (kind, id) = (*parts.first()?, *parts.get(1)?);
    (["playlist", "album", "track"].contains(&kind) && !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (kind.to_string(), id.to_string()))
}

/// Whether a link points at Deezer at all (to explain that only full links can be imported).
pub fn is_deezer(url: &str) -> bool {
    reqwest::Url::parse(url.trim()).ok().and_then(|u| u.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()))
        .is_some_and(|h| h == "deezer.com" || h.ends_with(".deezer.com") || h == "deezer.page.link")
}

fn entry(t: &Value) -> Option<(String, String, f64)> {
    let title = t["title"].as_str().filter(|s| !s.is_empty())?.to_string();
    Some((t["artist"]["name"].as_str().unwrap_or("").to_string(), title, t["duration"].as_f64().unwrap_or(0.0)))
}

/// The tracks of a Deezer track, album or playlist (artist, title, seconds).
pub async fn fetch_list(http: &reqwest::Client, kind: &str, id: &str) -> Result<crate::spotify::List, String> {
    let head = get_checked(http, &format!("https://api.deezer.com/{kind}/{id}")).await?;
    let mut tracks = Vec::new();
    let name;
    match kind {
        "track" => {
            name = head["title"].as_str().unwrap_or("Deezer import").to_string();
            tracks.extend(entry(&head));
        }
        "album" => {
            name = head["title"].as_str().unwrap_or("Deezer import").to_string();
            for t in head["tracks"]["data"].as_array().into_iter().flatten() {
                tracks.extend(entry(t));
            }
        }
        _ => {
            name = head["title"].as_str().unwrap_or("Deezer import").to_string();
            // The playlist answer holds only the first page; walk the rest by index.
            let mut index = 0;
            while tracks.len() < MAX_TRACKS {
                let page = get_checked(http, &format!("https://api.deezer.com/playlist/{id}/tracks?limit=100&index={index}")).await?;
                let data = page["data"].as_array().cloned().unwrap_or_default();
                if data.is_empty() {
                    break;
                }
                index += data.len();
                tracks.extend(data.iter().filter_map(entry));
                if page.get("next").is_none() {
                    break;
                }
            }
            tracks.truncate(MAX_TRACKS);
        }
    }
    if tracks.is_empty() {
        return Err("no tracks found on that Deezer page".into());
    }
    Ok(crate::spotify::List { name, kind: kind.to_string(), tracks })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deezer_links_are_parsed() {
        assert_eq!(parse("https://www.deezer.com/en/playlist/908622995?utm_source=x"), Some(("playlist".into(), "908622995".into())));
        assert_eq!(parse("https://deezer.com/album/302127"), Some(("album".into(), "302127".into())));
        assert_eq!(parse("https://www.deezer.com/track/3135556"), Some(("track".into(), "3135556".into())));
        for u in ["https://www.deezer.com/en/artist/27", "https://link.deezer.com/s/abc", "https://evil.com/track/1",
            "https://www.deezer.com/track/12a", "https://www.deezer.com/track/"] {
            assert_eq!(parse(u), None, "{u}");
        }
        assert!(is_deezer("https://link.deezer.com/s/abc") && is_deezer("https://deezer.page.link/x") && !is_deezer("https://youtube.com/"));
    }
}
