// Spotify links (playlist / album / track): reads the public embed page's track list,
// so each track can be matched on YouTube Music. Spotify's own audio is never touched.
// The embed page lists at most 100 tracks of a playlist.
use serde_json::Value;

pub struct List {
    pub name: String,
    pub kind: String,
    pub tracks: Vec<(String, String, f64)>, // artist, title, seconds
}

/// "https://open.spotify.com/intl-de/playlist/ID?si=..." -> ("playlist", "ID")
pub fn parse(url: &str) -> Option<(String, String)> {
    let rest = url.split("open.spotify.com/").nth(1)?;
    let parts: Vec<&str> = rest.split(['?', '#']).next()?.split('/').filter(|p| !p.is_empty() && !p.starts_with("intl-")).collect();
    let kind = *parts.first()?;
    let id = *parts.get(1)?;
    (["playlist", "album", "track"].contains(&kind) && id.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| (kind.to_string(), id.to_string()))
}

pub async fn fetch(http: &reqwest::Client, kind: &str, id: &str) -> Result<List, String> {
    let r = http
        .get(format!("https://open.spotify.com/embed/{kind}/{id}"))
        .header("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
        .send()
        .await
        .map_err(|e| format!("Spotify: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("Spotify answered {}", r.status()));
    }
    let html = String::from_utf8_lossy(&crate::net::body_capped(r, 8 << 20).await.map_err(|e| format!("Spotify: {e}"))?).into_owned();
    let start = html.find("<script id=\"__NEXT_DATA__\"").ok_or("Spotify page had no track list")?;
    let body = &html[start..];
    let body = &body[body.find('>').ok_or("bad page")? + 1..];
    let body = &body[..body.find("</script>").ok_or("bad page")?];
    let v: Value = serde_json::from_str(body).map_err(|e| format!("Spotify page: {e}"))?;
    let e = &v["props"]["pageProps"]["state"]["data"]["entity"];
    let name = e["name"].as_str().or(e["title"].as_str()).unwrap_or("Spotify import").to_string();
    let mut tracks = Vec::new();
    if let Some(list) = e["trackList"].as_array() {
        for t in list {
            let title = t["title"].as_str().unwrap_or("").to_string();
            if title.is_empty() { continue; }
            tracks.push((t["subtitle"].as_str().unwrap_or("").replace('\u{a0}', " "), title, t["duration"].as_f64().unwrap_or(0.0) / 1000.0));
        }
    } else if kind == "track" {
        let artists = e["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        tracks.push((artists, name.clone(), e["duration"].as_f64().unwrap_or(0.0) / 1000.0));
    }
    if tracks.is_empty() {
        return Err("no tracks found on that Spotify page".into());
    }
    Ok(List { name, kind: kind.to_string(), tracks })
}
