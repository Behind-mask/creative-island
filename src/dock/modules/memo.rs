//! Voice memos: what the microphone hears, as WAV files in the music folder. Everything stays on
//! this computer. On Linux `parec` or `arecord` listens and the file is written here; on Windows its
//! own recorder does both.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::tools::{self, Ask, Tools};
use crate::draw::{mmss, Align, Icon};
use crate::i18n::t;
use crate::model::Tx;
use crate::pages::{clock_time, Action, Cx};
use crate::ui::{Is, Rect, Ui};
use crate::widgets::{look, Size, Widget};

/// Samples in a second, two bytes each, one channel.
const RATE: u32 = 44_100;
/// So many are listed.
const SHOWN: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Memo {
    pub path: PathBuf,
    /// Unix seconds.
    pub made: f64,
    pub seconds: f64,
}

#[derive(Default)]
pub struct State {
    /// It listens since then (Unix seconds).
    pub since: Option<f64>,
    /// The newest first.
    pub all: Vec<Memo>,
    pub playing: Option<Playing>,
    /// So many were played.
    played: u64,
}

/// The one that is heard now.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub path: PathBuf,
    /// Since then (Unix seconds).
    pub since: f64,
    /// Its number: the end of an earlier one is not its end.
    pub id: u64,
}

impl State {
    /// How long this one is heard already (seconds). None: it does not play.
    fn heard(&self, memo: &Memo, time: f64) -> Option<f64> {
        let p = self.playing.as_ref().filter(|p| p.path == memo.path)?;
        Some((time - p.since).clamp(0.0, memo.seconds.max(0.0)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Record,
    Stop,
    /// ... or stop it, if it plays.
    Play(PathBuf),
    Folder,
}

pub fn act(tools: &mut Tools, time: f64, d: &Do) {
    let ask = match d {
        Do::Record if tools.memo.since.is_none() => {
            // (or the microphone hears it)
            stop_playing(tools);
            Ask::Record
        }
        Do::Record => return,
        Do::Stop => Ask::StopRecording,
        Do::Play(p) if tools.memo.playing.as_ref().is_some_and(|on| on.path == *p) => return stop_playing(tools),
        Do::Play(p) => {
            tools.memo.played += 1;
            let id = tools.memo.played;
            tools.memo.playing = Some(Playing { path: p.clone(), since: time, id });
            Ask::Play(p.clone(), id)
        }
        Do::Folder => Ask::Open(folder()),
    };
    tools.asks.push(ask);
}

pub fn stop_playing(tools: &mut Tools) {
    if tools.memo.playing.take().is_some() {
        tools.asks.push(Ask::StopPlaying);
    }
}

/// These are there now.
pub fn found(tools: &mut Tools, all: Vec<Memo>) {
    // (what is no longer in the list could not be stopped)
    if tools.memo.playing.as_ref().is_some_and(|p| all.iter().all(|m| m.path != p.path)) {
        stop_playing(tools);
    }
    tools.memo.all = all;
}

pub fn folder() -> PathBuf {
    crate::capture::music().join("Voice memos")
}

/// The newest ones there.
pub fn list(folder: &Path) -> Vec<Memo> {
    let Ok(all) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut all: Vec<(f64, PathBuf)> = all.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        .filter_map(|p| {
            let made = std::fs::metadata(&p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some((made.as_secs_f64(), p))
        }).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    all.into_iter().filter_map(|(made, path)| Some(Memo { seconds: length(&path)?, made, path })).take(SHOWN).collect()
}

/// How long a WAV file is (seconds). None: it is none.
fn length(path: &Path) -> Option<f64> {
    let mut f = File::open(path).ok()?;
    let mut head = [0; 12];
    f.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    let mut rate = None;
    loop {
        let mut part = [0; 8];
        f.read_exact(&mut part).ok()?;
        let size = u32::from_le_bytes(part[4..].try_into().ok()?);
        match &part[..4] {
            b"fmt " if size >= 16 => {
                let mut fmt = [0; 16];
                f.read_exact(&mut fmt).ok()?;
                rate = Some(u32::from_le_bytes(fmt[8..12].try_into().ok()?)).filter(|r| *r > 0);
                f.seek(SeekFrom::Current((size - 16 + size % 2) as i64)).ok()?;
            }
            b"data" => return Some(size as f64 / rate? as f64),
            _ => _ = f.seek(SeekFrom::Current(size as i64 + (size % 2) as i64)).ok()?,
        }
    }
}

/// A file that was not there before.
fn new_file(folder: &Path) -> std::io::Result<(File, PathBuf)> {
    std::fs::create_dir_all(folder)?;
    let when = chrono::Local::now().format("%Y-%m-%d %H%M%S");
    for n in 1..100 {
        let more = if n == 1 { String::new() } else { format!(" ({n})") };
        let path = folder.join(format!("Voice memo {when}{more}.wav"));
        match File::create_new(&path) {
            Ok(f) => return Ok((f, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Samples as they come, into a WAV file. Its head is right after every second, so that it can be
/// played even if the computer goes off.
#[cfg_attr(windows, allow(dead_code))] // (the system's own recorder writes it there)
fn write_wav(from: &mut impl Read, to: &mut (impl Write + Seek)) -> std::io::Result<u32> {
    let head = |bytes: u32| {
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + bytes).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend([1, 0, 1, 0]); // (plain samples, one channel)
        h.extend(RATE.to_le_bytes());
        h.extend((RATE * 2).to_le_bytes());
        h.extend([2, 0, 16, 0]);
        h.extend(b"data");
        h.extend(bytes.to_le_bytes());
        h
    };
    to.write_all(&head(0))?;
    let (mut bytes, mut told, mut part) = (0u32, 0u32, [0; 8820]);
    let finish = |to: &mut dyn WriteSeek, bytes: u32| -> std::io::Result<()> {
        to.seek(SeekFrom::Start(0))?;
        to.write_all(&head(bytes))?;
        to.seek(SeekFrom::End(0))?;
        to.flush()
    };
    loop {
        let n = match from.read(&mut part) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => 0,
        };
        // (a WAV file can't be larger than that)
        let full = bytes > u32::MAX - 100_000;
        if n == 0 || full {
            // (half a sample is none)
            finish(to, bytes & !1)?;
            return Ok(bytes & !1);
        }
        to.write_all(&part[..n])?;
        bytes += n as u32;
        if bytes - told >= RATE * 2 {
            finish(to, bytes & !1)?;
            told = bytes;
        }
    }
}

trait WriteSeek: Write + Seek {}
impl<T: Write + Seek> WriteSeek for T {}

/// It listens until it is dropped; then `News::Recorded` tells of the file.
pub struct Recorder(imp::Recorder);

impl Recorder {
    pub fn start(tx: Tx) -> Result<Recorder, String> {
        imp::Recorder::start(&folder(), move |r| {
            let _ = tx.send_event(crate::model::AppEvent::Tool(tools::News::Recorded(r)));
        }).map(Recorder)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.0.stop();
    }
}

#[cfg(unix)]
mod imp {
    use std::path::{Path, PathBuf};
    use std::process::{Child, Stdio};
    use std::thread::JoinHandle;

    use super::{new_file, write_wav, RATE};
    use crate::i18n::t;

    pub struct Recorder {
        child: Child,
        writes: Option<JoinHandle<()>>,
    }

    /// Who can listen, the first one that is there.
    fn listeners() -> [(&'static str, Vec<String>); 2] {
        let words = |s: String| s.split(' ').map(String::from).collect();
        [
            ("parec", words(format!("--format=s16le --rate={RATE} --channels=1 --latency-msec=100 --client-name=creative-island"))),
            ("arecord", words(format!("-q -t raw -f S16_LE -r {RATE} -c 1"))),
        ]
    }

    impl Recorder {
        pub fn start(folder: &Path, done: impl FnOnce(Result<PathBuf, String>) + Send + 'static) -> Result<Recorder, String> {
            let start = |(p, args): (&str, Vec<String>)| crate::sys::quiet(p).args(args).stdout(Stdio::piped()).spawn().ok();
            let mut child = listeners().into_iter().find_map(start).ok_or(t("memo.no_program"))?;
            let made = new_file(folder);
            let (Some(mut from), Ok((mut to, path))) = (child.stdout.take(), made) else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(t("memo.no_file").into());
            };
            let writes = std::thread::Builder::new().name("voice memo".into()).spawn(move || {
                let out = write_wav(&mut from, &mut to);
                done(match out {
                    Ok(n) if n > 0 => Ok(path),
                    // (nothing came: there is no microphone)
                    Ok(_) => {
                        let _ = std::fs::remove_file(&path);
                        Err(t("memo.no_mic").into())
                    }
                    Err(e) => Err(e.to_string()),
                });
            }).map_err(|e| e.to_string())?;
            Ok(Recorder { child, writes: Some(writes) })
        }

        pub fn stop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(w) = self.writes.take() {
                let _ = w.join();
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{channel, Sender};
    use std::thread::JoinHandle;

    use windows::core::HSTRING;
    use windows::Win32::Media::Multimedia::{mciGetErrorStringW, mciSendStringW};

    use super::{new_file, RATE};
    use crate::i18n::t;

    pub struct Recorder {
        stop: Option<Sender<()>>,
        records: Option<JoinHandle<()>>,
    }

    /// Tell the recorder something; what it says when that does not work.
    fn say(what: &str) -> Result<(), String> {
        // SAFETY: the text ends in a zero and outlives the call; no answer is wanted.
        let wrong = unsafe { mciSendStringW(&HSTRING::from(what), None, None) };
        if wrong == 0 {
            return Ok(());
        }
        let mut text = [0u16; 256];
        // SAFETY: the buffer's length is known to the call.
        let _ = unsafe { mciGetErrorStringW(wrong, &mut text) };
        let end = text.iter().position(|c| *c == 0).unwrap_or(0);
        Err(String::from_utf16_lossy(&text[..end]))
    }

    fn begin() -> Result<(), String> {
        say("open new type waveaudio alias creative_island_memo")?;
        let bytes = RATE * 2;
        let go = say(&format!("set creative_island_memo time format ms bitspersample 16 channels 1 samplespersec {RATE} bytespersec {bytes} alignment 2"))
            .and_then(|_| say("record creative_island_memo"));
        if go.is_err() {
            let _ = say("close creative_island_memo");
        }
        go
    }

    impl Recorder {
        /// (the recorder belongs to the thread that opened it)
        pub fn start(folder: &Path, done: impl FnOnce(Result<PathBuf, String>) + Send + 'static) -> Result<Recorder, String> {
            let folder = folder.to_path_buf();
            let ((stop, stopped), (tell, begun)) = (channel::<()>(), channel());
            let records = std::thread::Builder::new().name("voice memo".into()).spawn(move || {
                let first = begin();
                let good = first.is_ok();
                let _ = tell.send(first);
                if !good {
                    return;
                }
                let _ = stopped.recv();
                let _ = say("stop creative_island_memo");
                let saved = new_file(&folder).map_err(|_| t("memo.no_file").to_string()).and_then(|(f, path)| {
                    drop(f);
                    say(&format!("save creative_island_memo \"{}\"", path.display())).map(|_| path)
                });
                let _ = say("close creative_island_memo");
                done(saved);
            }).map_err(|e| e.to_string())?;
            begun.recv().unwrap_or_else(|e| Err(e.to_string()))?;
            Ok(Recorder { stop: Some(stop), records: Some(records) })
        }

        pub fn stop(&mut self) {
            self.stop = None;
            if let Some(r) = self.records.take() {
                let _ = r.join();
            }
        }
    }
}

fn act_of(d: Do) -> Action {
    Action::Tool(tools::Do::Memo(d))
}

#[derive(Default)]
pub struct Card {
    /// It has asked which ones there are.
    asked: bool,
}

impl Widget for Card {
    fn draw(&mut self, ui: &mut Ui<Action>, cx: &Cx, r: Rect, _: Size) {
        let (th, red, m) = (*ui.theme, ui.theme.accents.calendar, &cx.tools.memo);
        let on = look::Part::new(ui, look::square(r), |b| b.calendar, red);
        let (mx, my) = (r.x + r.h / 2.0, r.y + 66.0);
        let (icon, label, act) = if m.since.is_some() { (Icon::Stop, t("stopwatch.stop"), Do::Stop) } else { (Icon::Mic, t("memo.record"), Do::Record) };
        let key = Rect::new(mx - 34.0, my - 34.0, 68.0, 68.0);
        ui.p.circle(mx, my, 34.0, on.text, ui.a * if ui.hovered(key) { 0.18 } else { 0.10 });
        ui.p.icon(icon, mx - 13.0, my - 13.0, 26.0, if on.block { on.text } else { red }, ui.a);
        ui.click(key, label, act_of(act));
        match m.since {
            Some(s) => _ = look::figure(ui, &mmss((cx.time - s).max(0.0).floor()), mx, r.y + r.h - 20.0, 22.0, 110.0, (on.text, on.dim), Align::Center),
            None => _ = ui.small(label, mx, r.y + r.h - 28.0, 10.0, on.text, 120.0),
        }
        let (x, w) = (r.x + r.h + look::PAD, r.w - r.h - 2.0 * look::PAD);
        if m.all.is_empty() {
            for (i, line) in ui.p.wrapped(t("memo.none"), w, 4, 9.5).iter().enumerate() {
                ui.label(line, x, r.y + look::LINE + 17.0 * i as f32, 9.5, false, th.dim, Some(w), Align::Left);
            }
        }
        for (i, memo) in m.all.iter().enumerate() {
            let line = Rect::new(x - 7.0, r.y + 12.0 + 31.0 * i as f32, w + 14.0, 28.0);
            let day = crate::days::local(memo.made).map(|d| crate::i18n::near_day(d.date_naive(), crate::days::date(cx.time))).unwrap_or_default();
            if ui.hovered(line) {
                ui.p.round_rect(line.x, line.y, line.w, line.h, 8.0, th.control_hover, ui.a);
            }
            let heard = m.heard(memo, cx.time);
            ui.p.icon(if heard.is_some() { Icon::Stop } else { Icon::Play }, x, line.y + 9.0, 10.0, red, ui.a);
            let long = mmss(heard.map_or(memo.seconds.round(), f64::floor));
            let room = w - 18.0 - ui.p.text_width(&long, 8.5, false) - 6.0;
            let full = format!("{day}, {}", clock_time(memo.made));
            // (where the day has no room, it is still said)
            let name = if ui.p.text_width(&full, 7.5, false) > room { clock_time(memo.made) } else { full.clone() };
            let size = ui.fitting(&name, 9.5, false, room);
            ui.label(&name, x + 18.0, line.y + 14.0, size, false, th.text, Some(room), Align::Left);
            ui.label(&long, x + w, line.y + 14.0, 8.5, false, if heard.is_some() { th.text } else { th.dim }, None, Align::Right);
            if let Some(s) = heard {
                let part = (s / memo.seconds.max(0.1)) as f32;
                ui.p.round_rect(x, line.y + 25.0, w, 2.0, 1.0, th.faint, ui.a);
                ui.p.round_rect(x, line.y + 25.0, (w * part).max(2.0), 2.0, 1.0, red, ui.a);
            }
            // (a switch keeps its name while it plays, and so the keyboard stays on it)
            ui.click_is(line, &full, Is::Switch(heard.is_some()), act_of(Do::Play(memo.path.clone())));
        }
        look::Part::plain(ui, r, red).button(ui, Rect::new(x, r.y + r.h - look::PAD - 30.0, w, 30.0), t("capture.folder"), act_of(Do::Folder));
    }

    fn looks(&self, cx: &Cx, _: Size) -> String {
        let m = &cx.tools.memo;
        let playing = m.playing.as_ref().map(|p| (&p.path, (cx.time - p.since).floor()));
        format!("{:?} {playing:?} {:?} {:?}", m.since.map(|s| (cx.time - s).floor()), m.all, (crate::days::date(cx.time), crate::clock::mark()))
    }

    fn refresh(&mut self, cx: &mut Cx) {
        if !std::mem::replace(&mut self.asked, true) {
            cx.tools.asks.push(Ask::Memos);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn a_wav_file_that_opens() {
        let dir = crate::store::TestDir::new("memo");
        let samples: Vec<u8> = (0..RATE * 5 / 2).flat_map(|i| (((i as f32 * 0.06).sin() * 9000.0) as i16).to_le_bytes()).collect();
        // (with half a sample at the end)
        let mut heard = samples.clone();
        heard.push(7);
        let (mut f, path) = new_file(&dir.0).unwrap();
        assert_eq!(write_wav(&mut Cursor::new(heard), &mut f).unwrap(), samples.len() as u32);
        drop(f);
        assert_eq!(length(&path), Some(2.5));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes[44..44 + samples.len()], samples);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 36 + samples.len() as u32);
        assert_eq!(list(&dir.0).iter().map(|m| (m.path.clone(), m.seconds)).collect::<Vec<_>>(), [(path, 2.5)]);
    }

    #[test]
    fn what_is_no_recording() {
        let dir = crate::store::TestDir::new("memo-other");
        for (name, bytes) in [("a.wav", &b"RIFF"[..]), ("b.wav", b"hello, this is no sound at all"), ("c.txt", b"RIFF1234WAVE")] {
            std::fs::write(dir.0.join(name), bytes).unwrap();
        }
        assert!(list(&dir.0).is_empty() && list(Path::new("/nonexistent")).is_empty());
        // (other programs put more before the samples)
        let mut other = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x12\0\0\0\x01\0\x01\0\x40\x1f\0\0\x40\x1f\0\0\x01\0\x08\0\0\0data\x80\x3e\0\0".to_vec();
        other.extend([0; 16000]);
        std::fs::write(dir.0.join("d.wav"), other).unwrap();
        assert_eq!(list(&dir.0).iter().map(|m| m.seconds).collect::<Vec<_>>(), [2.0]);
    }

    /// A sound server that sends nothing at once ends without a file.
    #[test]
    fn only_one_at_a_time() {
        let mut t = Tools::default();
        act(&mut t, 0.0, &Do::Record);
        t.memo.since = Some(1.0);
        act(&mut t, 1.0, &Do::Record);
        act(&mut t, 2.0, &Do::Stop);
        assert_eq!(t.asks, [Ask::Record, Ask::StopRecording]);
    }

    #[test]
    fn it_plays_here() {
        let mut t = Tools::default();
        let memo = |p: &str| Memo { path: p.into(), made: 0.0, seconds: 10.0 };
        let (a, b) = (memo("a.wav"), memo("b.wav"));
        found(&mut t, vec![a.clone(), b.clone()]);
        act(&mut t, 100.0, &Do::Play("a.wav".into()));
        assert_eq!((t.memo.heard(&a, 104.0), t.memo.heard(&a, 200.0), t.memo.heard(&b, 104.0)), (Some(4.0), Some(10.0), None));
        // Another one instead, then a click on it stops it.
        act(&mut t, 105.0, &Do::Play("b.wav".into()));
        assert_eq!((t.memo.heard(&a, 106.0), t.memo.heard(&b, 106.0)), (None, Some(1.0)));
        act(&mut t, 107.0, &Do::Play("b.wav".into()));
        assert_eq!(t.memo.playing, None);
        assert_eq!(std::mem::take(&mut t.asks), [Ask::Play("a.wav".into(), 1), Ask::Play("b.wav".into(), 2), Ask::StopPlaying]);
        // The microphone is not to hear it.
        act(&mut t, 108.0, &Do::Play("a.wav".into()));
        act(&mut t, 109.0, &Do::Record);
        assert_eq!(std::mem::take(&mut t.asks), [Ask::Play("a.wav".into(), 3), Ask::StopPlaying, Ask::Record]);
        // It goes on while it is in the list.
        act(&mut t, 110.0, &Do::Play("a.wav".into()));
        found(&mut t, vec![a]);
        assert!(t.memo.playing.is_some());
        found(&mut t, vec![b]);
        assert_eq!((t.memo.playing.is_none(), t.asks.last()), (true, Some(&Ask::StopPlaying)));
    }
}
