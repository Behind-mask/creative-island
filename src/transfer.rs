//! Files between this computer and a phone, over the home network. While a session is open, a
//! small web server answers at an address with a random word of 128 bits in it, which is what the
//! QR code holds. Without that word there is nothing to see. The session ends by itself.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::i18n::t;

/// A session lasts this long.
pub const LIFE: Duration = Duration::from_secs(10 * 60);
/// The largest file to take.
const MOST: u64 = 4 << 30;
const HEAD: u64 = 16 << 10; // a request without its body
const AT_ONCE: usize = 8;
const SILENCE: Duration = Duration::from_secs(30);
const TELL_EVERY: Duration = Duration::from_millis(150);
const PAGE: &str = include_str!("transfer.html");

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// How much of it is there, from 0 to 1.
    Moving(f32),
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub name: String,
    /// Where it is on this computer.
    pub path: PathBuf,
    pub part: Part,
}

#[derive(Default)]
pub struct Status {
    /// A phone has opened the page.
    pub seen: bool,
    /// The phone may take the files below, instead of sending some.
    pub send: bool,
    pub offer: Vec<PathBuf>,
    /// The latest last.
    pub moved: Vec<Moved>,
}

struct Shared {
    word: String,
    folder: PathBuf,
    ends: Instant,
    most: u64,
    over: AtomicBool,
    busy: AtomicUsize,
    status: Mutex<Status>,
    /// Something in the status is new.
    tell: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, i: usize, part: Part) {
        if let Some(m) = self.status().moved.get_mut(i) {
            m.part = part;
        }
        (self.tell)();
    }

    fn begin(&self, name: &str, path: &Path) -> usize {
        let i = {
            let mut s = self.status();
            s.moved.push(Moved { name: name.into(), path: path.into(), part: Part::Moving(0.0) });
            s.moved.len() - 1
        };
        (self.tell)();
        i
    }
}

pub struct Session {
    shared: Arc<Shared>,
    pub url: String,
}

/// This computer's address in the home network. Nothing is sent: choosing a way there is enough.
fn own_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

impl Session {
    /// Open a session; `folder` gets what the phone sends.
    pub fn start(folder: PathBuf, tell: impl Fn() + Send + Sync + 'static) -> Result<Session, String> {
        let ip = own_address().ok_or(t("transfer.no_network"))?;
        Session::start_at(ip, folder, LIFE, MOST, tell)
    }

    fn start_at(ip: IpAddr, folder: PathBuf, life: Duration, most: u64, tell: impl Fn() + Send + Sync + 'static) -> Result<Session, String> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let word: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let listener = TcpListener::bind((ip, 0)).map_err(|e| e.to_string())?;
        // (looked at a few times a second, so that the session can end)
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let url = format!("http://{at}/{word}/");
        let shared = Arc::new(Shared {
            word, folder, ends: Instant::now() + life, most, over: AtomicBool::new(false), busy: AtomicUsize::new(0),
            status: Mutex::default(), tell: Box::new(tell),
        });
        let mine = shared.clone();
        std::thread::Builder::new().name("transfer".into()).spawn(move || serve(&listener, &mine)).map_err(|e| e.to_string())?;
        Ok(Session { shared, url })
    }

    pub fn status(&self) -> MutexGuard<'_, Status> {
        self.shared.status()
    }

    /// Until it ends by itself. What is on its way then still arrives.
    pub fn left(&self) -> Duration {
        self.shared.ends.saturating_duration_since(Instant::now())
    }
}

/// Over at once: what is on its way is given up.
impl Drop for Session {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
    }
}

fn serve(l: &TcpListener, s: &Arc<Shared>) {
    while !s.over.load(Ordering::Relaxed) && Instant::now() < s.ends {
        match l.accept() {
            Ok((c, _)) => {
                if s.busy.fetch_add(1, Ordering::SeqCst) >= AT_ONCE {
                    s.busy.fetch_sub(1, Ordering::SeqCst);
                    continue; // (hangs up)
                }
                let mine = s.clone();
                let started = std::thread::Builder::new().name("phone".into()).spawn(move || {
                    let _ = answer(c, &mine);
                    mine.busy.fetch_sub(1, Ordering::SeqCst);
                });
                if started.is_err() {
                    s.busy.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    (s.tell)();
}

// -- one request --------------------------------------------------------------

/// The same time for every wrong word.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn head(c: &mut TcpStream, status: &str, kind: &str, length: u64, more: &str) -> std::io::Result<()> {
    write!(c, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n{more}\r\n")
}

fn reply(c: &mut TcpStream, status: &str, kind: &str, body: &str) -> std::io::Result<()> {
    head(c, status, kind, body.len() as u64, "")?;
    c.write_all(body.as_bytes())?;
    // hang up politely: whatever still comes in is read and thrown away for a moment
    let _ = c.shutdown(Shutdown::Write);
    c.set_read_timeout(Some(Duration::from_millis(500)))?;
    let _ = std::io::copy(&mut c.take(8 << 20), &mut std::io::sink());
    Ok(())
}

fn answer(mut c: TcpStream, s: &Shared) -> std::io::Result<()> {
    c.set_nonblocking(false)?;
    c.set_read_timeout(Some(SILENCE))?;
    c.set_write_timeout(Some(SILENCE))?;
    let mut from = BufReader::new(c.try_clone()?);
    let (mut first, mut length, mut lines) = (String::new(), None, 0);
    {
        let mut top = (&mut from).take(HEAD);
        top.read_line(&mut first)?;
        loop {
            let mut l = String::new();
            if top.read_line(&mut l)? == 0 {
                return reply(&mut c, "400 Bad Request", "text/plain", "");
            }
            if l == "\r\n" || l == "\n" {
                break;
            }
            if let Some((_, v)) = l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case("content-length")) {
                length = v.trim().parse::<u64>().ok();
            }
            lines += 1;
            if lines > 100 {
                return reply(&mut c, "400 Bad Request", "text/plain", "");
            }
        }
    }
    let mut parts = first.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return reply(&mut c, "400 Bad Request", "text/plain", "");
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (word, what) = path.trim_start_matches('/').split_once('/').unwrap_or((path.trim_start_matches('/'), ""));
    if !same(word, &s.word) || Instant::now() >= s.ends || s.over.load(Ordering::Relaxed) {
        return reply(&mut c, "403 Forbidden", "text/plain", "");
    }
    match (method, what) {
        ("GET", "") => {
            s.status().seen = true;
            (s.tell)();
            reply(&mut c, "200 OK", "text/html; charset=utf-8", &page())
        }
        ("GET", "files") => {
            let list = {
                let st = s.status();
                let files: Vec<_> = st.offer.iter().filter(|_| st.send).map(|p| serde_json::json!({
                    "name": p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                    "size": std::fs::metadata(p).map(|m| crate::shelf::size_text(m.len())).unwrap_or_default(),
                })).collect();
                serde_json::json!({ "send": st.send, "files": files }).to_string()
            };
            reply(&mut c, "200 OK", "application/json", &list)
        }
        ("GET", w) if w.starts_with("file/") => {
            let file = {
                let st = s.status();
                w[5..].parse::<usize>().ok().filter(|_| st.send).and_then(|i| st.offer.get(i).cloned())
            };
            match file {
                Some(p) => hand_over(&mut c, s, &p),
                None => reply(&mut c, "404 Not Found", "text/plain", ""),
            }
        }
        ("POST", "upload") if !s.status().send => {
            let name = query.split('&').find_map(|p| p.strip_prefix("name=")).map(unescape).unwrap_or_default();
            match length {
                None => reply(&mut c, "411 Length Required", "text/plain", ""),
                Some(n) if n > s.most => reply(&mut c, "413 Content Too Large", "text/plain", ""),
                Some(n) => match take_in(&mut from, s, &clean(&name), n) {
                    Ok(()) => reply(&mut c, "200 OK", "text/plain", ""),
                    Err(_) => reply(&mut c, "500 Internal Server Error", "text/plain", ""),
                },
            }
        }
        _ => reply(&mut c, "404 Not Found", "text/plain", ""),
    }
}

fn page() -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut out = PAGE.replace("{lang}", crate::i18n::current().code());
    out = out.replace("{dir}", if crate::i18n::current() == crate::i18n::Lang::Ar { "rtl" } else { "ltr" });
    for k in ["phone.title", "phone.choose", "phone.take", "phone.none", "phone.sending", "phone.sent", "phone.failed", "phone.over"] {
        out = out.replace(&format!("{{{k}}}"), &safe(t(k)));
    }
    out
}

/// Move bytes and tell how far it is.
fn copy(from: &mut dyn Read, to: &mut dyn Write, s: &Shared, i: usize, length: u64) -> std::io::Result<()> {
    let (mut buffer, mut done, mut told) = (vec![0; 128 << 10], 0u64, Instant::now());
    while done < length {
        if s.over.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        let want = (length - done).min(buffer.len() as u64) as usize;
        let n = from.read(&mut buffer[..want])?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        to.write_all(&buffer[..n])?;
        done += n as u64;
        if told.elapsed() >= TELL_EVERY {
            told = Instant::now();
            s.set(i, Part::Moving(done as f32 / length as f32));
        }
    }
    to.flush()
}

fn hand_over(c: &mut TcpStream, s: &Shared, p: &Path) -> std::io::Result<()> {
    let opened = std::fs::File::open(p).and_then(|f| f.metadata().map(|m| (f, m)));
    let Some((mut f, about)) = opened.ok().filter(|(_, m)| m.is_file()) else {
        return reply(c, "404 Not Found", "text/plain", "");
    };
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let safe = crate::net::encode_query(&[("", &name)]);
    let more = format!("Content-Disposition: attachment; filename*=UTF-8''{}\r\n", &safe[1..]);
    let i = s.begin(&name, p);
    let sent = head(c, "200 OK", "application/octet-stream", about.len(), &more).and_then(|_| copy(&mut f, c, s, i, about.len()));
    s.set(i, if sent.is_ok() { Part::Done } else { Part::Failed });
    let _ = c.shutdown(Shutdown::Write);
    sent
}

/// Take a file in. It has its name only once it is whole.
fn take_in(from: &mut dyn Read, s: &Shared, name: &str, length: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(&s.folder)?;
    // an empty file holds the name, so that nothing is ever written over
    let path = free_name(&s.folder, name)?;
    let half = path.with_file_name(format!(".{}.part", path.file_name().unwrap_or_default().to_string_lossy()));
    let i = s.begin(&path.file_name().unwrap_or_default().to_string_lossy(), &path);
    let got = std::fs::OpenOptions::new().write(true).create_new(true).open(&half)
        .and_then(|mut f| copy(from, &mut f, s, i, length).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&half, &path));
    if got.is_err() {
        let _ = std::fs::remove_file(&half);
        let _ = std::fs::remove_file(&path);
    }
    s.set(i, if got.is_ok() { Part::Done } else { Part::Failed });
    got
}

/// Make an empty file: "photo.jpg", else "photo (2).jpg"...
fn free_name(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    let (stem, end) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let p = folder.join(if n == 1 { name.to_string() } else { format!("{stem} ({n}){end}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// A name that is only a name, on every system: no folders, nothing hidden, not too long.
fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    // signs that turn a name around could make "exe.jpg" of "gpj.exe"
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let s: String = last.chars().filter(|c| !c.is_control() && !turns(*c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let s = s.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let (stem, end) = match s.rfind('.') {
        Some(i) if s.len() - i <= 16 => s.split_at(i),
        _ => (s, ""),
    };
    // (names may have 255 bytes; some are needed for " (2)" and ".part")
    let mut short = String::new();
    for c in stem.chars() {
        if short.len() + c.len_utf8() > 180 {
            break;
        }
        short.push(c);
    }
    let device = short.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let devices = ["CON", "PRN", "AUX", "NUL"].contains(&device.as_str())
        || device.len() == 4 && (device.starts_with("COM") || device.starts_with("LPT")) && device.ends_with(|c: char| c.is_ascii_digit());
    if short.is_empty() { format!("file{end}") } else if devices { format!("_{short}{end}") } else { format!("{short}{end}") }
}

/// Where files from the phone go: the folder for downloads.
#[cfg(unix)]
pub fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let config = crate::settings::config_dir().parent().map(|p| p.join("user-dirs.dirs")).unwrap_or_default();
    let text = std::fs::read_to_string(config).unwrap_or_default();
    let set = text.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| v.trim_matches('"').replace("$HOME", &home.to_string_lossy()));
    // (one that is the home folder itself means that there is none)
    set.map(PathBuf::from).filter(|p| p.is_absolute() && p.components().ne(home.components())).unwrap_or(home.join("Downloads"))
}

#[cfg(windows)]
pub fn downloads() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    // SAFETY: the text is read before its memory is given back.
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        })
    };
    known.map(PathBuf::from).unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads"))
}

/// The squares of the QR code for a text: how many there are on a side, and which are dark.
pub fn qr(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::new(text).ok()?;
    Some((code.width(), code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::Request;
    use crate::store::TestDir;

    pub fn session(d: &TestDir) -> Session {
        open(d, Duration::from_secs(60))
    }

    fn open(d: &TestDir, life: Duration) -> Session {
        Session::start_at(Ipv4Addr::LOCALHOST.into(), d.0.clone(), life, 1000, || {}).unwrap()
    }

    fn files(d: &TestDir) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&d.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn get(url: &str) -> (u16, String) {
        let r = Request::get(url).send().unwrap();
        (r.status, String::from_utf8_lossy(&r.body).into_owned())
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < end, "it never happened");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn names() {
        for (from, to) in [
            ("../../etc/passwd", "passwd"), ("..\\..\\boot.ini", "boot.ini"), ("..", "file"), ("", "file"), (".bashrc", "bashrc"), ("a/b/", "file"),
            ("C:\\x\\y.txt", "y.txt"), ("a:b?.txt", "a_b_.txt"), ("con.txt", "_con.txt"), ("COM1", "_COM1"), ("name. ", "name"), ("a\0b\n.png", "ab.png"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"), ("Фото é.jpg", "Фото é.jpg"),
        ] {
            assert_eq!(clean(from), to, "{from:?}");
        }
        let long = clean(&format!("{}.jpeg", "é".repeat(500)));
        assert!(long.len() < 200 && long.ends_with("é.jpeg"));
    }

    #[test]
    fn only_with_the_right_word() {
        let d = TestDir::new("transfer-word");
        let s = open(&d, Duration::from_secs(60));
        let root = s.url.trim_end_matches('/').rsplit_once('/').unwrap().0.to_string();
        let word = &s.url[root.len() + 1..s.url.len() - 1];
        assert_eq!(word.len(), 32);
        let (first, other) = (&word[..1], if word.starts_with('0') { "1" } else { "0" });
        for bad in ["", "/", &format!("/{}/", "0".repeat(32)), &format!("/{}/", word.replacen(first, other, 1)), &format!("/{}/", &word[..31]), "/files", "//"] {
            assert_eq!(get(&format!("{root}{bad}")).0, 403, "{bad}");
        }
        let r = Request::post(&format!("{root}/{}/upload?name=x", "f".repeat(32)), "x".into()).send().unwrap();
        assert_eq!((r.status, s.status().seen, files(&d).len()), (403, false, 0));
        let (status, page) = get(&s.url);
        assert!(status == 200 && page.contains("<html") && !page.contains("{phone"), "{page}");
        assert!(s.status().seen);
    }

    #[test]
    fn uploads_land_whole_and_next_to_others() {
        let d = TestDir::new("transfer-in");
        std::fs::write(d.0.join("a.txt"), "mine").unwrap();
        let s = open(&d, Duration::from_secs(60));
        let send = |name: &str, body: &str| Request::post(&format!("{}upload?name={name}", s.url), body.into()).send().unwrap().status;
        assert_eq!([send("..%2F..%2Fa.txt", "one"), send("a.txt", "two"), send("%C3%A9%20b", "three")], [200; 3]);
        assert_eq!(files(&d), ["a (2).txt", "a (3).txt", "a.txt", "é b"]);
        assert_eq!(std::fs::read_to_string(d.0.join("a.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(d.0.join("a (3).txt")).unwrap(), "two");
        assert_eq!(send("big", &"x".repeat(1001)), 413);
        assert_eq!(files(&d).len(), 4);
        assert!(s.status().moved.iter().all(|m| m.part == Part::Done));
        s.status().send = true;
        assert_eq!(send("no", "x"), 404, "not while the phone is to take files");
    }

    #[test]
    fn a_broken_upload_leaves_nothing() {
        let d = TestDir::new("transfer-broken");
        let s = open(&d, Duration::from_secs(60));
        let (host, path) = s.url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let begin = || {
            let mut c = TcpStream::connect(host).unwrap();
            write!(c, "POST /{path}upload?name=half.bin HTTP/1.1\r\nHost: x\r\nContent-Length: 500\r\n\r\nonly this").unwrap();
            c
        };
        let c = begin();
        until(|| files(&d).len() == 2);
        assert_eq!(files(&d), [".half.bin.part", "half.bin"]);
        drop(c);
        until(|| s.status().moved[0].part == Part::Failed);
        assert!(files(&d).is_empty(), "{:?}", files(&d));
        // the same when the session is closed meanwhile
        let mut c = begin();
        until(|| s.status().moved.len() == 2);
        drop(s);
        let _ = c.write_all(b"more");
        until(|| files(&d).is_empty());
    }

    #[test]
    fn it_ends() {
        let d = TestDir::new("transfer-end");
        // (long enough for the first request on a computer that is busy)
        let s = open(&d, Duration::from_secs(3));
        assert_eq!(get(&s.url).0, 200);
        until(|| s.left().is_zero());
        std::thread::sleep(Duration::from_millis(250));
        assert!(Request::get(&s.url).send().is_err(), "nobody listens any more");
        let s = open(&d, Duration::from_secs(60));
        let url = s.url.clone();
        drop(s);
        std::thread::sleep(Duration::from_millis(250));
        assert!(Request::get(&url).send().is_err());
    }

    #[test]
    fn the_phone_takes_only_what_is_offered() {
        let d = TestDir::new("transfer-out");
        // (Windows allows no quotes in names)
        let file = d.0.join(if cfg!(windows) { "Ünï '1'.txt" } else { "Ünï \"1\".txt" });
        std::fs::write(&file, "content").unwrap();
        let s = open(&d, Duration::from_secs(60));
        s.status().offer = vec![file.clone(), d.0.join("gone")];
        assert_eq!(get(&format!("{}file/0", s.url)).0, 404, "not in this direction");
        s.status().send = true;
        let list = get(&format!("{}files", s.url)).1;
        assert!(list.contains("Ünï") && !list.contains(d.0.to_str().unwrap()), "no folders: {list}");
        assert_eq!(get(&format!("{}file/0", s.url)), (200, "content".into()));
        for bad in ["file/1", "file/2", "file/-1", "file/../0", "file/"] {
            assert_eq!(get(&format!("{}{bad}", s.url)).0, 404, "{bad}");
        }
    }

    #[test]
    fn a_code_for_the_address() {
        let (n, dark) = qr("http://192.168.100.200:54321/0123456789abcdef0123456789abcdef/").unwrap();
        assert_eq!(dark.len(), n * n);
        assert!(n >= 29 && (0..7).all(|i| dark[i]), "a corner square");
    }
}
