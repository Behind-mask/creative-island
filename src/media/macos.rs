//! macOS: what "Now Playing" in Control Center shows, through Apple's private MediaRemote
//! framework (loaded at run time). Since macOS 15.4 Apple only answers its own apps there;
//! then the app asks Music and Spotify directly with AppleScript instead (macOS asks you
//! once to allow that), which covers those two players but not browsers.

use std::ffi::{c_char, c_void, CStr};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use tiny_skia::Pixmap;

use crate::model::{decode_art, AppEvent, MediaCmd, MediaInfo, Tx};

type CFTypeRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, enc: u32) -> CFTypeRef;
    fn CFDictionaryGetValue(d: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFGetTypeID(v: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFDataGetTypeID() -> usize;
    fn CFDateGetTypeID() -> usize;
    fn CFStringGetLength(s: CFTypeRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(len: isize, enc: u32) -> isize;
    fn CFStringGetCString(s: CFTypeRef, buf: *mut c_char, size: isize, enc: u32) -> u8;
    fn CFNumberGetValue(n: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
    fn CFDataGetLength(d: CFTypeRef) -> isize;
    fn CFDataGetBytePtr(d: CFTypeRef) -> *const u8;
    fn CFDateGetAbsoluteTime(d: CFTypeRef) -> f64;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRetain(v: CFTypeRef) -> CFTypeRef;
    fn CFRelease(v: CFTypeRef);
}

unsafe extern "C" {
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const UTF8: u32 = 0x0800_0100;
const FLOAT64: isize = 6;

type GetInfoFn = unsafe extern "C" fn(*mut c_void, &block2::Block<dyn Fn(CFTypeRef)>);
type SendCommandFn = unsafe extern "C" fn(u32, CFTypeRef) -> u8;

struct MediaRemote {
    get_info: GetInfoFn,
    send: SendCommandFn,
}

impl MediaRemote {
    fn load() -> Option<MediaRemote> {
        unsafe {
            let path = c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote";
            let h = dlopen(path.as_ptr(), 1);
            if h.is_null() {
                return None;
            }
            let get = dlsym(h, c"MRMediaRemoteGetNowPlayingInfo".as_ptr());
            let send = dlsym(h, c"MRMediaRemoteSendCommand".as_ptr());
            if get.is_null() || send.is_null() {
                return None;
            }
            Some(MediaRemote {
                get_info: std::mem::transmute::<*mut c_void, GetInfoFn>(get),
                send: std::mem::transmute::<*mut c_void, SendCommandFn>(send),
            })
        }
    }

    fn send(&self, cmd: MediaCmd) {
        // kMRTogglePlayPause = 2, kMRNextTrack = 4, kMRPreviousTrack = 5
        let code = match cmd {
            MediaCmd::PlayPause => 2,
            MediaCmd::Next => 4,
            MediaCmd::Previous => 5,
            MediaCmd::Refresh => return,
        };
        unsafe {
            (self.send)(code, std::ptr::null());
        }
    }

    /// The now-playing dictionary, read into a MediaInfo (None: nothing, or not allowed).
    fn read(&self, art: &mut (String, Option<Arc<Pixmap>>)) -> Option<MediaInfo> {
        let (tx, rx) = channel::<Option<Snapshot>>();
        let block = RcBlock::new(move |dict: CFTypeRef| {
            let _ = tx.send(if dict.is_null() { None } else { Some(unsafe { Snapshot::from(dict) }) });
        });
        unsafe {
            (self.get_info)(dispatch_get_global_queue(0, 0), &block);
        }
        let snap = rx.recv_timeout(Duration::from_secs(2)).ok().flatten()?;
        if snap.title.is_empty() {
            return None;
        }
        let key = format!("{}\u{1}{}\u{1}{}", snap.title, snap.artist, snap.album);
        if art.0 != key || (art.1.is_none() && snap.artwork.is_some()) {
            art.0 = key;
            art.1 = snap.artwork.as_deref().and_then(decode_art);
        }
        let mut position_at = Instant::now();
        if let Some(age) = snap.age.filter(|a| (0.0..86400.0).contains(a)) {
            position_at = Instant::now().checked_sub(Duration::from_secs_f64(age)).unwrap_or(position_at);
        }
        Some(MediaInfo {
            title: snap.title,
            artist: if snap.artist.is_empty() { snap.album } else { snap.artist },
            app: String::new(),
            playing: snap.rate > 0.0,
            length: snap.duration,
            position: if snap.duration > 0.0 { snap.elapsed.min(snap.duration) } else { 0.0 },
            position_at,
            can_next: true,
            can_prev: true,
            art: art.1.clone(),
        })
    }
}

struct Snapshot {
    title: String,
    artist: String,
    album: String,
    duration: f64,
    elapsed: f64,
    rate: f64,
    age: Option<f64>,
    artwork: Option<Vec<u8>>,
}

unsafe fn key(name: &CStr) -> CFTypeRef {
    unsafe { CFStringCreateWithCString(std::ptr::null(), name.as_ptr(), UTF8) }
}

unsafe fn value(dict: CFTypeRef, name: &CStr) -> CFTypeRef {
    unsafe {
        let k = key(name);
        if k.is_null() {
            return std::ptr::null();
        }
        let v = CFDictionaryGetValue(dict, k);
        CFRelease(k);
        v
    }
}

unsafe fn string(dict: CFTypeRef, name: &CStr) -> String {
    unsafe {
        let v = value(dict, name);
        if v.is_null() || CFGetTypeID(v) != CFStringGetTypeID() {
            return String::new();
        }
        let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(v), UTF8) + 1;
        let mut buf = vec![0 as c_char; size.max(1) as usize];
        if CFStringGetCString(v, buf.as_mut_ptr(), size, UTF8) == 0 {
            return String::new();
        }
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

unsafe fn number(dict: CFTypeRef, name: &CStr) -> f64 {
    unsafe {
        let v = value(dict, name);
        let mut out = 0.0f64;
        if !v.is_null() && CFGetTypeID(v) == CFNumberGetTypeID() {
            CFNumberGetValue(v, FLOAT64, &mut out as *mut f64 as *mut c_void);
        }
        out
    }
}

impl Snapshot {
    unsafe fn from(d: CFTypeRef) -> Snapshot {
        unsafe {
            CFRetain(d);
            let artwork = {
                let v = value(d, c"kMRMediaRemoteNowPlayingInfoArtworkData");
                if !v.is_null() && CFGetTypeID(v) == CFDataGetTypeID() {
                    let n = CFDataGetLength(v).clamp(0, 10_000_000) as usize;
                    Some(std::slice::from_raw_parts(CFDataGetBytePtr(v), n).to_vec())
                } else {
                    None
                }
            };
            let age = {
                let v = value(d, c"kMRMediaRemoteNowPlayingInfoTimestamp");
                (!v.is_null() && CFGetTypeID(v) == CFDateGetTypeID())
                    .then(|| CFAbsoluteTimeGetCurrent() - CFDateGetAbsoluteTime(v))
            };
            let s = Snapshot {
                title: string(d, c"kMRMediaRemoteNowPlayingInfoTitle"),
                artist: string(d, c"kMRMediaRemoteNowPlayingInfoArtist"),
                album: string(d, c"kMRMediaRemoteNowPlayingInfoAlbum"),
                duration: number(d, c"kMRMediaRemoteNowPlayingInfoDuration"),
                elapsed: number(d, c"kMRMediaRemoteNowPlayingInfoElapsedTime"),
                rate: number(d, c"kMRMediaRemoteNowPlayingInfoPlaybackRate"),
                age,
                artwork,
            };
            CFRelease(d);
            s
        }
    }
}

// -- the AppleScript way (Music and Spotify) ---------------------------------

const SCRIPT: &str = r#"
set sep to (ASCII character 31)
on report(appName, st, t, a, al, d, p)
    return appName & (ASCII character 31) & st & (ASCII character 31) & t & (ASCII character 31) & a & (ASCII character 31) & al & (ASCII character 31) & d & (ASCII character 31) & p
end report
set out to ""
if application "Spotify" is running then
    tell application "Spotify"
        if player state is not stopped then
            set out to my report("Spotify", player state as string, name of current track, artist of current track, album of current track, (duration of current track) / 1000, player position) & sep & (artwork url of current track)
            if player state is playing then return out
        end if
    end tell
end if
if application "Music" is running then
    tell application "Music"
        if player state is not stopped then
            return my report("Music", player state as string, name of current track, artist of current track, album of current track, duration of current track, player position) & sep & ""
        end if
    end tell
end if
return out
"#;

fn osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").arg("-e").arg(script)
        .stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
}

fn num(s: &str) -> f64 {
    s.trim().replace(',', ".").parse().unwrap_or(0.0)
}

fn read_script(art: &mut (String, Option<Arc<Pixmap>>)) -> Option<(MediaInfo, String)> {
    let out = osascript(SCRIPT)?;
    let f: Vec<&str> = out.split('\u{1f}').collect();
    if f.len() < 8 || f[2].is_empty() {
        return None;
    }
    let (app, state, title, artist, album, dur, pos, art_url) = (f[0], f[1], f[2], f[3], f[4], num(f[5]), num(f[6]), f[7]);
    let key = format!("{title}\u{1}{artist}\u{1}{album}");
    if art.0 != key {
        art.0 = key;
        art.1 = if art_url.starts_with("https://") {
            crate::sys::fetch(art_url).ok().and_then(|b| decode_art(&b))
        } else {
            None
        };
    }
    Some((
        MediaInfo {
            title: title.to_string(),
            artist: if artist.is_empty() { album.to_string() } else { artist.to_string() },
            app: app.to_string(),
            playing: state == "playing",
            length: dur,
            position: if dur > 0.0 { pos.min(dur) } else { 0.0 },
            position_at: Instant::now(),
            can_next: true,
            can_prev: true,
            art: art.1.clone(),
        },
        app.to_string(),
    ))
}

fn script_command(app: &str, cmd: MediaCmd) {
    let verb = match cmd {
        MediaCmd::PlayPause => "playpause",
        MediaCmd::Next => "next track",
        MediaCmd::Previous => "previous track",
        MediaCmd::Refresh => return,
    };
    if app == "Spotify" || app == "Music" {
        let _ = osascript(&format!("tell application \"{app}\" to {verb}"));
    }
}

pub fn start(tx: Tx) -> Option<Sender<MediaCmd>> {
    let (ctx, crx) = channel::<MediaCmd>();
    std::thread::Builder::new()
        .name("now-playing".into())
        .spawn(move || {
            let mr = MediaRemote::load();
            let mut use_mr = mr.is_some();
            let mut tried_mr = 0;
            let mut last: Option<MediaInfo> = None;
            let mut art = (String::new(), None);
            let mut script_app = String::new();
            loop {
                let wait = if use_mr { 700 } else { 1500 };
                match crx.recv_timeout(Duration::from_millis(wait)) {
                    Ok(cmd) => match (&mr, use_mr) {
                        (Some(m), true) => m.send(cmd),
                        _ => script_command(&script_app, cmd),
                    },
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let info = match (&mr, use_mr) {
                    (Some(m), true) => {
                        let i = m.read(&mut art);
                        // nothing ever comes back on macOS 15.4 and later: switch over
                        if i.is_none() && last.is_none() {
                            tried_mr += 1;
                            if tried_mr >= 3 && tried_mr % 3 == 0 {
                                if let Some((i, app)) = read_script(&mut art) {
                                    use_mr = false;
                                    script_app = app;
                                    Some(i)
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            tried_mr = 0;
                            i
                        }
                    }
                    _ => read_script(&mut art).map(|(i, app)| {
                        script_app = app;
                        i
                    }),
                };
                let same = match (&info, &last) {
                    (Some(a), Some(b)) => a.same_as(b),
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    last = info.clone();
                    if tx.send_event(AppEvent::Media(info)).is_err() {
                        return;
                    }
                }
            }
        })
        .ok()?;
    Some(ctx)
}
