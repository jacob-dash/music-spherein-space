// Duplicate finder: the same song stored more than once (an upload and a download, two YouTube
// sources for one recording). Songs are grouped by main artist and title (case, punctuation and
// "feat." credits ignored) and by length within a few seconds, so a live or
// extended version with the same name is not a duplicate. The owner picks which copy to keep.
use crate::db::Track;
use std::collections::HashMap;

/// Lengths further apart than this are different recordings.
const SAME_LENGTH: f64 = 3.0;

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// A title without its featured-artist credit: "Song (feat. X)", "Song [ft. X]", "Song feat. X".
pub fn core_title(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut cut = title.len();
    for mark in ["(feat", "[feat", "(ft.", "[ft.", "(with ", " feat.", " ft. ", " featuring "] {
        if let Some(i) = lower.find(mark) {
            cut = cut.min(i);
        }
    }
    // byte offsets of the lowercase copy match the original only for ASCII; otherwise keep it all
    let core = if lower.len() == title.len() && title.is_char_boundary(cut) { &title[..cut] } else { title };
    norm(core)
}

/// Main artist and title, as the same song would have them anywhere.
pub fn key(artist: &str, title: &str) -> Option<String> {
    let artist = norm(artist.split(", ").next().unwrap_or(artist));
    let title = core_title(title);
    (!title.is_empty()).then(|| format!("{artist}\u{1}{title}"))
}

/// Groups of two or more tracks that look like the same recording, each group best copy first
/// (lossless, then higher bitrate, then most played), groups in title order.
pub fn groups(tracks: &[Track]) -> Vec<Vec<&Track>> {
    let mut by_key: HashMap<String, Vec<&Track>> = HashMap::new();
    for t in tracks {
        if let Some(k) = key(&t.artist, &t.title) {
            by_key.entry(k).or_default().push(t);
        }
    }
    let mut out = Vec::new();
    for (_, mut v) in by_key {
        if v.len() < 2 {
            continue;
        }
        v.sort_by(|a, b| a.duration.total_cmp(&b.duration));
        // runs of lengths each within SAME_LENGTH of the one before
        let mut run: Vec<&Track> = Vec::new();
        for t in v {
            if run.last().is_some_and(|p| t.duration - p.duration > SAME_LENGTH) {
                if run.len() > 1 {
                    out.push(std::mem::take(&mut run));
                } else {
                    run.clear();
                }
            }
            run.push(t);
        }
        if run.len() > 1 {
            out.push(run);
        }
    }
    for g in &mut out {
        g.sort_by(|a, b| rank(b).partial_cmp(&rank(a)).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id)));
    }
    out.sort_by(|a, b| a[0].title.to_lowercase().cmp(&b[0].title.to_lowercase()).then(a[0].id.cmp(&b[0].id)));
    out
}

fn lossless(codec: &str) -> bool {
    matches!(codec, "flac" | "alac" | "wavpack" | "ape") || codec.starts_with("pcm_")
}

/// Which copy to keep by default: lossless first, then bitrate, then plays.
fn rank(t: &Track) -> (u8, i64, i64) {
    (lossless(&t.codec) as u8, t.bitrate.unwrap_or(0), t.plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, artist: &str, title: &str, duration: f64, codec: &str, bitrate: i64) -> Track {
        Track {
            id, title: title.into(), artist: artist.into(), album: String::new(), album_artist: String::new(), track_no: None, year: None,
            duration, path: String::new(), cover_path: None, cover: false, codec: codec.into(), bitrate: Some(bitrate), sample_rate: None,
            size: 0, loudness: None, source: String::new(), source_id: None, liked: false, liked_at: 0, plays: 0, last_played: None, added_at: 0,
        }
    }

    #[test]
    fn featured_credits_are_not_part_of_the_title() {
        assert_eq!(core_title("Get Lucky (feat. Pharrell Williams)"), "getlucky");
        assert_eq!(core_title("Get Lucky ft. Pharrell"), "getlucky");
        assert_eq!(core_title("Get Lucky"), "getlucky");
        assert_eq!(core_title("Señorita (feat. X)"), "señorita");
        // lowercasing changes the length here, so offsets don't line up: the title is kept whole
        assert!(core_title("İstanbul (feat. X)").ends_with("stanbulfeatx"));
    }

    #[test]
    fn same_song_same_length_is_a_duplicate_and_the_best_copy_comes_first() {
        let tracks = vec![
            t(1, "Daft Punk", "One More Time", 320.0, "opus", 140_000),
            t(2, "Daft Punk, Romanthony", "One More Time", 321.5, "flac", 900_000),
            t(3, "Daft Punk", "One More Time (Live)", 600.0, "opus", 140_000),
            t(4, "Daft Punk", "one more time", 400.0, "opus", 140_000),   // an extended mix: other length
            t(5, "Daft Punk", "Aerodynamic", 212.0, "opus", 140_000),
            t(6, "Daft Punk", "Aerodynamic", 213.0, "opus", 160_000),
        ];
        let g: Vec<Vec<i64>> = groups(&tracks).iter().map(|g| g.iter().map(|t| t.id).collect()).collect();
        assert_eq!(g, vec![vec![6, 5], vec![2, 1]]);
    }
}
