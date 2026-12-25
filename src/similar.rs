// What follows when a list runs out (`GET /api/similar`): songs like its last ones, by plain rules. The page adds them to
// its queue; nothing here changes anything.
//
//   * YouTube Music's radio for each of those songs, taken in turn. A song of it that is in the library plays from there,
//     also when the library has it from another source; any other streams.
//   * Then the library's own songs, best first: in one of those radios, by the same artist, heard in the same sitting on
//     at least two days, or by an artist those radios are full of.
//   * `library=1` (phones: a locked one may not stream from YouTube) sends library songs only, and when too few of them
//     are alike, liked and often played ones after them, so that the music goes on.
//   * Left out: songs the mixes put off (mixes.rs), and songs skipped early the last time they played, in the last week.
//     Songs heard in the last day come later.
// Guests get no picks made from the owner's plays or likes: those say something about the owner.
use crate::db::{self, Track};
use crate::mixes::{self, Heard};
use crate::{bad, dupes, ise, ok, ytm, App, Who, R};
use axum::extract::{Extension, Query, State};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

const DAY: i64 = 86400;
const SEEDS: usize = 3;
/// Plenty for the page to choose from: it leaves out what its queue already has.
const MAX_SONGS: usize = 100;
/// With fewer library songs alike than this, favourites come after them.
const FEW: usize = 15;
const SKIPPED_DAYS: i64 = 7;
/// Lengths further apart than this are different recordings (YouTube's are whole seconds, and videos have intros).
const SAME_LENGTH: f64 = 5.0;
/// A phone may be about to fall silent: better the library's songs now than the radio's later.
const RADIO_WAIT: Duration = Duration::from_secs(8);

#[derive(Deserialize)]
pub struct SimilarQ {
    /// the songs to go by, most important first: library ids, or `yt:<video id>`
    seeds: String,
    #[serde(default)]
    library: u8,
}

enum Seed {
    Library(Box<Track>),
    Video(String),
}

pub async fn similar(State(app): State<Arc<App>>, Extension(who): Extension<Who>, Query(q): Query<SimilarQ>) -> R {
    let tracks = app.db.all_tracks().await.map_err(ise)?;
    // each seed is a question to YouTube Music, and guests share a small budget of those
    let seeds: Vec<Seed> = q.seeds.split(',').filter_map(|s| match s.strip_prefix("yt:") {
        Some(v) => ytm::valid_id(v).then(|| Seed::Video(v.into())),
        None => s.parse().ok().and_then(|id: i64| tracks.iter().find(|t| t.id == id)).map(|t| Seed::Library(Box::new(t.clone()))),
    }).take(if who.guest { 1 } else { SEEDS }).collect();
    if seeds.is_empty() {
        return Err(bad("seeds: library ids or yt:<video id>, at least one that exists"));
    }
    let radios = futures_util::future::join_all(seeds.iter().map(|s| async {
        // no answer is no radio: the library's songs are still there
        tokio::time::timeout(RADIO_WAIT, radio(&app, s)).await.ok().flatten().unwrap_or_default()
    })).await;
    let now = db::now();
    let heard = if who.guest { None } else { Some(app.db.listening(now - mixes::LOOK_BACK_DAYS * DAY).await.map_err(ise)?.1) };
    let seeds: Vec<i64> = seeds.iter().filter_map(|s| match s {
        Seed::Library(t) => Some(t.id),
        Seed::Video(v) => tracks.iter().find(|t| t.source_id.as_deref().and_then(|s| s.strip_prefix("yt:")) == Some(v)).map(|t| t.id),
    }).collect();
    let songs: Vec<Value> = pick(&tracks, &seeds, &radios, heard.as_deref(), q.library != 0, now).into_iter().map(|p| match p {
        Pick::Library(id) => json!({"track_id": id}),
        Pick::Stream(s) => json!(s),
    }).collect();
    ok(json!({"songs": songs}))
}

async fn radio(app: &App, seed: &Seed) -> Option<Vec<ytm::Song>> {
    let vid = match seed {
        Seed::Video(v) => v.clone(),
        Seed::Library(t) => match t.source_id.as_deref().and_then(|s| s.strip_prefix("yt:")).filter(|v| ytm::valid_id(v)) {
            Some(v) => v.to_string(),
            None => ytm::best_match(&app.http, &t.artist, &t.title, t.duration).await.ok()??.video_id,
        },
    };
    ytm::radio(&app.http, &vid).await.ok()
}

#[derive(Debug, PartialEq)]
enum Pick<'a> {
    Library(i64),
    Stream(&'a ytm::Song),
}

/// The rules above. `heard` (oldest first) is None for a guest.
fn pick<'a>(tracks: &[Track], seeds: &[i64], radios: &'a [Vec<ytm::Song>], heard: Option<&[Heard]>, library_only: bool, now: i64) -> Vec<Pick<'a>> {
    let by_id: HashMap<i64, &Track> = tracks.iter().map(|t| (t.id, t)).collect();
    let by_source: HashMap<&str, i64> = tracks.iter().filter_map(|t| Some((t.source_id.as_deref()?.strip_prefix("yt:")?, t.id))).collect();
    let mut by_name: HashMap<String, Vec<&Track>> = HashMap::new();
    for t in tracks {
        if let Some(k) = dupes::key(&t.artist, &t.title) {
            by_name.entry(k).or_default().push(t);
        }
    }
    let in_library = |s: &ytm::Song| by_source.get(s.video_id.as_str()).copied().or_else(|| {
        let same = |t: &&&Track| s.duration <= 0.0 || (t.duration - s.duration).abs() <= SAME_LENGTH;
        by_name.get(&dupes::key(&s.artist, &s.title)?)?.iter().find(same).map(|t| t.id)
    });

    let mut plays: HashMap<i64, Vec<&Heard>> = HashMap::new();
    for h in heard.unwrap_or_default() {
        plays.entry(h.track).or_default().push(h);
    }
    let mut out: HashSet<i64> = plays.iter()
        .filter(|(_, p)| mixes::put_off(p) || p.last().is_some_and(|h| h.early_skip() && now - h.at < SKIPPED_DAYS * DAY))
        .map(|(id, _)| *id).collect();
    out.extend(seeds);

    // The radios, first songs first, each song once.
    let mut from_radio: Vec<Pick> = Vec::new();
    let (mut seen, mut seen_ids, mut artists) = (HashSet::new(), HashSet::new(), HashMap::<&str, usize>::new());
    for i in 0..radios.iter().map(Vec::len).max().unwrap_or(0) {
        for s in radios.iter().filter_map(|r| r.get(i)) {
            if !seen.insert(s.video_id.as_str()) {
                continue;
            }
            *artists.entry(mixes::first_artist(&s.artist)).or_default() += 1;
            match in_library(s) {
                Some(id) => {
                    if seen_ids.insert(id) && !out.contains(&id) {
                        from_radio.push(Pick::Library(id));
                    }
                }
                None => from_radio.push(Pick::Stream(s)),
            }
        }
    }

    let together = together(heard.unwrap_or_default(), seeds);
    let seed_artists: HashSet<&str> = seeds.iter().filter_map(|id| by_id.get(id)).flat_map(|t| t.artist.split(", ")).filter(|a| !a.is_empty()).collect();
    let mut scored: Vec<(f64, &Track)> = tracks.iter().filter(|t| !out.contains(&t.id)).filter_map(|t| {
        let mut score = 0.0;
        if seen_ids.contains(&t.id) {
            score += 6.0;
        }
        if t.artist.split(", ").any(|a| seed_artists.contains(a)) {
            score += 4.0;
        }
        score += 2.0 * together.get(&t.id).map_or(0, |days| days.len()).min(3) as f64;
        score += artists.get(mixes::first_artist(&t.artist)).copied().unwrap_or(0).min(3) as f64;
        (score > 0.0).then(|| (later_if_fresh(score + taste(t, heard), t, heard, now), t))
    }).collect();
    let mut alike = in_order(&mut scored);
    if library_only && alike.len() < FEW && heard.is_some() {
        let have: HashSet<i64> = alike.iter().copied().collect();
        let mut favourites: Vec<(f64, &Track)> = tracks.iter()
            .filter(|t| !out.contains(&t.id) && !have.contains(&t.id) && (t.liked || t.plays >= 3))
            .map(|t| (later_if_fresh(taste(t, heard), t, heard, now), t)).collect();
        alike.extend(in_order(&mut favourites));
    }

    let mut picks = if library_only { Vec::new() } else { from_radio };
    let have: HashSet<i64> = picks.iter().filter_map(|p| if let Pick::Library(id) = p { Some(*id) } else { None }).collect();
    picks.extend(alike.into_iter().filter(|id| !have.contains(id)).map(Pick::Library));
    picks.truncate(MAX_SONGS);
    picks
}

/// Less than one point of similarity: it only orders songs that are equally alike.
fn taste(t: &Track, heard: Option<&[Heard]>) -> f64 {
    if heard.is_none() { 0.0 } else { t.plays.clamp(0, 10) as f64 * 0.05 + if t.liked { 0.4 } else { 0.0 } }
}
fn later_if_fresh(score: f64, t: &Track, heard: Option<&[Heard]>, now: i64) -> f64 {
    if heard.is_some() && t.last_played.is_some_and(|at| now - at < DAY) { score * 0.3 } else { score }
}

/// The days on which a song was heard through within a sitting of one of the seeds. Once is chance, so two at least.
fn together(heard: &[Heard], seeds: &[i64]) -> HashMap<i64, BTreeSet<i64>> {
    let mut days: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for (i, seed) in heard.iter().enumerate().filter(|(_, h)| h.good() && seeds.contains(&h.track)) {
        let near = |h: &&Heard| (h.at - seed.at).abs() <= mixes::SITTING;
        for h in heard[..i].iter().rev().take_while(near).chain(heard[i + 1..].iter().take_while(near)).filter(|h| h.good()) {
            days.entry(h.track).or_default().insert(seed.at / DAY);
        }
    }
    days.retain(|_, d| d.len() >= 2);
    days
}

/// Best first, equal ones by id, but never a third song in a row by the same artist while there is another.
fn in_order(scored: &mut Vec<(f64, &Track)>) -> Vec<i64> {
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    scored.truncate(MAX_SONGS * 2);
    let mut out: Vec<&Track> = Vec::new();
    while !scored.is_empty() {
        let last = |n: usize| out.len().checked_sub(n).map(|i| mixes::first_artist(&out[i].artist));
        let tired = last(1).filter(|a| last(2) == Some(a));
        let i = scored.iter().position(|(_, t)| Some(mixes::first_artist(&t.artist)) != tired).unwrap_or(0);
        out.push(scored.remove(i).1);
    }
    out.iter().map(|t| t.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000;

    fn track(id: i64, artist: &str) -> Track {
        Track { id, title: format!("Song {id}"), artist: artist.into(), album: String::new(), album_artist: String::new(), track_no: None, year: None,
            duration: 200.0, path: String::new(), cover_path: None, cover: false, codec: "opus".into(), bitrate: None, sample_rate: None, size: 1,
            loudness: None, source: "youtube".into(), source_id: Some(format!("yt:library{id:04}")), liked: false, liked_at: 0, plays: 0,
            last_played: None, added_at: 0 }
    }
    fn song(video: &str, title: &str, artist: &str) -> ytm::Song {
        ytm::Song { video_id: video.into(), title: title.into(), artist: artist.into(), duration: 201.0, ..Default::default() }
    }
    fn play(track: i64, days_ago: i64, minute: i64, part: f64) -> Heard {
        Heard { track, at: NOW - days_ago * DAY + minute * 60, listened: 200.0 * part, duration: 200.0, skipped: part < 1.0 }
    }
    fn library(tracks: &[Track], seeds: &[i64], radios: &[Vec<ytm::Song>], heard: Option<&[Heard]>) -> Vec<i64> {
        pick(tracks, seeds, radios, heard, true, NOW).into_iter().map(|p| match p {
            Pick::Library(id) => id,
            Pick::Stream(s) => panic!("{s:?} is not in the library"),
        }).collect()
    }

    #[test]
    fn radios_take_turns_and_songs_in_the_library_play_from_it() {
        let tracks = [track(1, "Seed"), track(2, "B"), track(3, "C")];
        let radios = [
            vec![song("library0002", "Other name", "B"), song("streamed001", "New", "D"), song("another0001", "Song 1", "Seed")],
            vec![song("another0003", "Song 3 (feat. X)", "C, X"), song("streamed001", "New", "D"), song("streamed002", "Song 3", "Someone else")],
        ];
        let got = pick(&tracks, &[1], &radios, Some(&[]), false, NOW);
        assert_eq!(got, [Pick::Library(2), Pick::Library(3), Pick::Stream(&radios[0][1]), Pick::Stream(&radios[1][2])], "and the seed itself never follows");
    }

    #[test]
    fn a_phone_gets_library_songs_only_the_most_alike_first() {
        let mut tracks = vec![track(1, "Seed"), track(2, "Seed"), track(3, "Near"), track(4, "Far"), track(5, "InRadio"), track(6, "Company"), track(7, "Loved")];
        tracks[6].liked = true;
        let radios = [vec![song("library0005", "Song 5", "InRadio"), song("streamed001", "New", "Near"), song("streamed002", "Newer", "Near")]];
        let heard = [play(1, 5, 0, 1.0), play(6, 5, 4, 1.0), play(4, 5, 8, 1.0), play(1, 3, 0, 1.0), play(6, 3, 4, 1.0)];
        // 4 was heard with the seed once only
        assert_eq!(library(&tracks, &[1], &radios, Some(&heard)), [5, 2, 6, 3, 7]);
    }

    #[test]
    fn recently_skipped_songs_stay_out_whatever_they_are_like() {
        let tracks: Vec<Track> = (1..=5).map(|i| track(i, "Seed")).collect();
        let radios = [vec![song("library0002", "Song 2", "Seed")]];
        let heard = [
            play(4, 30, 0, 0.1), play(5, 20, 0, 0.1), // 4: once, a month ago
            play(5, 19, 0, 0.1), // put off, like in the mixes
            play(3, 3, 0, 0.1), play(3, 2, 0, 1.0), // heard through since
            play(2, 1, 0, 0.1),
        ];
        assert_eq!(library(&tracks, &[1], &radios, Some(&heard)), [3, 4]);
        assert_eq!(pick(&tracks, &[1], &radios, Some(&heard), false, NOW), [Pick::Library(3), Pick::Library(4)]);
    }

    #[test]
    fn guests_learn_nothing_of_the_owners_plays_and_likes() {
        let mut tracks = vec![track(1, "Seed"), track(2, "Seed"), track(3, "Seed"), track(4, "Other")];
        (tracks[2].liked, tracks[2].plays, tracks[1].last_played, tracks[3].liked) = (true, 9, Some(NOW - 60), true);
        assert_eq!(library(&tracks, &[1], &[], None), [2, 3]);
        assert_eq!(library(&tracks, &[1], &[], Some(&[])), [3, 2, 4], "the owner's own");
    }

    #[test]
    fn no_three_in_a_row_by_one_artist_while_there_is_another() {
        let mut tracks: Vec<Track> = (1..=5).map(|i| track(i, "Seed")).collect();
        tracks.push(track(6, "Near"));
        let radios = [vec![song("streamed001", "New", "Near")]];
        assert_eq!(library(&tracks, &[1], &radios, Some(&[])), [2, 3, 6, 4, 5]);
    }
}
