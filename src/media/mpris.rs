//! Linux (and BSD): players that show media controls over D-Bus (MPRIS): browsers, Spotify,
//! VLC, mpv, Rhythmbox... The player that started playing last wins; if none plays, the one
//! paused last.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type as MsgType;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zbus::MatchRule;

use crate::model::{decode_covers, Covers, seek_target, AppEvent, MediaCmd, MediaInfo, Tx, SEEK_CHECK};

const MPRIS: &str = "org.mpris.MediaPlayer2";
const MPATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPS: &str = "org.freedesktop.DBus.Properties";

enum Ev {
    Props(String, HashMap<String, OwnedValue>),
    Owner(String, String),
    Seeked(String, i64),
    Art(String, Option<Covers>),
    Cmd(MediaCmd),
}

#[derive(Default)]
struct Player {
    owner: String,
    status: String,
    title: String,
    artist: Vec<String>,
    album: String,
    length_us: i64,
    track: Option<OwnedObjectPath>,
    art_url: Option<String>,
    since: Option<Instant>, // when it last started playing
    can_next: bool,
    can_prev: bool,
    can_seek: bool,
}

fn as_str(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        Value::Value(b) => as_str(b),
        _ => None,
    }
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::I64(x) => Some(*x),
        Value::U64(x) => Some(*x as i64),
        Value::I32(x) => Some(*x as i64),
        Value::U32(x) => Some(*x as i64),
        Value::F64(x) => Some(*x as i64),
        Value::Value(b) => as_i64(b),
        _ => None,
    }
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Value(b) => as_bool(b),
        _ => None,
    }
}

fn as_strs(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(as_str).collect(),
        Value::Value(b) => as_strs(b),
        other => as_str(other).into_iter().collect(),
    }
}

fn dict(v: &Value) -> HashMap<String, OwnedValue> {
    match v {
        Value::Dict(d) => d
            .iter()
            .filter_map(|(k, v)| Some((as_str(k)?, v.try_to_owned().ok()?)))
            .collect(),
        Value::Value(b) => dict(b),
        _ => HashMap::new(),
    }
}

/// Watch one kind of signal on a thread of its own and hand it over as `Ev`s.
fn watch(conn: &Connection, rule: MatchRule<'static>, tx: Sender<Ev>, f: fn(&zbus::Message) -> Option<Ev>) {
    let Ok(iter) = MessageIterator::for_match_rule(rule, conn, Some(64)) else { return };
    std::thread::Builder::new()
        .name("mpris-watch".into())
        .spawn(move || {
            for msg in iter.flatten() {
                if let Some(ev) = f(&msg) {
                    if tx.send(ev).is_err() {
                        return;
                    }
                }
            }
        })
        .ok();
}

fn sender(msg: &zbus::Message) -> Option<String> {
    msg.header().sender().map(|s| s.to_string())
}

pub fn start(tx: Tx) -> Option<Sender<MediaCmd>> {
    let conn = Connection::session().map_err(|e| eprintln!("creative-island: no D-Bus session: {e}")).ok()?;
    start_on(conn, Box::new(move |m| tx.send_event(AppEvent::Media(m)).is_ok()))
}

/// Tells the window what is playing. False once the window is gone.
type Tell = Box<dyn Fn(Option<MediaInfo>) -> bool + Send>;

fn start_on(conn: Connection, tell: Tell) -> Option<Sender<MediaCmd>> {
    let (etx, erx) = channel::<Ev>();

    let rule = MatchRule::builder().msg_type(MsgType::Signal).interface(PROPS).ok()?
        .member("PropertiesChanged").ok()?.path(MPATH).ok()?.arg(0, PLAYER).ok()?.build();
    watch(&conn, rule, etx.clone(), |m| {
        let (_, changed, _) = m.body().deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>().ok()?;
        Some(Ev::Props(sender(m)?, changed))
    });
    let rule = MatchRule::builder().msg_type(MsgType::Signal).sender("org.freedesktop.DBus").ok()?
        .interface("org.freedesktop.DBus").ok()?.member("NameOwnerChanged").ok()?
        .arg0ns(MPRIS).ok()?.build();
    watch(&conn, rule, etx.clone(), |m| {
        let (name, _old, new) = m.body().deserialize::<(String, String, String)>().ok()?;
        name.starts_with(&format!("{MPRIS}.")).then_some(Ev::Owner(name, new))
    });
    let rule = MatchRule::builder().msg_type(MsgType::Signal).interface(PLAYER).ok()?
        .member("Seeked").ok()?.path(MPATH).ok()?.build();
    watch(&conn, rule, etx.clone(), |m| Some(Ev::Seeked(sender(m)?, m.body().deserialize::<i64>().ok()?)));

    // the media commands from the window, passed on to the same loop
    let (ctx, crx) = channel::<MediaCmd>();
    let e2 = etx.clone();
    std::thread::Builder::new().name("mpris-cmd".into()).spawn(move || {
        for c in crx {
            if e2.send(Ev::Cmd(c)).is_err() {
                return;
            }
        }
    }).ok()?;

    std::thread::Builder::new()
        .name("mpris".into())
        .spawn(move || Mpris { conn, tell, etx, players: Vec::new(), art: HashMap::new(), position: (0, Instant::now()), last: None, check: None }.run(erx))
        .ok()?;
    Some(ctx)
}

struct Mpris {
    conn: Connection,
    tell: Tell,
    etx: Sender<Ev>,
    players: Vec<(String, Player)>, // well-known name -> player, in the order they came
    art: HashMap<String, Option<Covers>>,
    position: (i64, Instant), // (µs, when read)
    last: Option<MediaInfo>,
    check: Option<Instant>, // when to look where a seek has led
}

impl Mpris {
    fn run(mut self, erx: Receiver<Ev>) {
        if let Ok(reply) = self.conn.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"), "ListNames", &()) {
            let names: Vec<String> = reply.body().deserialize().unwrap_or_default();
            for n in names.into_iter().filter(|n| n.starts_with(&format!("{MPRIS}."))) {
                self.add(&n);
            }
        }
        self.publish();
        loop {
            if self.check.is_some_and(|t| t <= Instant::now()) {
                self.check = None;
                self.read_position();
                self.last = None; // the window shows where it asked to go: tell it in any case
                if !self.publish() {
                    return;
                }
            }
            let second = Duration::from_secs(1);
            let wait = self.check.map_or(second, |t| t.saturating_duration_since(Instant::now()).min(second));
            let Ok(ev) = erx.recv_timeout(wait) else {
                // past the end while playing: the track looped or moved on without a word
                if self.last.as_ref().is_some_and(|m| {
                    m.playing && m.length > 0.0 && m.position + m.position_at.elapsed().as_secs_f64() > m.length + 1.0
                }) {
                    self.read_position();
                    if !self.publish() {
                        return;
                    }
                }
                continue;
            };
            match ev {
                Ev::Props(sender, changed) => {
                    let names: Vec<String> = self.players.iter()
                        .filter(|(_, p)| p.owner == sender).map(|(n, _)| n.clone()).collect();
                    for n in names {
                        self.update(&n, &changed);
                    }
                }
                Ev::Owner(name, new) => {
                    if new.is_empty() {
                        self.players.retain(|(n, _)| *n != name);
                    } else {
                        self.add(&name);
                    }
                }
                Ev::Seeked(sender, us) => {
                    if let Some(cur) = self.current() {
                        if self.players.iter().any(|(n, p)| *n == cur && p.owner == sender) {
                            self.position = (us, Instant::now());
                        }
                    }
                }
                Ev::Art(url, pm) => {
                    self.art.insert(url, pm);
                }
                Ev::Cmd(MediaCmd::Refresh) => self.read_position(),
                Ev::Cmd(MediaCmd::Seek(to)) => self.seek(to),
                Ev::Cmd(c) => {
                    if let Some(cur) = self.current() {
                        let method = match c {
                            MediaCmd::PlayPause => "PlayPause",
                            MediaCmd::Next => "Next",
                            MediaCmd::Previous => "Previous",
                            MediaCmd::Seek(_) | MediaCmd::Refresh => unreachable!(),
                        };
                        let _ = self.conn.call_method(Some(cur.as_str()), MPATH, Some(PLAYER), method, &());
                    }
                }
            }
            if !self.publish() {
                return;
            }
        }
    }

    fn seek(&mut self, to: f64) {
        let Some(cur) = self.current() else { return };
        let Some((_, p)) = self.players.iter().find(|(n, _)| *n == cur) else { return };
        let to = (seek_target(to, p.length_us as f64 / 1e6) * 1e6) as i64;
        let (name, path, player) = (Some(cur.as_str()), MPATH, Some(PLAYER));
        let _ = match p.track.clone() {
            Some(track) => self.conn.call_method(name, path, player, "SetPosition", &(track, to)),
            None => {
                // no name for the track: so far on or back from here
                self.read_position();
                self.conn.call_method(name, path, player, "Seek", &(to - self.position.0,))
            }
        };
        self.check = Some(Instant::now() + SEEK_CHECK);
    }

    fn add(&mut self, name: &str) {
        let Ok(reply) = self.conn.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"), "GetNameOwner", &(name,)) else { return };
        let owner: String = reply.body().deserialize().unwrap_or_default();
        let p = Player { owner, status: "Stopped".into(), ..Player::default() };
        match self.players.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = p,
            None => self.players.push((name.to_string(), p)),
        }
        if let Ok(reply) = self.conn.call_method(Some(name), MPATH, Some(PROPS), "GetAll", &(PLAYER,)) {
            if let Ok(all) = reply.body().deserialize::<HashMap<String, OwnedValue>>() {
                self.update(name, &all);
            }
        }
    }

    fn update(&mut self, name: &str, props: &HashMap<String, OwnedValue>) {
        let mut art_url = None;
        {
            let Some((_, p)) = self.players.iter_mut().find(|(n, _)| n == name) else { return };
            if let Some(status) = props.get("PlaybackStatus").and_then(|v| as_str(v)) {
                if status == "Playing" && p.status != "Playing" {
                    p.since = Some(Instant::now());
                }
                p.status = status;
            }
            if let Some(m) = props.get("Metadata") {
                let m = dict(m);
                let s = |k: &str| m.get(k).and_then(|v| as_str(v)).unwrap_or_default();
                p.title = s("xesam:title");
                p.album = s("xesam:album");
                p.artist = m.get("xesam:artist").map(|v| as_strs(v)).unwrap_or_default();
                p.length_us = m.get("mpris:length").and_then(|v| as_i64(v)).unwrap_or(0);
                p.track = m.get("mpris:trackid").and_then(|v| as_str(v))
                    .filter(|t| !t.ends_with("/TrackList/NoTrack"))
                    .and_then(|t| OwnedObjectPath::try_from(t).ok());
                p.art_url = m.get("mpris:artUrl").and_then(|v| as_str(v)).filter(|u| !u.is_empty());
                art_url = p.art_url.clone();
            }
            if let Some(v) = props.get("CanGoNext").and_then(|v| as_bool(v)) {
                p.can_next = v;
            }
            if let Some(v) = props.get("CanGoPrevious").and_then(|v| as_bool(v)) {
                p.can_prev = v;
            }
            if let Some(v) = props.get("CanSeek").and_then(|v| as_bool(v)) {
                p.can_seek = v;
            }
        }
        if let Some(url) = art_url {
            self.load_art(url);
        }
        if self.current().as_deref() == Some(name) {
            self.read_position();
        }
    }

    /// The player that started playing last; if none plays, the one paused last.
    fn current(&self) -> Option<String> {
        self.players
            .iter()
            .filter(|(_, p)| p.status != "Stopped" && !p.title.is_empty())
            .max_by_key(|(_, p)| (p.status == "Playing", p.since))
            .map(|(n, _)| n.clone())
    }

    fn read_position(&mut self) {
        let Some(c) = self.current() else { return };
        if let Ok(reply) = self.conn.call_method(Some(c.as_str()), MPATH, Some(PROPS), "Get", &(PLAYER, "Position")) {
            if let Ok(v) = reply.body().deserialize::<OwnedValue>() {
                if let Some(us) = as_i64(&v) {
                    self.position = (us, Instant::now());
                }
            }
        }
    }

    fn load_art(&mut self, url: String) {
        if self.art.contains_key(&url) {
            return;
        }
        if self.art.len() > 12 {
            self.art.clear();
        }
        self.art.insert(url.clone(), None);
        let etx = self.etx.clone();
        std::thread::Builder::new().name("mpris-art".into()).spawn(move || {
            let bytes = if let Some(path) = url.strip_prefix("file://") {
                std::fs::read(percent_decode(path)).ok()
            } else if url.starts_with("https://") || url.starts_with("http://") {
                crate::sys::fetch(&url).ok()
            } else {
                None
            };
            let pm = bytes.and_then(|b| decode_covers(&b));
            let _ = etx.send(Ev::Art(url, pm));
        }).ok();
    }

    fn info(&self) -> Option<MediaInfo> {
        let c = self.current()?;
        let (_, p) = self.players.iter().find(|(n, _)| *n == c)?;
        let artist = if p.artist.iter().any(|a| !a.is_empty()) { p.artist.join(", ") } else { p.album.clone() };
        let (pos_us, at) = self.position;
        let length = p.length_us as f64 / 1e6;
        let covers = p.art_url.as_ref().and_then(|u| self.art.get(u)).and_then(|c| c.as_ref());
        Some(MediaInfo {
            title: p.title.clone(),
            artist,
            app: c[MPRIS.len() + 1..].split('.').next().unwrap_or("").to_string(),
            playing: p.status == "Playing",
            length,
            position: if length > 0.0 { (pos_us as f64 / 1e6).min(length) } else { 0.0 },
            position_at: at,
            can_next: p.can_next,
            can_prev: p.can_prev,
            can_seek: p.can_seek && length > 0.0,
            art: covers.map(|c| c.0.clone()),
            cover: covers.map(|c| c.1.clone()),
        })
    }

    /// Tell the window when what it shows has changed. False once the window is gone.
    fn publish(&mut self) -> bool {
        let info = self.info();
        let same = match (&info, &self.last) {
            (Some(a), Some(b)) => a.same_as(b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return true;
        }
        self.last = info.clone();
        (self.tell)(info)
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};

    use zbus::blocking::connection::Builder;
    use zbus::zvariant::ObjectPath;

    use super::*;

    /// What was asked of the player, and where it is (µs).
    type Log = Arc<Mutex<(Vec<String>, i64)>>;

    struct Fake {
        log: Log,
        track: bool,
        obeys: bool,
    }

    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Fake {
        fn set_position(&self, track: ObjectPath<'_>, to: i64) {
            let mut l = self.log.lock().unwrap();
            l.0.push(format!("SetPosition {track} {to}"));
            if self.obeys {
                l.1 = to;
            }
        }
        fn seek(&self, by: i64) {
            let mut l = self.log.lock().unwrap();
            l.0.push(format!("Seek {by}"));
            l.1 += by;
        }
        #[zbus(property)]
        fn playback_status(&self) -> String {
            "Paused".into()
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn position(&self) -> i64 {
            self.log.lock().unwrap().1
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, Value<'static>> {
            let mut m = HashMap::from([("xesam:title".to_string(), Value::from("Sunset")), ("mpris:length".into(), Value::from(200_000_000i64))]);
            if self.track {
                m.insert("mpris:trackid".into(), Value::from(ObjectPath::from_static_str_unchecked("/track/7")));
            }
            m
        }
    }

    struct Bus(Child, String);

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A message bus of its own; None where there is no dbus-daemon.
    fn bus() -> Option<Bus> {
        let mut d = Command::new("dbus-daemon").args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut address = String::new();
        BufReader::new(d.stdout.take()?).read_line(&mut address).ok()?;
        Some(Bus(d, address.trim().into()))
    }

    /// Asks a paused player at 10 s to go to `to`: what it was told, and where the window
    /// sees the track in the end.
    fn seek(track: bool, obeys: bool, to: f64) -> Option<(Vec<String>, f64)> {
        let bus = bus().or_else(|| {
            eprintln!("no dbus-daemon: not tested");
            None
        })?;
        let on = |b: &Bus| Builder::address(b.1.as_str()).unwrap();
        let log: Log = Arc::new(Mutex::new((Vec::new(), 10_000_000)));
        let _player = on(&bus).name("org.mpris.MediaPlayer2.fake").unwrap()
            .serve_at(MPATH, Fake { log: log.clone(), track, obeys }).unwrap().build().unwrap();
        let (tell, told) = channel();
        let cmds = start_on(on(&bus).build().unwrap(), Box::new(move |m| tell.send(m).is_ok())).unwrap();
        let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();
        let first = std::iter::repeat_with(next).flatten().next().unwrap();
        assert!(first.can_seek && first.length == 200.0 && first.position == 10.0, "{first:?}");
        cmds.send(MediaCmd::Seek(to)).unwrap();
        let after = std::iter::repeat_with(next).flatten().next().unwrap();
        let asked = log.lock().unwrap().0.clone();
        Some((asked, after.position))
    }

    #[test]
    fn seeks_by_track_or_by_distance() {
        let Some(r) = seek(true, true, 150.0) else { return };
        assert_eq!(r, (vec!["SetPosition /track/7 150000000".into()], 150.0));
        assert_eq!(seek(true, true, 900.0).unwrap(), (vec!["SetPosition /track/7 200000000".into()], 200.0), "not past the end");
        assert_eq!(seek(false, true, 4.0).unwrap(), (vec!["Seek -6000000".into()], 4.0));
    }

    #[test]
    fn a_player_that_ignores_it_shows_its_real_place() {
        let Some(r) = seek(true, false, 150.0) else { return };
        assert_eq!((r.0.len(), r.1), (1, 10.0));
    }
}
