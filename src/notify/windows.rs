//! Windows: the notification listener.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use tiny_skia::Pixmap;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use super::{Kept, Note, Teller, MOST};
use crate::model::AppEvent;

/// How often to see whether the file has changed: that costs next to nothing.
const GLANCE: Duration = Duration::from_millis(250);
/// Look anyway this often, in case the file is another one some day.
const LOOK_ANYWAY: Duration = Duration::from_secs(120);

pub struct Watch(Arc<AtomicBool>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        crate::platform::toast::replace(false);
    }
}

pub fn start(mut teller: Teller, gone: Receiver<Vec<u32>>) -> Watch {
    let over = Arc::new(AtomicBool::new(false));
    let watch = Watch(over.clone());
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let listener = match allowed() {
            Ok(l) => l,
            Err(why) => return drop(teller.tx.send_event(AppEvent::Notify(Err(why)))),
        };
        // the pill shows them, so Windows need not
        let guarded = match crate::platform::guard::ensure() {
            _ if over.load(Ordering::Relaxed) => return,
            Ok(()) => true,
            Err(e) => {
                eprintln!("creative-island: Windows' own notifications stay: {e}");
                false
            }
        };
        crate::platform::toast::replace(guarded);
        let mut popup = crate::platform::toast::Popup::default();
        // what is there already is not news
        let mut known: Option<HashSet<u32>> = None;
        // (each is read once: a program's icon takes a while)
        let (mut read_ones, mut told, mut icons) = (HashMap::<u32, Option<Kept>>::new(), None::<Vec<u32>>, Icons::new());
        let (mut file, mut looked) = (None, None::<Instant>);
        while !over.load(Ordering::Relaxed) {
            popup.look();
            for id in gone.try_iter().flatten() {
                let _ = listener.RemoveNotification(id);
                looked = None;
            }
            let now = changed();
            if now != file || looked.is_none_or(|t| t.elapsed() >= LOOK_ANYWAY) {
                // (it may be written once more while we look: `now` is from before)
                (file, looked) = (now, Some(Instant::now()));
                let all = look(&listener);
                // (it may have been forbidden meanwhile: then Windows' own popup is needed again)
                if !over.load(Ordering::Relaxed) && guarded {
                    crate::platform::toast::replace(all.is_some());
                }
                // (Win+N is Windows' again then, and the page empty)
                if all.is_none() && told.take().is_some() && teller.tx.send_event(AppEvent::Notes(None)).is_err() {
                    return;
                }
                if let Some(all) = &all {
                    let ids = latest(all.iter().map(|n| n.Id().unwrap_or(0)).collect());
                    read_ones.retain(|id, _| ids.contains(id));
                    for n in all.iter().filter(|n| n.Id().is_ok_and(|id| ids.contains(&id))) {
                        let id = n.Id().unwrap_or(0);
                        read_ones.entry(id).or_insert_with(|| Some(Kept { id, note: read(n, &mut icons)?, time: time_of(n) }));
                    }
                    if told.as_ref() != Some(&ids) {
                        let list = ids.iter().filter_map(|id| read_ones.get(id)?.clone()).collect();
                        told = Some(ids);
                        if teller.tx.send_event(AppEvent::Notes(Some(list))).is_err() {
                            return;
                        }
                    }
                }
                if let Some(all) = all {
                    for n in fresh(&mut known, all.into_iter().map(|n| (n.Id().unwrap_or(0), n)).collect()) {
                        if over.load(Ordering::Relaxed) {
                            return;
                        }
                        match read(&n, &mut icons) {
                            Some(n) => {
                                if !teller.tell(n) {
                                    return;
                                }
                            }
                            None => popup.let_through(),
                        }
                    }
                }
            }
            std::thread::sleep(GLANCE);
        }
    });
    watch
}

/// The listener, once Windows lets us; else why not.
fn allowed() -> Result<UserNotificationListener, String> {
    let ask = || -> windows::core::Result<(UserNotificationListener, Access)> {
        let l = UserNotificationListener::Current()?;
        let mut access = l.GetAccessStatus()?;
        if access == Access::Unspecified {
            access = l.RequestAccessAsync()?.join()?;
        }
        Ok((l, access))
    };
    match ask() {
        Ok((l, Access::Allowed)) => Ok(l),
        Ok(_) => Err(crate::i18n::t("notify.not_allowed").into()),
        Err(e) => Err(e.message().to_string()),
    }
}

/// When Windows last wrote to where it keeps them.
fn changed() -> Option<(SystemTime, u64)> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications");
    let m = std::fs::metadata(dir.join("wpndatabase.db-wal")).or_else(|_| std::fs::metadata(dir.join("wpndatabase.db"))).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn look(l: &UserNotificationListener) -> Option<Vec<UserNotification>> {
    let all = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()).ok()?;
    Some(all.into_iter().collect())
}

/// The latest first, and not too many (the numbers go up).
fn latest(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    ids.truncate(MOST);
    ids
}

/// Unix seconds, from Windows' 100 ns since 1601.
fn time_of(n: &UserNotification) -> f64 {
    n.CreationTime().map_or(0.0, |t| t.universal_time as f64 / 1e7 - 11_644_473_600.0)
}

/// Those that were not there the last time; oldest first (the numbers go up).
fn fresh<T>(known: &mut Option<HashSet<u32>>, all: Vec<(u32, T)>) -> Vec<T> {
    let ids = all.iter().map(|(id, _)| *id).collect();
    let Some(before) = known.replace(ids) else { return Vec::new() };
    let mut new: Vec<(u32, T)> = all.into_iter().filter(|(id, _)| !before.contains(id)).collect();
    new.sort_by_key(|(id, _)| *id);
    new.into_iter().map(|(_, n)| n).collect()
}

/// The icons of programs, by what opens them (None: it can't be opened): to get one takes a while.
type Icons = HashMap<String, Option<Option<Arc<Pixmap>>>>;

fn read(n: &UserNotification, icons: &mut Icons) -> Option<Note> {
    let texts = || -> windows::core::Result<Vec<String>> {
        let b = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
        Ok(b.GetTextElements()?.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string_lossy()).collect())
    };
    let texts = texts().ok()?;
    let app = n.AppInfo().ok();
    let name = app.as_ref().and_then(|a| a.DisplayInfo().and_then(|d| d.DisplayName()).ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
    let (title, body) = texts.split_first()?;
    let mut note = Note::new(&name, title, &body.join(" "))?;
    let id = app.and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string_lossy()).unwrap_or_default();
    // (what the shell does not know can't be opened, either)
    let known = icons.entry(id.clone()).or_insert_with(|| {
        let item = (!id.is_empty()).then(|| item(&id)).flatten()?;
        Some(icon_of(&item, 64).map(Arc::new))
    });
    if let Some(art) = known {
        (note.art, note.open) = (art.clone(), Some(id));
    }
    Some(note)
}

/// A program among all that the shell knows, also those from the Store.
fn item(id: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(crate::apps::shell_name(id)), None) }.ok()
}

/// The icon of something the shell knows, at least `size` pixels wide where there is one.
pub fn icon_of(item: &IShellItem, size: i32) -> Option<Pixmap> {
    let make: IShellItemImageFactory = item.cast().ok()?;
    let bitmap = unsafe { make.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) }.ok()?;
    let out = pixels(bitmap, false);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    out
}

/// A picture of what is in it, as the Explorer has it. `make`: not only when there is one already.
pub fn thumbnail_of(item: &IShellItem, sides: (u32, u32), make: bool) -> Option<Pixmap> {
    let from: IShellItemImageFactory = item.cast().ok()?;
    let how = if make { SIIGBF_THUMBNAILONLY } else { SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY };
    let bitmap = unsafe { from.GetImage(SIZE { cx: sides.0 as i32, cy: sides.1 as i32 }, how) }.ok()?;
    let out = pixels(bitmap, true);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    out
}

/// `full`: when nothing of it is to be seen, it only does not say how see-through it is.
fn pixels(bitmap: HBITMAP, full: bool) -> Option<Pixmap> {
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
            return None;
        }
        let head = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default()
        };
        let mut info = BITMAPINFO { bmiHeader: head, ..Default::default() };
        let mut data = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(data.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }
        if full && data.iter().skip(3).step_by(4).all(|a| *a == 0) {
            data.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        for (to, c) in pm.pixels_mut().iter_mut().zip(data.chunks_exact(4)) {
            // (the colours are multiplied already; never more than the alpha)
            *to = tiny_skia::PremultipliedColorU8::from_rgba(c[2].min(c[3]), c[1].min(c[3]), c[0].min(c[3]), c[3])?;
        }
        pm.pixels().iter().any(|p| p.alpha() > 0).then_some(pm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_new() {
        let mut known = None;
        let all = |ids: &[u32]| ids.iter().map(|i| (*i, *i)).collect::<Vec<_>>();
        assert!(fresh(&mut known, all(&[4, 2])).is_empty(), "there before we were");
        assert_eq!(fresh(&mut known, all(&[7, 4, 5])), [5, 7]);
        assert!(fresh(&mut known, all(&[7])).is_empty());
        assert_eq!(fresh(&mut known, all(&[])), [0u32; 0]);
        assert_eq!(fresh(&mut known, all(&[8])), [8]);
    }

    #[test]
    fn the_latest_are_listed() {
        assert_eq!(latest(vec![3, 9, 5, 9]), [9, 5, 3]);
        assert_eq!((latest((0..500).collect()).len(), latest((0..500).collect())[0]), (MOST, 499));
    }

    /// Only looks, and prints no contents.
    #[test]
    #[ignore]
    fn real_notifications() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        println!("the file: {}", changed().is_some());
        let t = Instant::now();
        let all = look(&allowed().unwrap()).unwrap();
        println!("{} in {:?}", all.len(), t.elapsed());
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs_f64();
        assert!(all.iter().all(|n| (now - 90.0 * 86400.0..now + 60.0).contains(&time_of(n))), "each came lately");
        let mut icons = Icons::new();
        for n in all.iter().rev().take(12) {
            let t = Instant::now();
            let n = read(n, &mut icons);
            println!("  read {} two parts {} picture {:?} opens {} in {:?}", n.is_some(), n.as_ref().is_some_and(|n| !n.body.is_empty()),
                n.as_ref().and_then(|n| n.art.as_ref()).map(|a| a.width()), n.as_ref().is_some_and(|n| n.open.is_some()), t.elapsed());
        }
    }
}
