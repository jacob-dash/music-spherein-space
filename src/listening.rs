// What was listened to, and where: play events (sent by the page, also later for plays made offline), the look back
// and the mixes made from them, and the one queue that moves between devices. All of it is the owner's: the guard
// refuses guests every route here (guest_may, owner_reads).
use crate::{bad, db, err, ise, mixes, ok, App, R};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// Plays taken from one request; the page sends its backlog in batches of this many at most.
const MAX_PLAYS: usize = 200;
/// A play made offline may arrive this many seconds later.
const MAX_AGE: f64 = 400.0 * 86400.0;

fn short(s: &str, max: usize) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}
/// An id the page made up: a UUID, or two of them around a dot.
fn good_id(s: &str) -> bool {
    (8..=80).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

#[derive(Deserialize)]
pub struct PlaysBody {
    device_id: String,
    device: String,
    plays: Vec<Value>,
}
#[derive(Deserialize)]
struct PlayIn {
    id: String,
    track_id: i64,
    /// seconds since it started, by the page's clock (so a device with a wrong clock still lands at the right time)
    age: f64,
    listened: f64,
    outcome: String,
}

/// Stores plays. The same play may come again (a retry, or an update while it goes on): it is one row, and counts
/// once. A play that makes no sense, or of a song deleted since, is dropped: refusing it would hold up the rest.
pub async fn plays_add(State(app): State<Arc<App>>, Json(b): Json<PlaysBody>) -> R {
    if b.plays.len() > MAX_PLAYS {
        return Err(bad(format!("at most {MAX_PLAYS} plays at once")));
    }
    if !good_id(&b.device_id) {
        return Err(bad("device_id must be 8 to 80 letters, digits, dots or dashes"));
    }
    let now = db::now();
    let plays: Vec<db::Play> = b.plays.into_iter().filter_map(|v| serde_json::from_value::<PlayIn>(v).ok())
        .filter(|p| good_id(&p.id) && ["finished", "skipped", "stopped"].contains(&p.outcome.as_str()))
        .map(|p| {
            let age = p.age.clamp(0.0, MAX_AGE);
            // nobody has heard more of it than the time since it started
            db::Play { id: p.id, track_id: p.track_id, started_at: now - age as i64, listened: p.listened.clamp(0.0, age + 1.0), outcome: p.outcome }
        }).collect();
    let stored = app.db.record_plays(&b.device_id, &short(&b.device, 60), &plays).await.map_err(ise)?;
    ok(json!({"stored": stored}))
}

#[derive(Deserialize)]
pub struct HistoryQ {
    before: Option<i64>,
    before_id: Option<String>,
}
/// The plays, newest first, a page at a time (`before` and `before_id`: the last one already shown).
pub async fn history(State(app): State<Arc<App>>, Query(q): Query<HistoryQ>) -> R {
    const PAGE: usize = 100;
    let mut list = app.db.history(q.before.unwrap_or(i64::MAX), q.before_id.as_deref().unwrap_or(""), PAGE as i64 + 1).await.map_err(ise)?;
    let more = list.len() > PAGE;
    list.truncate(PAGE);
    ok(json!({"plays": list, "more": more}))
}

#[derive(Deserialize)]
pub struct LookBackQ {
    days: Option<i64>,
}
/// Totals, top songs and top artists of the last `days` days (0 or none: everything).
pub async fn look_back(State(app): State<Arc<App>>, Query(q): Query<LookBackQ>) -> R {
    let from = match q.days.unwrap_or(0) {
        d if d <= 0 => 0,
        d => db::now() - d.min(36500) * 86400,
    };
    ok(app.db.look_back(from).await.map_err(ise)?)
}

pub async fn mixes_get(State(app): State<Arc<App>>) -> R {
    let now = db::now();
    let (songs, heard) = app.db.listening(now - mixes::LOOK_BACK_DAYS * 86400).await.map_err(ise)?;
    ok(json!({"mixes": mixes::mixes(&songs, &heard, now)}))
}

// ----------------------------------------------- one queue, many devices ----
// The server keeps one queue, and one device holds it. Only the holder's saves are taken. It changes hands in two ways:
//   take   "Continue here" pressed on another device: always, at once. The device it was taken from learns that at its
//          next save (`taken_from`) and pauses.
//   claim  another device that starts playing saves its own queue: taken only when the holder isn't playing (paused, or
//          silent for LEASE). While the holder plays, the claim is refused and that device keeps its queue to itself.
// A song continued elsewhere is two plays, one per device: each is a true record of what was heard where.
// So no device ever has its queue changed, or is stopped, without someone pressing the button for it. A save says which
// `epoch` (change of hands) its page knows of: a device it was taken from can't claim it back before it has heard. `taken_from` keeps the last few
// of them, as the queue may move on again before one of them asks.

/// A holder that plays saves every 10 s or so; one silent for longer than this doesn't play any more.
pub const LEASE: i64 = 45;

pub struct Playback {
    pub device: String,
    pub name: String,
    pub taken_from: Vec<String>,
    pub epoch: i64,
    pub queue: Option<Value>,
    pub title: String,
    pub artist: String,
    pub pos: f64,
    pub playing: bool,
    pub updated_at: i64,
}
impl Playback {
    fn alive(&self, now: i64) -> bool {
        self.playing && now - self.updated_at < LEASE
    }
    /// Whether `device`, whose page knows of the change of hands `epoch`, may save: it holds the queue, or nobody is
    /// using it and it isn't still playing on after a takeover it hasn't heard of.
    pub fn open_to(&self, device: &str, epoch: i64, now: i64) -> bool {
        let unaware = epoch < self.epoch && self.taken_from.iter().any(|d| d == device);
        self.device == device || !(self.alive(now) || unaware)
    }
    /// `taken_from` once `device` has the queue, taken by the button or claimed.
    pub fn taken_from_after(&self, device: &str, taken: bool) -> Vec<String> {
        const KEPT: usize = 8;
        let mut v: Vec<String> = self.taken_from.iter().filter(|d| *d != device && (!taken || **d != self.device)).cloned().collect();
        if taken && !self.device.is_empty() {
            v.push(self.device.clone());
        }
        v.split_off(v.len().saturating_sub(KEPT))
    }
    /// Where the song is by now.
    pub fn place(&self, now: i64) -> f64 {
        self.pos + if self.alive(now) { (now - self.updated_at).max(0) as f64 } else { 0.0 }
    }
    fn view(&self, now: i64, queue: bool) -> Value {
        if self.device.is_empty() {
            return Value::Null;
        }
        let mut v = json!({"device": self.device, "name": self.name, "taken_from": self.taken_from, "epoch": self.epoch, "title": self.title,
            "artist": self.artist, "playing": self.alive(now), "pos": self.place(now), "age": now - self.updated_at});
        if queue {
            v["queue"] = json!(self.queue);
        }
        v
    }
}

pub async fn session_get(State(app): State<Arc<App>>) -> R {
    ok(json!({"session": app.db.playback().await.map_err(ise)?.view(db::now(), false)}))
}

#[derive(Deserialize)]
pub struct SessionPut {
    device: String,
    #[serde(default)]
    name: String,
    /// left out while only the position moves
    queue: Option<Value>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    pos: f64,
    playing: bool,
    /// the last change of hands this page knows of
    #[serde(default)]
    epoch: i64,
}
/// The holder's save, or a claim. `held` says whether it was taken; `need_queue`: it would be, with the queue in it.
pub async fn session_put(State(app): State<Arc<App>>, Json(b): Json<SessionPut>) -> R {
    if !good_id(&b.device) {
        return Err(bad("device must be 8 to 80 letters, digits, dots or dashes"));
    }
    if b.queue.as_ref().is_some_and(|q| !q.is_object()) {
        return Err(bad("queue must be an object"));
    }
    let now = db::now();
    let save = Playback {
        device: b.device, name: short(&b.name, 60), taken_from: Vec::new(), epoch: b.epoch, queue: b.queue, title: short(&b.title, 300),
        artist: short(&b.artist, 300), pos: b.pos.clamp(0.0, 1e6), playing: b.playing, updated_at: now,
    };
    let (held, need_queue, cur) = app.db.save_playback(&save).await.map_err(ise)?;
    ok(json!({"held": held, "need_queue": need_queue, "session": cur.view(now, false)}))
}

#[derive(Deserialize)]
pub struct SessionTake {
    device: String,
    #[serde(default)]
    name: String,
}
/// "Continue here": the queue and the place in it, now this device's.
pub async fn session_take(State(app): State<Arc<App>>, Json(b): Json<SessionTake>) -> R {
    if !good_id(&b.device) {
        return Err(bad("device must be 8 to 80 letters, digits, dots or dashes"));
    }
    let now = db::now();
    match app.db.take_playback(&b.device, &short(&b.name, 60), now).await.map_err(ise)? {
        Some(p) => ok(json!({"session": p.view(now, true)})),
        None => Err(err(StatusCode::NOT_FOUND, "nothing to continue")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(playing: bool, updated_at: i64) -> Playback {
        Playback { device: "phone-01".into(), name: "Phone".into(), taken_from: Vec::new(), epoch: 3, queue: None, title: String::new(),
            artist: String::new(), pos: 60.0, playing, updated_at }
    }

    #[test]
    fn a_playing_holder_keeps_the_queue_until_it_pauses_or_falls_silent() {
        let p = held(true, 1000);
        assert!(!p.open_to("desk-001", 3, 1010) && p.open_to("phone-01", 0, 1010));
        assert!(p.open_to("desk-001", 0, 1000 + LEASE), "silent too long");
        assert!(held(false, 1000).open_to("desk-001", 0, 1001), "paused");
    }

    #[test]
    fn a_device_hears_of_a_takeover_before_it_can_claim_the_queue_back() {
        let p = Playback { taken_from: vec!["desk-001".into()], ..held(false, 1000) };
        assert!(!p.open_to("desk-001", 2, 1001), "it still plays on, unaware");
        assert!(p.open_to("desk-001", 3, 1001), "it knows, and someone pressed play there");
        assert!(p.open_to("tablet-1", 0, 1001));
    }

    #[test]
    fn the_place_moves_on_only_while_it_plays() {
        assert_eq!(held(true, 1000).place(1008), 68.0);
        assert_eq!(held(false, 1000).place(1008), 60.0);
        assert_eq!(held(true, 1000).place(5000), 60.0, "a holder that vanished stopped where it last said");
    }

    #[test]
    fn made_up_ids_are_checked() {
        assert!(good_id("3b241101-e2bb-4255-8caf-4136c566a962.7f"));
        for s in ["", "short", "has space in it", "quote'quote'", &"x".repeat(81)] {
            assert!(!good_id(s), "{s}");
        }
    }
}
