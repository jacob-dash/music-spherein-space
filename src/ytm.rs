// YouTube Music's own web API (the one music.youtube.com calls): song and album search,
// album track lists. Only the catalogue comes from here; audio is fetched by yt-dlp.
use serde::Serialize;
use serde_json::{json, Value};

const API: &str = "https://music.youtube.com/youtubei/v1";
const CLIENT_VERSION: &str = "1.20251201.01.00";
const SONGS: &str = "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
const ALBUMS: &str = "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
const LABELS: &[&str] = &["Song", "Video", "Album", "Single", "EP", "Playlist", "Artist", "Episode"];

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration: f64,
    pub cover: Option<String>,
    pub explicit: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Album {
    pub browse_id: String,
    pub title: String,
    pub artist: String,
    pub kind: String,
    pub year: Option<i64>,
    pub cover: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct AlbumPage {
    pub browse_id: String,
    pub title: String,
    pub artist: String,
    pub kind: String,
    pub year: Option<i64>,
    pub cover: Option<String>,
    pub tracks: Vec<AlbumTrack>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct AlbumTrack {
    pub video_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub track_no: Option<i64>,
    pub duration: f64,
    pub explicit: bool,
}

async fn call(http: &reqwest::Client, endpoint: &str, body: Value) -> Result<Value, String> {
    let mut body = body;
    body["context"] = json!({"client": {"clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en", "gl": "US"}});
    let r = http
        .post(format!("{API}/{endpoint}?prettyPrint=false"))
        .header("origin", "https://music.youtube.com")
        .header("referer", "https://music.youtube.com/")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("YouTube Music: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("YouTube Music answered {}", r.status()));
    }
    let body = crate::net::body_capped(r, 16 << 20).await.map_err(|e| format!("YouTube Music: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("YouTube Music: {e}"))
}

fn runs(v: &Value) -> &[Value] {
    v.get("runs").and_then(|r| r.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}
fn text(v: &Value) -> String {
    runs(v).iter().filter_map(|r| r["text"].as_str()).collect()
}
fn find<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == key {
                    out.push(x);
                }
                find(x, key, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| find(x, key, out)),
        _ => {}
    }
}
fn first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    let mut o = Vec::new();
    find(v, key, &mut o);
    o.into_iter().next()
}

/// "5:21" / "1:02:03" -> seconds
pub fn parse_time(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    Some(parts.iter().fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0)))
}

/// Google image URLs take their size after the last '='; ask for 1200px squares.
pub fn big_cover(url: &str) -> String {
    if url.contains("googleusercontent.com") {
        if let Some(i) = url.rfind('=') {
            if url[i + 1..].starts_with('w') || url[i + 1..].starts_with('s') {
                return format!("{}=w1200-h1200-l90-rj", &url[..i]);
            }
        }
    }
    url.to_string()
}

fn thumb(v: &Value) -> Option<String> {
    let t = first(v, "musicThumbnailRenderer")?;
    let list = t["thumbnail"]["thumbnails"].as_array()?;
    list.last()?["url"].as_str().map(big_cover)
}

fn page_type(run: &Value) -> &str {
    run["navigationEndpoint"]["browseEndpoint"]["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"]
        .as_str()
        .unwrap_or("")
}

/// Splits the second column's runs at " • ".
fn segments(col: &Value) -> Vec<Vec<&Value>> {
    let mut out: Vec<Vec<&Value>> = vec![vec![]];
    for r in runs(col) {
        if r["text"].as_str() == Some(" • ") {
            out.push(vec![]);
        } else {
            out.last_mut().unwrap().push(r);
        }
    }
    out.retain(|s| !s.is_empty());
    out
}
fn seg_text(s: &[&Value]) -> String {
    s.iter().filter_map(|r| r["text"].as_str()).collect()
}
fn flex(r: &Value, i: usize) -> &Value {
    &r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]
}
fn explicit(r: &Value) -> bool {
    r["badges"].as_array().map(|b| b.iter().any(|x| x.to_string().contains("EXPLICIT"))).unwrap_or(false)
}

fn shelf_items(v: &Value) -> Vec<&Value> {
    let mut shelves = Vec::new();
    find(v, "musicShelfRenderer", &mut shelves);
    shelves
        .into_iter()
        .flat_map(|s| s["contents"].as_array().map(|a| a.iter().collect::<Vec<_>>()).unwrap_or_default())
        .filter_map(|it| it.get("musicResponsiveListItemRenderer"))
        .collect()
}

pub fn parse_song(r: &Value) -> Option<Song> {
    let video_id = r["playlistItemData"]["videoId"]
        .as_str()
        .or_else(|| runs(flex(r, 0)).first().and_then(|x| x["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str()))?
        .to_string();
    let mut s = Song { video_id, title: text(flex(r, 0)), cover: thumb(r), explicit: explicit(r), ..Default::default() };
    let mut artists = Vec::new();
    for seg in segments(flex(r, 1)) {
        let t = seg_text(&seg);
        if let Some(a) = seg.iter().find(|x| page_type(x) == "MUSIC_PAGE_TYPE_ALBUM") {
            s.album = t;
            s.album_id = a["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().map(String::from);
        } else if let Some(d) = parse_time(&t) {
            s.duration = d;
        } else if seg.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ARTIST" || page_type(x) == "MUSIC_PAGE_TYPE_USER_CHANNEL")
            || (artists.is_empty() && !LABELS.contains(&t.as_str()) && !t.ends_with(" views") && !t.ends_with(" plays"))
        {
            artists.push(t);
        }
    }
    s.artist = artists.join(", ");
    if s.duration == 0.0 {
        if let Some(d) = r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"].as_object() {
            s.duration = parse_time(&text(&Value::Object(d.clone()))).unwrap_or(0.0);
        }
    }
    Some(s)
}

pub async fn search_songs(http: &reqwest::Client, q: &str) -> Result<Vec<Song>, String> {
    let v = call(http, "search", json!({"query": q, "params": urldecode(SONGS)})).await?;
    Ok(shelf_items(&v).into_iter().filter_map(parse_song).collect())
}

pub async fn search_albums(http: &reqwest::Client, q: &str) -> Result<Vec<Album>, String> {
    let v = call(http, "search", json!({"query": q, "params": urldecode(ALBUMS)})).await?;
    Ok(shelf_items(&v)
        .into_iter()
        .filter_map(|r| {
            let browse_id = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?.to_string();
            let segs: Vec<String> = segments(flex(r, 1)).iter().map(|s| seg_text(s)).collect();
            let kind = segs.first().cloned().unwrap_or_default();
            let year = segs.last().and_then(|y| y.parse().ok());
            let artist = segs
                .iter()
                .skip(1)
                .filter(|s| s.parse::<i64>().is_err())
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            Some(Album { browse_id, title: text(flex(r, 0)), artist, kind, year, cover: thumb(r) })
        })
        .collect())
}

pub async fn album(http: &reqwest::Client, browse_id: &str) -> Result<AlbumPage, String> {
    let v = call(http, "browse", json!({"browseId": browse_id})).await?;
    let mut p = AlbumPage { browse_id: browse_id.to_string(), ..Default::default() };
    if let Some(h) = first(&v, "musicResponsiveHeaderRenderer").or_else(|| first(&v, "musicDetailHeaderRenderer")) {
        p.title = text(&h["title"]);
        p.artist = text(&h["straplineTextOne"]);
        let sub: Vec<String> = segments(&h["subtitle"]).iter().map(|s| seg_text(s)).collect();
        p.kind = sub.first().cloned().unwrap_or_else(|| "Album".into());
        p.year = sub.iter().find_map(|s| s.parse().ok());
        if p.artist.is_empty() {
            p.artist = sub.iter().skip(1).filter(|s| s.parse::<i64>().is_err()).cloned().collect::<Vec<_>>().join(", ");
        }
        p.cover = thumb(h);
    }
    for (i, r) in shelf_items(&v).into_iter().enumerate() {
        let video_id = r["playlistItemData"]["videoId"].as_str().map(String::from);
        let artist = text(flex(r, 1));
        let dur = r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"].clone();
        p.tracks.push(AlbumTrack {
            video_id,
            title: text(flex(r, 0)),
            artist: if artist.is_empty() { p.artist.clone() } else { artist },
            track_no: text(&r["index"]).parse().ok().or(Some(i as i64 + 1)),
            duration: parse_time(&text(&dur)).unwrap_or(0.0),
            explicit: explicit(r),
        });
    }
    if p.title.is_empty() && p.tracks.is_empty() {
        return Err("album not found".into());
    }
    Ok(p)
}

pub fn valid_id(v: &str) -> bool {
    v.len() == 11 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Songs like this one: YouTube Music's radio for a song (its "up next" list), without the song itself.
pub async fn radio(http: &reqwest::Client, video_id: &str) -> Result<Vec<Song>, String> {
    let v = call(http, "next", json!({"videoId": video_id, "playlistId": format!("RDAMVM{video_id}"), "isAudioOnly": true,
        "enablePersistentPlaylistPanel": true, "tunerSettingValue": "AUTOMIX_SETTING_NORMAL"})).await?;
    Ok(parse_radio(&v, video_id))
}

/// The songs in a `next` answer's queue panel, in order, each once, the seed left out.
pub fn parse_radio(v: &Value, seed: &str) -> Vec<Song> {
    let mut items = Vec::new();
    find(v, "playlistPanelVideoRenderer", &mut items);
    let mut seen = std::collections::HashSet::from([seed.to_string()]);
    let mut out = Vec::new();
    for r in items {
        let Some(video_id) = r["videoId"].as_str() else { continue };
        if !seen.insert(video_id.to_string()) {
            continue;
        }
        let mut s = Song { video_id: video_id.to_string(), title: text(&r["title"]), explicit: explicit(r), ..Default::default() };
        let mut artists = Vec::new();
        for seg in segments(&r["longBylineText"]) {
            let t = seg_text(&seg);
            if let Some(a) = seg.iter().find(|x| page_type(x) == "MUSIC_PAGE_TYPE_ALBUM") {
                s.album = t;
                s.album_id = a["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().map(String::from);
            } else if (t.len() == 4 && t.chars().all(|c| c.is_ascii_digit())) || t.ends_with(" views") || t.ends_with(" plays") {
                // the year, or a video's view count
            } else if artists.is_empty() || seg.iter().any(|x| page_type(x) == "MUSIC_PAGE_TYPE_ARTIST") {
                artists.push(t);
            }
        }
        s.artist = artists.join(", ");
        s.duration = parse_time(&text(&r["lengthText"])).unwrap_or(0.0);
        s.cover = r["thumbnail"]["thumbnails"].as_array().and_then(|l| l.last()).and_then(|t| t["url"].as_str()).map(big_cover);
        if !s.title.is_empty() {
            out.push(s);
        }
    }
    out
}

/// Best YouTube Music song for "artist - title" (for playlist imports): prefers a duration
/// within a few seconds of the original, then the first result.
pub async fn best_match(http: &reqwest::Client, artist: &str, title: &str, duration: f64) -> Result<Option<Song>, String> {
    let songs = search_songs(http, &format!("{artist} {title}")).await?;
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let nt = norm(title);
    let score = |s: &Song| {
        let mut x = 0.0;
        if duration > 0.0 && s.duration > 0.0 {
            x += (s.duration - duration).abs().min(60.0);
        }
        let st = norm(&s.title);
        if !(st.contains(&nt) || nt.contains(&st)) {
            x += 30.0;
        }
        let a = norm(artist.split(',').next().unwrap_or(artist));
        if !a.is_empty() && !norm(&s.artist).contains(&a) {
            x += 20.0;
        }
        x
    };
    Ok(songs.into_iter().take(6).min_by(|a, b| score(a).partial_cmp(&score(b)).unwrap()).filter(|s| score(s) < 45.0))
}

fn urldecode(s: &str) -> String {
    s.replace("%3D", "=")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(vid: &str, title: &str, byline: Value, len: &str) -> Value {
        json!({"playlistPanelVideoRenderer": {"videoId": vid, "title": {"runs": [{"text": title}]}, "longBylineText": byline,
            "lengthText": {"runs": [{"text": len}]}, "thumbnail": {"thumbnails": [{"url": "https://lh3.googleusercontent.com/x=w60-h60"}]}}})
    }
    fn artist(name: &str) -> Value {
        json!({"text": name, "navigationEndpoint": {"browseEndpoint": {"browseEndpointContextSupportedConfigs":
            {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}})
    }

    #[test]
    fn a_radio_lists_each_song_once_without_the_seed() {
        let dot = json!({"text": " • "});
        let album = json!({"text": "Discovery", "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_x",
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ALBUM"}}}}});
        let v = json!({"contents": {"tabs": [{"queue": [
            item("seed0000000", "One More Time", json!({"runs": [artist("Daft Punk")]}), "5:20"),
            item("aaaaaaaaaaa", "Digital Love", json!({"runs": [artist("Daft Punk"), dot.clone(), album, dot.clone(), {"text": "2001"}]}), "4:58"),
            // wrapped, as YouTube Music sends some of them
            {"playlistPanelVideoWrapperRenderer": {"primaryRenderer":
                item("bbbbbbbbbbb", "Music Sounds Better", json!({"runs": [{"text": "Stardust"}, dot.clone(), {"text": "1.2M views"}]}), "4:21")}},
            item("aaaaaaaaaaa", "Digital Love", json!({"runs": [artist("Daft Punk")]}), "4:58"),
        ]}]}});
        let songs = parse_radio(&v, "seed0000000");
        let ids: Vec<&str> = songs.iter().map(|s| s.video_id.as_str()).collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
        assert_eq!((songs[0].artist.as_str(), songs[0].album.as_str(), songs[0].duration), ("Daft Punk", "Discovery", 298.0));
        assert_eq!(songs[0].album_id.as_deref(), Some("MPREb_x"));
        assert_eq!(songs[1].artist, "Stardust", "a channel without a page type still names the artist");
        assert!(songs[0].cover.as_deref().unwrap().ends_with("=w1200-h1200-l90-rj"));
    }

    /// Asks YouTube Music itself (network): `cargo test -- --ignored live_`. Run it when radios come back empty.
    #[tokio::test]
    #[ignore]
    async fn live_radio_answers_with_songs() {
        let http = reqwest::Client::builder().user_agent("Mozilla/5.0").build().unwrap();
        let songs = radio(&http, "FGBhQbmPwH8").await.unwrap();   // Daft Punk, One More Time
        assert!(songs.len() >= 10, "{} songs", songs.len());
        assert!(songs.iter().all(|s| s.video_id.len() == 11 && !s.title.is_empty() && s.video_id != "FGBhQbmPwH8"));
        assert!(songs.iter().filter(|s| !s.artist.is_empty() && s.duration > 0.0).count() * 10 >= songs.len() * 9, "{songs:#?}");
    }
}
