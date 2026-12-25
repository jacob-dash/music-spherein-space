// Mixes: lists of songs picked from what was really played (the `plays` table, plus the older play counts), by the
// plain rules below. No model, no outside service, nothing random: the same history gives the same mix, and every
// song carries the reason it was picked (`why`), which the page shows beside it.
//
// The rules, in words:
//   * A play is GOOD when most of the song was heard (HEARD_ENOUGH), and an EARLY SKIP when the listener moved on
//     before half of it. Anything between says nothing either way.
//   * A song whose last three plays hold two early skips is PUT OFF: it is in no mix until it is heard through again.
//   * On repeat:     good plays in the last 30 days, the newer the heavier (a play loses half its weight in 14 days).
//                    At least two, so one evening's list isn't a habit.
//   * Rediscover:    songs once liked or played often, not heard for 60 days. Hearing one takes it out again, so the
//                    mix moves on by itself. Works from the old counters too, so it has songs from the first day.
//   * With <artist>: for the artists heard most in the last 90 days: their songs, and other artists' songs heard in
//                    the same sitting (within 45 minutes) on at least two different days. Once is chance, twice a habit.
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

const DAY: i64 = 86400;
const HEARD_ENOUGH: f64 = 0.8;
const HALF_LIFE_DAYS: f64 = 14.0;
const REPEAT_DAYS: i64 = 30;
const ARTIST_DAYS: i64 = 90;
const FORGOTTEN_DAYS: i64 = 60;
const OFTEN: i64 = 3;
pub const SITTING: i64 = 45 * 60;
const ARTIST_MIXES: usize = 3;
/// A mix shorter than this isn't one.
const MIN_SONGS: usize = 5;
const MAX_SONGS: usize = 30;
/// How far back plays are read (the longest look-back above, and a margin for the "last three plays").
pub const LOOK_BACK_DAYS: i64 = 180;

pub struct Song {
    pub id: i64,
    pub artist: String,
    pub liked: bool,
    pub plays: i64,
    pub last_played: Option<i64>,
}
/// One play. `mixes` takes them oldest first.
#[derive(Clone)]
pub struct Heard {
    pub track: i64,
    pub at: i64,
    pub listened: f64,
    pub duration: f64,
    pub skipped: bool,
}
impl Heard {
    pub fn good(&self) -> bool {
        self.listened >= self.duration * HEARD_ENOUGH
    }
    pub fn early_skip(&self) -> bool {
        self.skipped && self.listened < self.duration / 2.0
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Pick {
    pub id: i64,
    pub why: String,
}
#[derive(Serialize, Debug)]
pub struct Mix {
    pub key: String,
    pub name: String,
    pub note: String,
    pub songs: Vec<Pick>,
}

/// A song's plays, oldest first, that hold two early skips among the last three.
pub fn put_off(plays: &[&Heard]) -> bool {
    plays.iter().rev().take(3).filter(|h| h.early_skip()).count() >= 2
}

/// The artist a song counts for: the first one named.
pub fn first_artist(s: &str) -> &str {
    s.split(", ").next().unwrap_or(s)
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

fn long_ago(secs: i64) -> String {
    match secs / DAY {
        d if d < 365 => format!("{} months", d / 30),
        d if d < 730 => "over a year".into(),
        d => format!("over {} years", d / 365),
    }
}

/// Highest score first; equal scores by id, so the order never flickers.
fn finish(key: &str, name: String, note: &str, mut scored: Vec<(f64, Pick)>) -> Option<Mix> {
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    scored.truncate(MAX_SONGS);
    (scored.len() >= MIN_SONGS).then(|| Mix { key: key.into(), name, note: note.into(), songs: scored.into_iter().map(|s| s.1).collect() })
}

pub fn mixes(songs: &[Song], heard: &[Heard], now: i64) -> Vec<Mix> {
    let by_id: HashMap<i64, &Song> = songs.iter().map(|s| (s.id, s)).collect();
    let mut plays: HashMap<i64, Vec<&Heard>> = HashMap::new();
    for h in heard.iter().filter(|h| by_id.contains_key(&h.track)) {
        plays.entry(h.track).or_default().push(h);
    }
    let put_off: HashSet<i64> =
        plays.iter().filter(|(_, p)| put_off(p)).map(|(id, _)| *id).collect();
    let weight = |h: &Heard| 0.5f64.powf((now - h.at).max(0) as f64 / DAY as f64 / HALF_LIFE_DAYS);
    let good_since = |id: i64, days: i64| -> Vec<&Heard> {
        plays.get(&id).into_iter().flatten().copied().filter(|h| h.good() && h.at > now - days * DAY).collect()
    };
    let mut out = Vec::new();

    let repeat = songs.iter().filter(|s| !put_off.contains(&s.id)).filter_map(|s| {
        let good = good_since(s.id, REPEAT_DAYS);
        (good.len() >= 2).then(|| {
            let score = good.iter().map(|h| weight(h)).sum();
            (score, Pick { id: s.id, why: format!("Heard {} in the last {REPEAT_DAYS} days", times(good.len())) })
        })
    });
    out.extend(finish("repeat", "On repeat".into(), "What you keep coming back to this month", repeat.collect()));

    let forgotten = songs.iter().filter(|s| !put_off.contains(&s.id)).filter_map(|s| {
        // never played is not forgotten
        let gap = now - s.last_played?;
        if gap < FORGOTTEN_DAYS * DAY || !(s.liked || s.plays >= OFTEN) {
            return None;
        }
        let was = match (s.liked, s.plays) {
            (true, 0..=1) => "Liked".to_string(),
            (true, n) => format!("Liked, played {n} times"),
            (false, n) => format!("Played {n} times"),
        };
        // a like is worth as much as being played OFTEN
        let score = (s.plays + if s.liked { OFTEN } else { 0 }) as f64;
        Some((score, Pick { id: s.id, why: format!("{was}, not for {}", long_ago(gap)) }))
    });
    out.extend(finish("rediscover", "Rediscover".into(), "Favourites you haven't played for a while", forgotten.collect()));

    let mut artists: HashMap<&str, f64> = HashMap::new();
    for s in songs {
        let score: f64 = good_since(s.id, ARTIST_DAYS).iter().map(|h| weight(h)).sum();
        let name = first_artist(&s.artist);
        if score > 0.0 && !name.is_empty() {
            *artists.entry(name).or_default() += score;
        }
    }
    let mut artists: Vec<(&str, f64)> = artists.into_iter().collect();
    artists.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    for (artist, _) in artists.into_iter().take(ARTIST_MIXES) {
        let theirs = |id: i64| by_id.get(&id).is_some_and(|s| s.artist.split(", ").any(|a| a == artist));
        // The days on which another artist's song was heard through within a sitting of one of theirs. `heard` is in
        // time order, so only the neighbours inside the window are looked at.
        let mut days: HashMap<i64, BTreeSet<i64>> = HashMap::new();
        for (i, seed) in heard.iter().enumerate().filter(|(_, h)| h.good() && theirs(h.track)) {
            let near = |h: &&Heard| (h.at - seed.at).abs() <= SITTING;
            for h in heard[..i].iter().rev().take_while(near).chain(heard[i + 1..].iter().take_while(near)) {
                if h.good() && by_id.contains_key(&h.track) && !theirs(h.track) {
                    days.entry(h.track).or_default().insert(seed.at / DAY);
                }
            }
        }
        let others: Vec<(f64, Pick)> = days.into_iter().filter(|(id, d)| d.len() >= 2 && !put_off.contains(id))
            .map(|(id, d)| (d.len() as f64, Pick { id, why: format!("Heard alongside {artist} on {} days", d.len()) })).collect();
        // without company it would only be the artist's own page
        if others.len() < 2 {
            continue;
        }
        let own = songs.iter().filter(|s| theirs(s.id) && !put_off.contains(&s.id)).map(|s| {
            let good = good_since(s.id, ARTIST_DAYS);
            let why = if good.is_empty() { format!("By {artist}") } else { format!("By {artist}, heard {} lately", times(good.len())) };
            (1.0 + good.iter().map(|h| weight(h)).sum::<f64>(), Pick { id: s.id, why })
        });
        out.extend(finish(&format!("with:{artist}"), format!("With {artist}"), "Their songs, and what you play around them", own.chain(others).collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000;

    fn song(id: i64, artist: &str) -> Song {
        Song { id, artist: artist.into(), liked: false, plays: 0, last_played: None }
    }
    fn play(track: i64, days_ago: i64, minute: i64, part: f64) -> Heard {
        Heard { track, at: NOW - days_ago * DAY + minute * 60, listened: 200.0 * part, duration: 200.0, skipped: part < 1.0 }
    }
    fn mix(songs: &[Song], heard: &[Heard], key: &str) -> Option<Mix> {
        let mut heard = heard.to_vec();
        heard.sort_by_key(|h| h.at);
        mixes(songs, &heard, NOW).into_iter().find(|m| m.key == key)
    }
    fn ids(m: &Mix) -> Vec<i64> {
        m.songs.iter().map(|p| p.id).collect()
    }

    #[test]
    fn on_repeat_needs_two_good_plays_and_puts_newer_ones_first() {
        let songs: Vec<Song> = (1..=8).map(|i| song(i, "A")).collect();
        let mut heard = Vec::new();
        for id in 1..=5 {
            heard.extend([play(id, 20 - id, 0, 1.0), play(id, 20 - id, 10, 0.9)]);
        }
        heard.push(play(6, 1, 0, 1.0)); // only once
        heard.extend([play(7, 1, 0, 0.6), play(7, 2, 0, 0.6)]); // never most of it
        heard.extend([play(8, 40, 0, 1.0), play(8, 41, 0, 1.0)]); // too long ago
        let m = mix(&songs, &heard, "repeat").unwrap();
        assert_eq!(ids(&m), [5, 4, 3, 2, 1]);
        assert_eq!(m.songs[0].why, "Heard twice in the last 30 days");
    }

    #[test]
    fn a_song_skipped_early_twice_is_left_out_until_heard_through() {
        let songs: Vec<Song> = (1..=6).map(|i| song(i, "A")).collect();
        let mut heard: Vec<Heard> = (1..=6).flat_map(|id| [play(id, 9, id, 1.0), play(id, 8, id, 1.0)]).collect();
        heard.extend([play(6, 3, 0, 0.1), play(6, 2, 0, 0.1)]);
        assert_eq!(ids(&mix(&songs, &heard, "repeat").unwrap()), [5, 4, 3, 2, 1]);
        heard.extend([play(6, 1, 0, 1.0), play(6, 1, 9, 1.0)]);
        assert!(ids(&mix(&songs, &heard, "repeat").unwrap()).contains(&6));
    }

    #[test]
    fn rediscover_takes_old_favourites_from_the_counters_alone() {
        let old = Some(NOW - 130 * DAY);
        let mut songs: Vec<Song> = (1..=5).map(|i| Song { plays: 2 + i, last_played: old, ..song(i, "A") }).collect();
        songs.push(Song { liked: true, plays: 9, last_played: old, ..song(6, "A") });
        songs.push(Song { plays: 50, last_played: Some(NOW - DAY), ..song(7, "A") }); // heard yesterday
        songs.push(Song { plays: 2, last_played: old, ..song(8, "A") }); // never a favourite
        songs.push(Song { liked: true, ..song(9, "A") }); // never played: not forgotten
        let m = mix(&songs, &[], "rediscover").unwrap();
        assert_eq!(ids(&m), [6, 5, 4, 3, 2, 1]);
        assert_eq!(m.songs[0].why, "Liked, played 9 times, not for 4 months");
    }

    #[test]
    fn an_artists_mix_takes_what_is_heard_in_the_same_sitting_on_two_days() {
        let mut songs: Vec<Song> = (1..=3).map(|i| song(i, "Seed, Guest")).collect();
        songs.extend((4..=7).map(|i| song(i, "Other")));
        let mut heard = Vec::new();
        for day in [3, 5, 7] {
            heard.extend([play(1, day, 0, 1.0), play(2, day, 4, 1.0), play(4, day, 8, 1.0), play(5, day, 12, 1.0)]);
        }
        heard.push(play(6, 3, 16, 1.0)); // one day only
        heard.extend([play(7, 3, 300, 1.0), play(7, 5, 300, 1.0)]); // hours later
        let m = mix(&songs, &heard, "with:Seed").unwrap();
        let mut got = ids(&m);
        got.sort();
        assert_eq!(got, [1, 2, 3, 4, 5]);
        assert_eq!(m.songs.iter().find(|p| p.id == 4).unwrap().why, "Heard alongside Seed on 3 days");
        assert_eq!(m.songs.iter().find(|p| p.id == 3).unwrap().why, "By Seed");
    }

    #[test]
    fn no_history_makes_no_mix() {
        assert!(mixes(&[], &[], NOW).is_empty());
        assert!(mixes(&[song(1, "A")], &[play(99, 1, 0, 1.0), play(1, 1, 0, 1.0)], NOW).is_empty());
    }
}
