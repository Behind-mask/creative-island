//! Windows 10 and 11: what the media flyout shows (Global System Media Transport Controls):
//! Spotify, browsers, the Media Player app... Read twice a second on a thread of its own.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use crate::model::{decode_covers, Covers, seek_target, AppEvent, MediaCmd, MediaInfo, Tx, SEEK_CHECK};

pub fn start(tx: Tx) -> Option<Sender<MediaCmd>> {
    let (ctx, crx) = channel::<MediaCmd>();
    std::thread::Builder::new()
        .name("gsmtc".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let manager = match Manager::RequestAsync().and_then(|op| op.join()) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("creative-island: media controls not available: {e}");
                    return;
                }
            };
            let mut last: Option<MediaInfo> = None;
            let mut art: (String, Option<Covers>) = (String::new(), None);
            let mut check: Option<Instant> = None; // when to look where a seek has led
            loop {
                match crx.recv_timeout(Duration::from_millis(500)) {
                    Ok(cmd) => {
                        if let Ok(s) = manager.GetCurrentSession() {
                            let _ = match cmd {
                                MediaCmd::PlayPause => s.TryTogglePlayPauseAsync().map(|_| ()),
                                MediaCmd::Next => s.TrySkipNextAsync().map(|_| ()),
                                MediaCmd::Previous => s.TrySkipPreviousAsync().map(|_| ()),
                                MediaCmd::Seek(to) => {
                                    check = Some(Instant::now() + SEEK_CHECK);
                                    seek(&s, to)
                                }
                                MediaCmd::Refresh => Ok(()),
                            };
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if check.is_some_and(|t| t <= Instant::now()) {
                    check = None;
                    last = None; // the window shows where it asked to go: tell it in any case
                }
                let info = manager.GetCurrentSession().ok().and_then(|s| read(&s, &mut art).ok().flatten());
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

fn seek(s: &Session, to: f64) -> windows::core::Result<()> {
    let tl = s.GetTimelineProperties()?;
    let (start, end) = (tl.StartTime()?.duration, tl.EndTime()?.duration);
    let to = seek_target(to, (end - start) as f64 / 1e7);
    s.TryChangePlaybackPositionAsync(start + (to * 1e7) as i64).map(|_| ())
}

/// 100-nanosecond ticks since 1601 (Windows FILETIME) for now.
fn filetime_now() -> i64 {
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (unix.as_nanos() / 100) as i64 + 11_644_473_600 * 10_000_000
}

fn read(s: &Session, art: &mut (String, Option<Covers>)) -> windows::core::Result<Option<MediaInfo>> {
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title()?.to_string_lossy();
    if title.is_empty() {
        return Ok(None);
    }
    let artist = props.Artist()?.to_string_lossy();
    let album = props.AlbumTitle().map(|a| a.to_string_lossy()).unwrap_or_default();
    let playback = s.GetPlaybackInfo()?;
    let playing = playback.PlaybackStatus()? == Status::Playing;
    let (can_next, can_prev, can_seek) = match playback.Controls() {
        Ok(c) => (
            c.IsNextEnabled().unwrap_or(false),
            c.IsPreviousEnabled().unwrap_or(false),
            c.IsPlaybackPositionEnabled().unwrap_or(false),
        ),
        Err(_) => (false, false, false),
    };
    let (mut length, mut position, mut position_at) = (0.0f64, 0.0f64, Instant::now());
    if let Ok(tl) = s.GetTimelineProperties() {
        let start = tl.StartTime().map(|t| t.duration).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.duration).unwrap_or(0);
        length = (end - start).max(0) as f64 / 1e7;
        position = (tl.Position().map(|t| t.duration).unwrap_or(0) - start).max(0) as f64 / 1e7;
        // the position is as of the last update: find that moment on our clock
        if let Ok(upd) = tl.LastUpdatedTime() {
            let ago = (filetime_now() - upd.universal_time).max(0) as f64 / 1e7;
            if ago < 24.0 * 3600.0 {
                position_at = Instant::now().checked_sub(Duration::from_secs_f64(ago)).unwrap_or(position_at);
            }
        }
    }
    let key = format!("{title}\u{1}{artist}\u{1}{album}");
    if art.0 != key {
        art.0 = key;
        art.1 = thumbnail(&props).ok().flatten();
    }
    let app = s.SourceAppUserModelId().map(|a| a.to_string_lossy()).unwrap_or_default();
    // "Spotify.exe", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "308046B0AF4A39CB" (Firefox)
    let app = app.rsplit(['!', '\\']).next().unwrap_or("").trim_end_matches(".exe").to_string();
    Ok(Some(MediaInfo {
        title,
        artist: if artist.is_empty() { album } else { artist },
        app,
        playing,
        length,
        position: if length > 0.0 { position.min(length) } else { 0.0 },
        position_at,
        can_next,
        can_prev,
        can_seek: can_seek && length > 0.0,
        art: art.1.as_ref().map(|c| c.0.clone()),
        cover: art.1.as_ref().map(|c| c.1.clone()),
    }))
}

fn thumbnail(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> windows::core::Result<Option<Covers>> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?.min(8_000_000) as u32;
    if size == 0 {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size)?.join()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;
    Ok(decode_covers(&buf))
}
