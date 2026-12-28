//! Files between this computer and a phone, over the home network. While a session is open, a
//! small web server answers there. The QR code holds its address and, behind the "#", a random key
//! of 256 bits, which a browser never sends. Anyone may have the page; everything after it, also
//! names and questions, is encrypted with that key (ChaCha20-Poly1305), and what was not is refused.
//! The page itself comes over plain HTTP: this holds against those who listen, not against someone
//! who can change what goes through the network. The session ends by itself.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::AeadInOut;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit};
use serde_json::{json, Value};

use crate::i18n::t;

/// A session lasts this long.
pub const LIFE: Duration = Duration::from_secs(10 * 60);
/// The largest file to take.
const MOST: u64 = 4 << 30;
const HEAD: u64 = 16 << 10; // a request without its body
/// Files go in pieces of this size, each a message of its own.
const PIECE: u64 = 2 << 20;
const NONCE: usize = 12;
const TAG: usize = 16;
/// So many questions in one session (each only once).
const QUESTIONS: usize = 1 << 18;
const AT_ONCE: usize = 8;
const SILENCE: Duration = Duration::from_secs(30);
const TELL_EVERY: Duration = Duration::from_millis(150);
const PAGE: &str = include_str!("transfer.html");
const SCRIPT: &str = include_str!("transfer.js");
/// The page may do nothing but speak to this server.
const RULES: &str = "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'\r\n";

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

/// A file on its way.
struct Way {
    row: usize, // in the status
    path: PathBuf,
    /// Its name until it is whole. None: it goes to the phone.
    half: Option<PathBuf>,
    /// None: it has arrived, or it broke off.
    file: Option<std::fs::File>,
    size: u64,
    /// The pieces that are through.
    next: u64,
    last: Instant,
    told: Instant,
}

impl Way {
    fn pieces(&self) -> u64 {
        self.size.div_ceil(PIECE)
    }

    fn length(&self, n: u64) -> u64 {
        (self.size - n * PIECE).min(PIECE)
    }
}

struct Shared {
    cipher: ChaCha20Poly1305,
    /// The nonces of the questions so far: a copy of one is no question.
    asked: Mutex<HashSet<[u8; NONCE]>>,
    ways: Mutex<HashMap<u32, Arc<Mutex<Way>>>>,
    names: AtomicU32,
    folder: PathBuf,
    ends: Instant,
    most: u64,
    over: AtomicBool,
    busy: AtomicUsize,
    status: Mutex<Status>,
    /// Something in the status is new.
    tell: Box<dyn Fn() + Send + Sync>,
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn status(&self) -> MutexGuard<'_, Status> {
        hold(&self.status)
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
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind((ip, 0)).map_err(|e| e.to_string())?;
        // (looked at a few times a second, so that the session can end)
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let url = format!("http://{at}/#{}", in_letters(&key));
        let shared = Arc::new(Shared {
            cipher: ChaCha20Poly1305::new(&key.into()), asked: Mutex::default(), ways: Mutex::default(), names: AtomicU32::new(1),
            folder, ends: Instant::now() + life, most, over: AtomicBool::new(false), busy: AtomicUsize::new(0),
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

/// Bytes as letters that may stand in an address (base64url).
fn in_letters(b: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    b.chunks(3).flat_map(|c| {
        let v = c.iter().fold(0u32, |v, b| v << 8 | *b as u32) << (8 * (3 - c.len()));
        (0..=c.len()).map(move |i| ALL[(v >> (18 - 6 * i) & 63) as usize] as char)
    }).collect()
}

fn serve(l: &TcpListener, s: &Arc<Shared>) {
    // (what is on its way at the end still arrives)
    while !s.over.load(Ordering::Relaxed) && (Instant::now() < s.ends || s.under_way()) {
        s.give_up(SILENCE);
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
            Err(_) => std::thread::sleep(Duration::from_millis(if s.under_way() { 5 } else { 100 })),
        }
    }
    s.give_up(Duration::ZERO);
    (s.tell)();
}

// -- one request --------------------------------------------------------------

fn head(c: &mut TcpStream, status: &str, kind: &str, length: u64, more: &str) -> std::io::Result<()> {
    write!(c, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n{more}\r\n")
}

fn reply(c: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    head(c, status, kind, body.len() as u64, if kind.starts_with("text/html") { RULES } else { "" })?;
    c.write_all(body)?;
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
                return reply(&mut c, "400 Bad Request", "text/plain", b"");
            }
            if l == "\r\n" || l == "\n" {
                break;
            }
            if let Some((_, v)) = l.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case("content-length")) {
                length = v.trim().parse::<u64>().ok();
            }
            lines += 1;
            if lines > 100 {
                return reply(&mut c, "400 Bad Request", "text/plain", b"");
            }
        }
    }
    let mut parts = first.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return reply(&mut c, "400 Bad Request", "text/plain", b"");
    };
    match (method, target) {
        ("GET", "/") if Instant::now() < s.ends => reply(&mut c, "200 OK", "text/html; charset=utf-8", page().as_bytes()),
        ("POST", "/do") => {
            let Some(length) = length else { return reply(&mut c, "411 Length Required", "text/plain", b"") };
            if length > PIECE + HEAD {
                return reply(&mut c, "413 Content Too Large", "text/plain", b"");
            }
            let mut body = Vec::new();
            (&mut from).take(length).read_to_end(&mut body)?;
            match s.opened(body).filter(|_| !s.over.load(Ordering::Relaxed)) {
                Some((nonce, what, bytes)) => {
                    let (say, more) = s.asked(&what, &bytes).unwrap_or_else(|| (json!({ "error": "no" }), Vec::new()));
                    match s.closed(&nonce, &say, &more) {
                        Some(all) => reply(&mut c, "200 OK", "application/octet-stream", &all),
                        None => reply(&mut c, "500 Internal Server Error", "text/plain", b""),
                    }
                }
                None => reply(&mut c, "403 Forbidden", "text/plain", b""),
            }
        }
        _ => reply(&mut c, "404 Not Found", "text/plain", b""),
    }
}

fn page() -> String {
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut out = PAGE.replace("{lang}", crate::i18n::current().code());
    out = out.replace("{dir}", if crate::i18n::current() == crate::i18n::Lang::Ar { "rtl" } else { "ltr" });
    for k in ["phone.title", "phone.choose", "phone.take", "phone.none", "phone.sending", "phone.sent", "phone.failed", "phone.over", "phone.taking", "phone.ready"] {
        out = out.replace(&format!("{{{k}}}"), &safe(t(k)));
    }
    out.replace("{piece}", &PIECE.to_string()).replace("{script}", SCRIPT)
}

// -- messages -----------------------------------------------------------------
//
// A nonce, what is encrypted and its tag. In it: how long the JSON is (four bytes, the lowest first), the
// JSON, and perhaps a piece of a file.

impl Shared {
    /// A question of the phone. None: it is not from someone with the key, or it was there before.
    fn opened(&self, mut all: Vec<u8>) -> Option<([u8; NONCE], Value, Vec<u8>)> {
        if all.len() < NONCE + TAG {
            return None;
        }
        let mut text = all.split_off(NONCE);
        let nonce: [u8; NONCE] = all.try_into().ok()?;
        self.cipher.decrypt_in_place(&nonce.into(), b"phone", &mut text).ok()?;
        {
            let mut asked = hold(&self.asked);
            if asked.len() >= QUESTIONS || !asked.insert(nonce) {
                return None;
            }
        }
        let long = u32::from_le_bytes(text.get(..4)?.try_into().ok()?) as usize;
        let end = long.checked_add(4)?;
        let what = serde_json::from_slice(text.get(4..end)?).ok()?;
        Some((nonce, what, text.split_off(end)))
    }

    /// The answer to the question with this nonce: it fits no other.
    fn closed(&self, to: &[u8; NONCE], say: &Value, more: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).ok()?;
        let say = say.to_string();
        let mut text = Vec::with_capacity(4 + say.len() + more.len() + TAG);
        text.extend_from_slice(&(say.len() as u32).to_le_bytes());
        text.extend_from_slice(say.as_bytes());
        text.extend_from_slice(more);
        self.cipher.encrypt_in_place(&nonce.into(), &[b"computer", &to[..]].concat(), &mut text).ok()?;
        Some([&nonce[..], &text].concat())
    }

    /// What the phone asked for. None: that can't be done.
    fn asked(&self, what: &Value, bytes: &[u8]) -> Option<(Value, Vec<u8>)> {
        let open = Instant::now() < self.ends;
        let way = || hold(&self.ways).get(&u32::try_from(what["id"].as_u64()?).ok()?).cloned();
        let only = |v: Value| Some((v, Vec::new()));
        match what["do"].as_str()? {
            "files" if open => {
                let new = !std::mem::replace(&mut self.status().seen, true);
                if new {
                    (self.tell)();
                }
                let st = self.status();
                let files: Vec<_> = st.offer.iter().filter(|_| st.send).map(|p| json!({
                    "name": p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                    "size": std::fs::metadata(p).map(|m| crate::shelf::size_text(m.len())).unwrap_or_default(),
                })).collect();
                only(json!({ "send": st.send, "files": files }))
            }
            "new" if open && !self.status().send => {
                let size = what["size"].as_u64()?;
                if size > self.most {
                    return only(json!({ "error": "large" }));
                }
                let id = self.take_in(&clean(what["name"].as_str()?), size).ok()?;
                only(json!({ "id": id }))
            }
            "piece" => {
                self.put(&mut hold(&*way()?), what["n"].as_u64()?, bytes)?;
                only(json!({}))
            }
            "take" if open => {
                let i = usize::try_from(what["file"].as_u64()?).ok()?;
                let path = {
                    let st = self.status();
                    st.offer.get(i).filter(|_| st.send)?.clone()
                };
                let (id, size) = self.hand_over(path).ok()?;
                only(json!({ "id": id, "size": size }))
            }
            "get" => Some((json!({}), self.fetch(&mut hold(&*way()?), what["n"].as_u64()?)?)),
            _ => None,
        }
    }

    // -- files on their way ---------------------------------------------------

    fn go(&self, name: &str, path: PathBuf, half: Option<PathBuf>, file: std::fs::File, size: u64) -> u32 {
        let now = Instant::now();
        let way = Way { row: self.begin(name, &path), path, half, file: Some(file), size, next: 0, last: now, told: now };
        let id = self.names.fetch_add(1, Ordering::Relaxed);
        let way = Arc::new(Mutex::new(way));
        hold(&self.ways).insert(id, way.clone());
        self.arrived(&mut hold(&way)); // (an empty one has no pieces)
        id
    }

    /// Take a file in. It has its name only once it is whole.
    fn take_in(&self, name: &str, size: u64) -> std::io::Result<u32> {
        std::fs::create_dir_all(&self.folder)?;
        // an empty file holds the name, so that nothing is ever written over
        let path = free_name(&self.folder, name)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let half = path.with_file_name(format!(".{name}.part"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&half) {
            Ok(f) => Ok(self.go(&name, path, Some(half), f, size)),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    fn hand_over(&self, path: PathBuf) -> std::io::Result<(u32, u64)> {
        let file = std::fs::File::open(&path)?;
        let about = file.metadata()?;
        if !about.is_file() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok((self.go(&name, path, None, file, about.len()), about.len()))
    }

    /// Piece `n` of a file from the phone. One that is here already is fine: the phone may not have heard so.
    fn put(&self, w: &mut Way, n: u64, bytes: &[u8]) -> Option<()> {
        w.half.as_ref()?;
        if n < w.next {
            return (w.file.is_some() || w.next == w.pieces()).then_some(());
        }
        if n != w.next || n >= w.pieces() || bytes.len() as u64 != w.length(n) || self.over.load(Ordering::Relaxed) {
            return None;
        }
        if w.file.as_mut()?.write_all(bytes).is_err() {
            self.broke(w);
            return None;
        }
        self.through(w)
    }

    /// Piece `n` of a file for the phone: the next one, or again the last one.
    fn fetch(&self, w: &mut Way, n: u64) -> Option<Vec<u8>> {
        if w.half.is_some() || n >= w.pieces() || n > w.next || n + 1 < w.next {
            return None;
        }
        let mut bytes = vec![0; w.length(n) as usize];
        let all = w.next == w.pieces();
        let read = match &mut w.file {
            Some(f) => f.seek(SeekFrom::Start(n * PIECE)).and_then(|_| f.read_exact(&mut bytes)),
            // (all of it was sent, but the last piece did not get there)
            None if all => std::fs::File::open(&w.path).and_then(|mut f| f.seek(SeekFrom::Start(n * PIECE)).and_then(|_| f.read_exact(&mut bytes))),
            None => return None,
        };
        if read.is_err() {
            self.broke(w);
            return None;
        }
        if n == w.next {
            self.through(w)?;
        }
        Some(bytes)
    }

    fn through(&self, w: &mut Way) -> Option<()> {
        w.next += 1;
        w.last = Instant::now();
        if w.next < w.pieces() {
            if w.told.elapsed() >= TELL_EVERY {
                w.told = w.last;
                self.set(w.row, Part::Moving((w.next * PIECE) as f32 / w.size as f32));
            }
            return Some(());
        }
        self.arrived(w)
    }

    /// With the last piece a file gets its name.
    fn arrived(&self, w: &mut Way) -> Option<()> {
        if w.next < w.pieces() {
            return Some(());
        }
        let file = w.file.take()?;
        if let Some(half) = &w.half {
            let whole = file.sync_all();
            drop(file);
            if whole.and_then(|_| std::fs::rename(half, &w.path)).is_err() {
                w.next = 0;
                self.broke(w);
                return None;
            }
        }
        self.set(w.row, Part::Done);
        Some(())
    }

    /// Nothing is left of a file that did not come as a whole.
    fn broke(&self, w: &mut Way) {
        w.file = None;
        if let Some(half) = &w.half {
            let _ = std::fs::remove_file(half);
            let _ = std::fs::remove_file(&w.path);
        }
        self.set(w.row, Part::Failed);
    }

    fn all_ways(&self) -> Vec<Arc<Mutex<Way>>> {
        hold(&self.ways).values().cloned().collect()
    }

    fn under_way(&self) -> bool {
        self.all_ways().iter().any(|w| hold(w).file.is_some())
    }

    /// Whatever has stood still for so long will not go on.
    fn give_up(&self, after: Duration) {
        for w in self.all_ways() {
            let mut w = hold(&w);
            if w.file.is_some() && w.last.elapsed() >= after {
                self.broke(&mut w);
            }
        }
    }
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

    fn cipher(url: &str) -> ChaCha20Poly1305 {
        let letter = |c: u8| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".iter().position(|l| *l == c).unwrap() as u32;
        let key: Vec<u8> = url.split_once('#').unwrap().1.as_bytes().chunks(4)
            .flat_map(|c| (c.iter().fold(0, |v, c| v << 6 | letter(*c)) << (6 * (4 - c.len()))).to_be_bytes()[1..c.len()].to_vec()).collect();
        ChaCha20Poly1305::new_from_slice(&key).unwrap()
    }

    /// Any bytes to /do, and what comes back: the status and the body.
    fn post(url: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let host = url.strip_prefix("http://").unwrap().split('/').next().unwrap();
        let Ok(mut c) = TcpStream::connect(host) else { return (0, Vec::new()) };
        write!(c, "POST /do HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()).unwrap();
        c.write_all(body).unwrap();
        let mut all = Vec::new();
        let _ = c.read_to_end(&mut all);
        let at = all.windows(4).position(|w| w == b"\r\n\r\n").map_or(all.len(), |i| i + 4);
        let status = String::from_utf8_lossy(&all[..at]).split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
        (status, all.split_off(at))
    }

    fn message(url: &str, nonce: [u8; NONCE], what: &Value, bytes: &[u8]) -> Vec<u8> {
        let what = what.to_string();
        let mut text = [&(what.len() as u32).to_le_bytes()[..], what.as_bytes(), bytes].concat();
        cipher(url).encrypt_in_place(&nonce.into(), b"phone", &mut text).unwrap();
        [&nonce[..], &text].concat()
    }

    /// Ask as the phone does. None: refused.
    fn ask(url: &str, what: Value, bytes: &[u8]) -> Option<(Value, Vec<u8>)> {
        let mut nonce = [0; NONCE];
        getrandom::fill(&mut nonce).unwrap();
        let (status, mut all) = post(url, &message(url, nonce, &what, bytes));
        if status != 200 {
            return None;
        }
        let mut text = all.split_off(NONCE);
        let theirs: [u8; NONCE] = all.try_into().unwrap();
        cipher(url).decrypt_in_place(&theirs.into(), &[b"computer", &nonce[..]].concat(), &mut text).unwrap();
        let long = 4 + u32::from_le_bytes(text[..4].try_into().unwrap()) as usize;
        let say: Value = serde_json::from_slice(&text[4..long]).unwrap();
        say["error"].is_null().then(|| (say, text.split_off(long)))
    }

    fn give(url: &str, name: &str, body: &[u8]) -> bool {
        let Some((v, _)) = ask(url, json!({ "do": "new", "name": name, "size": body.len() }), b"") else { return false };
        body.chunks(PIECE as usize).enumerate().all(|(n, b)| ask(url, json!({ "do": "piece", "id": v["id"], "n": n }), b).is_some())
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
    fn only_with_the_key() {
        let d = TestDir::new("transfer-key");
        let s = open(&d, Duration::from_secs(60));
        let (root, key) = s.url.split_once('#').unwrap();
        assert_eq!(key.len(), 43);
        let (status, page) = get(root);
        assert!(status == 200 && page.contains("<html") && !page.contains("{phone") && !page.contains("{script}") && !page.contains("{piece}"));
        assert!(!page.contains(key), "it is not told");
        assert!(!s.status().seen, "whoever has only the page is nobody");
        for bad in ["files", "do", "file/0", "../x"] {
            assert_eq!(get(&format!("{root}{bad}")).0, 404, "{bad}");
        }
        // another key, nothing, too little, and a message that was changed
        let new = json!({ "do": "new", "name": "x", "size": 0 });
        let other = format!("{root}#{}", in_letters(&[7; 32]));
        assert!(ask(&other, new.clone(), b"").is_none());
        let good = message(&s.url, [1; NONCE], &new, b"");
        for i in [0, NONCE, good.len() - 1] {
            let mut bad = good.clone();
            bad[i] ^= 1;
            assert_eq!(post(&s.url, &bad).0, 403, "{i}");
        }
        assert_eq!([post(&s.url, b"").0, post(&s.url, &good[..20]).0, post(&s.url, &vec![0; (PIECE + HEAD) as usize + 1]).0], [403, 403, 413]);
        assert!(files(&d).is_empty() && !s.status().seen);
        // the same message is good only once: nobody can send a copy
        assert_eq!([post(&s.url, &good).0, post(&s.url, &good).0], [200, 403]);
        assert_eq!(files(&d), ["x"]);
        assert!(ask(&s.url, json!({ "do": "files" }), b"").is_some() && s.status().seen);
    }

    #[test]
    fn nothing_readable_goes_through_the_network() {
        let d = TestDir::new("transfer-secret");
        std::fs::write(d.0.join("Payslip.txt"), "salary salary salary").unwrap();
        let s = open(&d, Duration::from_secs(60));
        (s.status().send, s.status().offer) = (true, vec![d.0.join("Payslip.txt")]);
        let sent = message(&s.url, [2; NONCE], &json!({ "do": "take", "file": 0 }), b"");
        let (_, list) = post(&s.url, &message(&s.url, [3; NONCE], &json!({ "do": "files" }), b""));
        let id = ask(&s.url, json!({ "do": "take", "file": 0 }), b"").unwrap().0["id"].clone();
        let (_, piece) = post(&s.url, &message(&s.url, [4; NONCE], &json!({ "do": "get", "id": id, "n": 0 }), b""));
        assert!(piece.len() > 20 + NONCE + TAG);
        for all in [sent, list, piece] {
            let text = String::from_utf8_lossy(&all).into_owned();
            assert!(!["Payslip", "salary", "take", "files"].iter().any(|w| text.contains(w)), "{text}");
        }
    }

    #[test]
    fn uploads_land_whole_and_next_to_others() {
        let d = TestDir::new("transfer-in");
        std::fs::write(d.0.join("a.txt"), "mine").unwrap();
        let s = Session::start_at(Ipv4Addr::LOCALHOST.into(), d.0.clone(), Duration::from_secs(60), 5 << 20, || {}).unwrap();
        assert!(give(&s.url, "../../a.txt", b"one") && give(&s.url, "a.txt", b"two") && give(&s.url, "é b", b""));
        assert_eq!(files(&d), ["a (2).txt", "a (3).txt", "a.txt", "é b"]);
        assert_eq!(std::fs::read_to_string(d.0.join("a.txt")).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(d.0.join("a (3).txt")).unwrap(), "two");
        // several pieces
        let large: Vec<u8> = (0..PIECE as u32 * 2 + 77).map(|i| (i * 31 >> 7) as u8).collect();
        assert!(give(&s.url, "large", &large));
        assert!(std::fs::read(d.0.join("large")).unwrap() == large);
        assert!(!give(&s.url, "big", &vec![0; (5 << 20) + 1]));
        assert_eq!(files(&d).len(), 5);
        assert!(s.status().moved.iter().all(|m| m.part == Part::Done));
        s.status().send = true;
        assert!(!give(&s.url, "no", b"x"), "not while the phone is to take files");
    }

    #[test]
    fn pieces_come_in_order_and_one_may_come_twice() {
        let d = TestDir::new("transfer-order");
        let s = Session::start_at(Ipv4Addr::LOCALHOST.into(), d.0.clone(), Duration::from_secs(60), 5 << 20, || {}).unwrap();
        let id = ask(&s.url, json!({ "do": "new", "name": "x", "size": PIECE + 3 }), b"").unwrap().0["id"].clone();
        let put = |n: u64, b: &[u8]| ask(&s.url, json!({ "do": "piece", "id": id, "n": n }), b).is_some();
        let first = vec![1; PIECE as usize];
        assert!(!put(1, b"end") && !put(0, b"short") && put(0, &first) && put(0, &first));
        assert!(!put(1, b"long!") && put(1, b"end") && put(1, b"end") && !put(2, b""));
        assert_eq!((files(&d), std::fs::metadata(d.0.join("x")).unwrap().len()), (vec!["x".to_string()], PIECE + 3));
        assert!(ask(&s.url, json!({ "do": "piece", "id": 99, "n": 0 }), b"").is_none());
        assert!(ask(&s.url, json!({ "do": "get", "id": id, "n": 0 }), b"").is_none(), "what the phone sent is not to be had back");
    }

    #[test]
    fn a_broken_upload_leaves_nothing() {
        let d = TestDir::new("transfer-broken");
        let s = open(&d, Duration::from_secs(60));
        let begin = || ask(&s.url, json!({ "do": "new", "name": "half.bin", "size": 500 }), b"").unwrap().0["id"].clone();
        let id = begin();
        assert_eq!(files(&d), [".half.bin.part", "half.bin"]);
        s.shared.give_up(Duration::from_secs(20));
        assert_eq!(files(&d).len(), 2, "it may still come");
        s.shared.give_up(Duration::ZERO);
        assert_eq!(s.status().moved[0].part, Part::Failed);
        assert!(files(&d).is_empty(), "{:?}", files(&d));
        assert!(ask(&s.url, json!({ "do": "piece", "id": id, "n": 0 }), &[0; 500]).is_none());
        // the same when the session is closed meanwhile
        begin();
        assert_eq!(files(&d).len(), 2);
        drop(s);
        until(|| files(&d).is_empty());
    }

    #[test]
    fn what_is_on_its_way_at_the_end_still_arrives() {
        let d = TestDir::new("transfer-late");
        let s = open(&d, Duration::from_secs(3));
        let id = ask(&s.url, json!({ "do": "new", "name": "late", "size": 3 }), b"").unwrap().0["id"].clone();
        until(|| s.left().is_zero());
        std::thread::sleep(Duration::from_millis(250));
        assert!(ask(&s.url, json!({ "do": "files" }), b"").is_none() && !give(&s.url, "new", b"x"), "but nothing else");
        assert!(ask(&s.url, json!({ "do": "piece", "id": id, "n": 0 }), b"abc").is_some());
        assert_eq!(files(&d), ["late"]);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(post(&s.url, b"").0, 0, "nobody listens any more");
    }

    /// The page's own script against this server (where there is Node to run it).
    #[test]
    fn the_phones_script_and_this_understand_each_other() {
        let d = TestDir::new("transfer-script");
        let s = Session::start_at(Ipv4Addr::LOCALHOST.into(), d.0.join("in"), Duration::from_secs(60), 50 << 20, || {}).unwrap();
        let test = r##"
(async () => {
  const same = (a, b) => { if (Buffer.compare(Buffer.from(a), Buffer.from(b))) throw new Error("not the same"); };
  const hex = s => Uint8Array.from(Buffer.from(s, "hex"));
  // the example of RFC 8439, 2.8.2
  const text = Buffer.from("Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.");
  const all = new Uint8Array(28 + text.length);
  all.set(text, 12);
  const key = hex("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f"), about = hex("50515253c0c1c2c3c4c5c6c7");
  seal(key, about, all, hex("070000004041424344454647"));
  same(all.slice(-16), hex("1ae10b594f09e26a7e902ecbd0600691"));
  same(open(key, about, all.slice()), text);
  const [root, hash] = URL_.split("#"), line = new Line(keyOf("#" + hash), PIECE_, root);
  const large = new Uint8Array(PIECE_ * 2 + 12345).map((_, i) => i * 7 >> 3), seen = [];
  await line.give(new File([large], "Straße 1.bin"), p => seen.push(p));
  await line.give(new File([], "empty"), () => 0);
  if (seen.length !== 3 || seen[2] !== 1) throw new Error("steps: " + seen);
  console.log("given");
  while (!(await line.ask({ do: "files" })).said.send) await new Promise(r => setTimeout(r, 50));
  const { said } = await line.ask({ do: "files" });
  if (said.files[0].name !== "Straße 1.bin") throw new Error(JSON.stringify(said));
  same(await (await line.take(0, () => 0)).arrayBuffer(), large);
  if ((await line.take(1, () => 0)).size) throw new Error("not empty");
  const wrong = new Line(new Uint8Array(32), PIECE_, root);
  if (await wrong.ask({ do: "files" }).then(() => true, () => false)) throw new Error("any key will do");
})().catch(e => { console.error(e); process.exit(1); });
"##.replace("URL_", &format!("{:?}", s.url)).replace("PIECE_", &PIECE.to_string());
        let file = d.0.join("test.js");
        std::fs::write(&file, format!("const {{ File }} = require(\"node:buffer\");\n{}\n{test}", SCRIPT.replace("\"use strict\";", ""))).unwrap();
        let Ok(mut node) = std::process::Command::new("node").arg(&file).stdout(std::process::Stdio::piped()).spawn() else {
            return println!("no Node here: not tried");
        };
        let mut said = String::new();
        BufReader::new(node.stdout.take().unwrap()).read_line(&mut said).unwrap();
        if said.trim() == "given" {
            let mut st = s.status();
            (st.offer, st.send) = (vec![d.0.join("in/Straße 1.bin"), d.0.join("in/empty")], true);
        }
        assert!(node.wait().unwrap().success());
        assert!(s.status().moved.len() == 4 && s.status().moved.iter().all(|m| m.part == Part::Done));
    }

    #[test]
    fn it_ends() {
        let d = TestDir::new("transfer-end");
        // (long enough for the first request on a computer that is busy)
        let s = open(&d, Duration::from_secs(3));
        assert!(ask(&s.url, json!({ "do": "files" }), b"").is_some());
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
        let take = |i: Value| ask(&s.url, json!({ "do": "take", "file": i }), b"").map(|a| a.0);
        assert!(take(json!(0)).is_none(), "not in this direction");
        s.status().send = true;
        let list = ask(&s.url, json!({ "do": "files" }), b"").unwrap().0.to_string();
        assert!(list.contains("Ünï") && !list.contains(d.0.to_str().unwrap()), "no folders: {list}");
        let id = take(json!(0)).unwrap()["id"].clone();
        let get = |n: u64| ask(&s.url, json!({ "do": "get", "id": id, "n": n }), b"").map(|a| a.1);
        assert!(get(1).is_none() && get(0).unwrap() == b"content" && get(0).unwrap() == b"content", "the last piece also twice");
        assert_eq!(s.status().moved[0].part, Part::Done);
        for bad in [json!(1), json!(2), json!(-1), json!("../0"), json!(null)] {
            assert!(take(bad.clone()).is_none(), "{bad}");
        }
        assert!(ask(&s.url, json!({ "do": "piece", "id": id, "n": 0 }), b"changed").is_none(), "nor changed");
    }

    /// To try it with a real browser or phone: TRY_TRANSFER=/some/folder cargo test try_transfer -- --ignored --nocapture
    /// The files in the folder are offered once something has come in ("in").
    #[test]
    #[ignore]
    fn try_transfer() {
        let Some(d) = std::env::var_os("TRY_TRANSFER").map(PathBuf::from) else { return };
        let s = Session::start_at(own_address().unwrap(), d.join("in"), Duration::from_secs(150), MOST, || {}).unwrap();
        std::fs::write(d.join("url"), &s.url).unwrap();
        while !s.left().is_zero() && !d.join("stop").exists() {
            let mut st = s.status();
            if !st.send && st.moved.first().is_some_and(|m| m.part == Part::Done) {
                st.offer = std::fs::read_dir(d.join("in")).unwrap().map(|e| e.unwrap().path()).collect();
                st.send = true;
            }
            drop(st);
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{:?}", s.status().moved);
    }

    #[test]
    fn a_code_for_the_address() {
        let (n, dark) = qr("http://192.168.100.200:54321/#0123456789abcdef0123456789abcdef0123456789a").unwrap();
        assert_eq!(dark.len(), n * n);
        assert!(n >= 29 && (0..7).all(|i| dark[i]), "a corner square");
    }
}
