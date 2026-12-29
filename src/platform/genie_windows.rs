//! The genie effect on Windows: other programs' windows pour into the Dock and back.
//!
//! A picture of a window comes from the system, not from the program: DWM shows a live picture of
//! it (a "thumbnail") on a window of ours, the stage, and that one is what gets copied. So a
//! program that hangs can't hold us up, none has to paint anything anew, nothing that lies over
//! the window is in the picture, and it also works for windows that are minimised already: DWM
//! keeps what they last showed.
//!
//! Copying takes DWM two frames. A second thread does it, so that nothing that flies has to wait
//! for it, and it is done beforehand when someone is about to click: `Genie::expect`.
//!
//! The effect itself is painted on another window of ours, the sky, with `crate::genie`. (DWM
//! can't bend its pictures. Cut into strips they would do as a funnel, but with hard steps at the
//! sides.)
//!
//! Windows' own animation would show at the same time, so it is turned off, for each window by
//! itself: no setting of the system is changed. This lasts as long as the window does, also when
//! we have ended, so all of them are written down first, and get it back when the effect is turned
//! off, when the app quits or crashes, from the guard when it was killed, and at the next start.
//!
//! Put away with a click in the Dock, a window is covered with its own picture before it goes.
//! With its own button, or a swipe that puts all of them away, it is gone when we hear of it (some 2 ms
//! later), and what was behind it is to be seen. So a veil goes before everything at once, on which DWM
//! shows the screen as it was: also what is minimised by now, as it last looked. Windows puts many away one
//! after the other. Once no more come, those that were to be seen fly. Three fingers that move down, or
//! Win+D, are known before that (`soon`): then the veil is there before the first one goes. It shows what
//! is there, live, so nobody sees it.
//!
//! One that is brought back in another way than by the Dock (a swipe on the touchpad, Win+D, Alt+Tab)
//! is on the screen when we hear of it, or a moment later: Windows mostly says some 20 ms before that
//! it will be in front. So nothing is done to the window; the veil goes before it, too, with what is on
//! the screen without it: the desktop and all other windows, live. The picture flies before that, and
//! once it is in its place the veil goes.
//!
//! The veil is before the Dock, and what is on it goes before the pictures once more (the lid). For
//! Windows puts a window that comes back directly behind the Dock; if anything that is always on top were
//! further behind, the window would be before that, and so always on top itself from then on.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tiny_skia::{Pixmap, PixmapMut, PixmapRef};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetCompositionTimingInfo, DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWINDOWATTRIBUTE, DWM_THUMBNAIL_PROPERTIES, DWM_TIMING_INFO, DWMWA_CLOAKED, DWM_CLOAKED_SHELL, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW, MonitorFromRect, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetDoubleClickTime, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, IsZoomed, SendMessageTimeoutW, HTCAPTION, HTCLIENT, HTMINBUTTON, PBT_APMRESUMEAUTOMATIC, WM_DISPLAYCHANGE, WM_DWMCOMPOSITIONCHANGED, WM_POWERBROADCAST, SM_SWAPBUTTON, SMTO_ABORTIFHUNG, WM_NCHITTEST, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, GetTopWindow, GetWindow, GetWindowLongW, GetWindowPlacement, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, PeekMessageW, PostThreadMessageW, RegisterClassW,
    SetLayeredWindowAttributes, SetPropW, SetTimer, SetWindowPos, ShowWindowAsync, SystemParametersInfoW, UpdateLayeredWindowIndirect, ANIMATIONINFO,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GetAncestor, GetClassNameW, GetForegroundWindow, GA_ROOTOWNER, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, MSG, OBJID_WINDOW, PM_NOREMOVE, PM_REMOVE, SPI_GETANIMATION,
    SPI_GETCLIENTAREAANIMATION, SW_RESTORE, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_APP, WM_INPUT, WM_QUIT, WM_TIMER,
    WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    GetLayeredWindowAttributes, GetWindowDisplayAffinity, LAYERED_WINDOW_ATTRIBUTES_FLAGS, WINDOW_EX_STYLE, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::launch::{is_launch, Launch};
use crate::genie::{frame, reach, turned, Beat, Edge, Flies, Layout, Look, Next, Painted, Tell, Trip, Way};
use super::touchpad::Touchpad;

#[path = "card_windows.rs"]
mod card;
#[path = "games_windows.rs"]
mod games;
#[path = "launch_windows.rs"]
mod launch;
use crate::shell::{act, Area, Do};
use crate::ui::Rect;

/// PW_RENDERFULLCONTENT: with what DWM draws.
const EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
/// A window may take so long to go before the next picture is made.
const PROMPT: Duration = Duration::from_millis(10);
/// So many fly at the same time at most.
const FLOCK: usize = 3;
/// A picture that was taken beforehand is kept for so long; one of a window that is in use is good
/// for only so long.
const KEPT: Duration = Duration::from_secs(4);
const FRESH: Duration = Duration::from_millis(800);
/// Windows said that a window comes back: it does so within this time, or not at all.
const COMES: Duration = Duration::from_millis(250);
/// A window that is there already waits so long for its picture, behind the veil: then it is shown. And so long
/// one waits that is to go or come: then it does so without.
const WAITS: Duration = Duration::from_millis(400);
/// Windows that come back within this time of each other set out together: to make one ready holds up
/// those that fly.
const GATHERS: Duration = Duration::from_millis(60);
/// ... and so long at most until it has painted itself.
const PAINTED: Duration = Duration::from_millis(260);
/// One that comes to the front does so this soon after it was said.
const SWITCHED: Duration = Duration::from_millis(400);
/// What Windows shows while someone chooses a window.
const SWITCHER: [&str; 2] = ["XamlExplorerHostIslandWindow", "MultitaskingViewFrame"];
/// They may be about to go: so long the veil waits for that.
const HOLDS: Duration = Duration::from_millis(550);
/// ... and so long once one of them is in front.
const PASSES: Duration = Duration::from_millis(150);
/// Windows puts away one after the other when all are to go: so long after the last one no more come.
const GOES: Duration = Duration::from_millis(65);
/// So long after a swipe the veil still helps, when something was in its way at first.
const LANDS: Duration = Duration::from_millis(120);
/// When all go Windows brings the desktop to the front, before the widgets: so long at most until they are
/// back, and so long until that is on the screen.
const DESKTOP: Duration = Duration::from_millis(350);
const WIDGETS: Duration = Duration::from_millis(35);
/// A key waits so long at most until the veil is there. (Windows waits for us for 300 ms and more.)
const KEY: Duration = Duration::from_millis(60);
/// When Windows shows another of its desktops it is looked so soon what is there (ms).
const MOVES: u32 = 40;
/// So long after a window has come Windows may still put it elsewhere.
const SETTLES: Duration = Duration::from_millis(700);
/// So long the threads that take pictures have at the end: one may wait for DWM forever.
const ENDS_IN: Duration = Duration::from_millis(500);
/// More pixels than this are too much to paint (three large screens).
const LARGEST: i64 = 30_000_000;

// ---- Windows' own animation ----

/// Whether Windows animates windows at all. Who has turned that off wants no genie either.
pub fn allowed() -> bool {
    let (mut minimise, mut inside) = (ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 1 }, BOOL(1));
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETANIMATION, minimise.cbSize, Some(&mut minimise as *mut _ as *mut _), none);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut inside as *mut _ as *mut _), none);
    }
    minimise.iMinAnimate != 0 && inside.as_bool()
}

/// What `Calm` needs of the system.
trait System {
    /// The program a window belongs to; None: it is gone.
    fn owner(&self, id: u64) -> Option<u32>;
    /// Whether Windows animates it. False: we may not say so.
    fn animate(&self, id: u64, on: bool) -> bool;
}

struct Real;

impl System for Real {
    fn owner(&self, id: u64) -> Option<u32> {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(handle(id), Some(&mut pid)) };
        (pid != 0).then_some(pid)
    }

    fn animate(&self, id: u64, on: bool) -> bool {
        set(handle(id), DWMWA_TRANSITIONS_FORCEDISABLED, !on)
    }
}

/// The windows that Windows does not animate, and who they belong to (a number is given again
/// some day).
#[derive(Default)]
struct Calm {
    windows: Vec<(u64, u32)>,
    /// Those of programs with more rights than we have.
    refused: Vec<(u64, u32)>,
}

impl Calm {
    /// Windows animates all of them again.
    fn end(&mut self, system: &impl System) {
        for (id, pid) in self.windows.drain(..) {
            if system.owner(id) == Some(pid) {
                system.animate(id, true);
            }
        }
    }

    /// Windows animates these again. (They stay in the note until it is written anew: that does no harm.)
    fn leave(&mut self, which: impl Fn(u64) -> bool, system: &impl System) {
        self.windows.retain(|(id, pid)| {
            let goes = which(*id);
            if goes && system.owner(*id) == Some(*pid) {
                system.animate(*id, true);
            }
            !goes
        });
    }

    fn has(&self, id: u64) -> bool {
        self.windows.iter().any(|w| w.0 == id)
    }

    /// Some switch it on again themselves (Firefox and what is made of it, each time they come back or
    /// leave the full screen), without a word: then both would be seen, one after the other.
    fn again(&self, system: &impl System) {
        for (id, _) in self.windows.iter().filter(|w| system.owner(w.0) == Some(w.1)) {
            system.animate(*id, false);
        }
    }

    /// Also these, from now on. Never without a note: otherwise nobody could give it back.
    fn follow(&mut self, ids: impl Iterator<Item = u64>, note: &Path, system: &impl System) -> Result<(), String> {
        let there = |w: &(u64, u32)| system.owner(w.0) == Some(w.1);
        self.windows.retain(there);
        self.refused.retain(there);
        let new: Vec<(u64, u32)> = ids.filter_map(|id| Some((id, system.owner(id)?)))
            .filter(|w| !self.windows.contains(w) && !self.refused.contains(w)).collect();
        if new.is_empty() {
            return Ok(());
        }
        let text: String = self.windows.iter().chain(&new).map(|(id, pid)| format!("{id} {pid}\n")).collect();
        if let Some(dir) = note.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        crate::store::write_atomic(note, text.as_bytes(), false).map_err(|e| e.to_string())?;
        for w in new {
            if system.animate(w.0, false) { self.windows.push(w) } else { self.refused.push(w) }
        }
        Ok(())
    }
}

/// Give back what the note tells. Does nothing without one.
fn give_back(note: &Path, system: &impl System) {
    let Ok(text) = std::fs::read_to_string(note) else { return };
    for line in text.lines() {
        let Some((id, pid)) = line.split_once(' ').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))) else { continue };
        if system.owner(id) == Some(pid) {
            system.animate(id, true);
        }
    }
    let _ = std::fs::remove_file(note);
}

/// The number of a window of ours.
pub fn id(window: &winit::window::Window) -> u64 {
    super::windows::hwnd(window).map_or(0, |h| h.0 as u64)
}

/// Holds which windows are calm; there as long as there are any.
fn note() -> PathBuf {
    crate::store::data_dir().join("genie.txt")
}

/// The app ends: nothing is calmed any more, on whatever thread.
static ENDS: AtomicBool = AtomicBool::new(false);

/// Windows' own animation comes back, for all windows. Does nothing when it is not off by us.
pub fn restore() {
    give_back(&note(), &Real);
}

/// The app quits or crashes.
pub fn end() {
    ENDS.store(true, Ordering::SeqCst);
    restore();
}

// ---- what the Dock says ----

enum Order {
    Layout(Layout),
    /// A click would do this now.
    Expect(u64, Way),
    Fly(u64, Way),
    /// This program is likely to be started; it is; and someone has clicked its icon again.
    Prime(Launch),
    Begin(Launch),
    Recall(u64),
    /// Icons are here just now, and in this size.
    Aim(Vec<(u64, Area)>),
    /// The picture of this window that was asked for; None: there is none.
    Picture(usize, u64, Option<Shot>),
    Stop,
}

/// Messages to a thread of ours that has windows.
struct Post<T> {
    to: Sender<T>,
    thread: u32,
}

impl<T> Clone for Post<T> {
    fn clone(&self) -> Self {
        Post { to: self.to.clone(), thread: self.thread }
    }
}

impl<T> Post<T> {
    /// Gives it back when the thread is gone.
    fn send(&self, what: T) -> Result<(), T> {
        self.to.send(what).map_err(|e| e.0)?;
        let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        Ok(())
    }
}

/// Start a thread that can be sent messages, once it has what it needs.
fn thread<T: Send + 'static, N>(
    name: &str, needs: impl FnOnce(Receiver<T>, Post<T>) -> Option<N> + Send + 'static, run: impl FnOnce(N) + Send + 'static,
) -> Result<(Post<T>, JoinHandle<()>), String> {
    let (to, inbox) = channel();
    let (tell, ready) = channel();
    let own = to.clone();
    let handle = std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) }; // (from now on it can be sent messages)
        let me = unsafe { GetCurrentThreadId() };
        if let Some(n) = needs(inbox, Post { to: own, thread: me }).filter(|_| tell.send(me).is_ok()) {
            run(n);
        }
    }).map_err(|e| e.to_string())?;
    let thread = ready.recv().map_err(|_| "no window for the genie effect")?;
    Ok((Post { to, thread }, handle))
}

/// Waits on threads of its own, and costs nothing then. All comes back when it is dropped.
pub struct Genie {
    orders: Post<Order>,
    worker: Option<JoinHandle<()>>,
    note: PathBuf,
}

impl Genie {
    pub fn start(tell: Tell) -> Result<Genie, String> {
        super::guard::ensure()?;
        Genie::with(note(), tell)
    }

    fn with(note: PathBuf, tell: Tell) -> Result<Genie, String> {
        let to = note.clone();
        let (orders, worker) = thread("genie", move |inbox, me| Worker::new(inbox, me, to, tell), work)?;
        Ok(Genie { orders, worker: Some(worker), note })
    }

    /// Where windows and icons are now. Call it whenever that has changed; it does not wait.
    pub fn set(&self, layout: Layout) {
        let _ = self.orders.send(Order::Layout(layout));
    }

    /// Someone may be about to put this window away, or to bring it back: then it is quicker.
    pub fn expect(&self, id: u64, way: Way) {
        let _ = self.orders.send(Order::Expect(id, way));
    }

    /// Where the icons of windows are seen now, when they are not at rest: the pointer makes them larger. Those that
    /// are not told are at rest.
    pub fn aim(&self, icons: Vec<(u64, Area)>) {
        let _ = self.orders.send(Order::Aim(icons));
    }

    /// Someone may be about to start this program: then its card is there at once.
    pub fn prime(&self, l: Launch) {
        let _ = self.orders.send(Order::Prime(l));
    }

    /// This program is being started: it grows out of its icon, if that is possible.
    pub fn begin(&self, l: Launch) {
        let _ = self.orders.send(Order::Begin(l));
    }

    /// Its icon was clicked again.
    pub fn recall(&self, id: u64) {
        let _ = self.orders.send(Order::Recall(id));
    }

    /// Put a window away. Should the effect not be possible, it is done without.
    pub fn minimise(&self, id: u64) {
        self.fly(id, Way::In);
    }

    /// Bring a window to the front, out of its icon if it is minimised.
    pub fn show(&self, id: u64) {
        self.fly(id, Way::Out);
    }

    fn fly(&self, id: u64, way: Way) {
        // (its thread may be gone)
        if self.orders.send(Order::Fly(id, way)).is_err() {
            plainly(id, way);
        }
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        give_back(&self.note, &Real);
    }
}

fn plainly(id: u64, way: Way) {
    act(if way == Way::In { Do::Minimise(id) } else { Do::Show(id) });
}

/// Bring back a window that was told to go and has not done so yet: it does this after that.
fn call_back(id: u64) {
    let _ = unsafe { ShowWindowAsync(handle(id), SW_RESTORE) };
}

/// So soon after a click the next one belongs to the same double click. (Half of what Windows
/// allows for one: all of it would be as long as a flight, and hardly anybody is that slow.)
fn twice() -> Duration {
    Duration::from_millis(unsafe { GetDoubleClickTime() } as u64 / 2)
}

// ---- pictures of windows ----

/// What a window looks like (its colours in Windows' order), and where it is or will be again.
struct Shot {
    canvas: Canvas,
    /// The same, turned for a Dock at the side.
    turned: Option<Pixmap>,
    /// At which edge the Dock was then.
    edge: Edge,
    /// What it was taken for.
    look: Look,
    at: Area,
    /// Pixels in a point there.
    point: f32,
    taken: Instant,
    /// Room to paint its flight on, made by the thread that took the picture: that takes a while, too.
    room: Option<Canvas>,
}

impl Shot {
    /// Nothing is drawn on it yet.
    fn is_blank(&self) -> bool {
        self.is_flat() || !self.has_edges()
    }

    /// Nearly all of it has one colour.
    fn is_flat(&self) -> bool {
        let Some(p) = self.picture() else { return true };
        let (w, h, all) = (p.width() as usize, p.height() as usize, p.data());
        let at = |x: usize, y: usize| { let i = (y * h / 24 * w + x * w / 40) * 4; [all[i], all[i + 1], all[i + 2]] };
        let mut colours: Vec<[u8; 3]> = (1..24).flat_map(|y| (1..40).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
        colours.sort_unstable();
        let most = colours.chunk_by(|a, b| a == b).map(<[_]>::len).max().unwrap_or(0);
        most * 100 >= colours.len() * 99
    }

    /// Something is drawn on it. What is behind a window that has not painted itself yet (Windows' own soft
    /// picture of the wallpaper) has many colours, but nowhere two that differ side by side.
    fn has_edges(&self) -> bool {
        self.has_edges_below(0)
    }

    /// There is a window, but only with a title: its program has yet to paint what is in it.
    fn is_empty(&self) -> bool {
        const TITLE: f32 = 48.0;
        !self.has_edges_below((TITLE * self.point) as usize)
    }

    fn has_edges_below(&self, top: usize) -> bool {
        let Some(p) = self.picture() else { return false };
        let (w, h, all) = (p.width() as usize, p.height() as usize, p.data());
        // (not at the border, which every window has)
        let (x0, y0) = (24.min(w / 8), 24.min(h / 8));
        let (mut seen, mut sharp) = (0usize, 0usize);
        for y in (y0.max(top)..h - y0).step_by(3) {
            for x in (x0 * 4..(w - x0).max(x0 + 2) * 4 - 8).step_by(8) {
                let y = y * w * 4;
                seen += 1;
                sharp += (0..3).any(|c| all[y + x + c].abs_diff(all[y + x + 4 + c]) > 20) as usize;
            }
        }
        sharp * 5000 > seen
    }

    fn picture(&self) -> Option<PixmapRef<'_>> {
        self.turned.as_ref().map(|t| t.as_ref()).or_else(|| self.canvas.picture())
    }
}

enum Ask {
    /// `seen`: where it was when it was last seen. `back`: someone else brings it back, or has done so.
    /// `opens`: its program has just made it, and may take longer to paint something on it.
    Take { id: u64, seen: Option<Area>, icon: Option<Area>, back: bool, opens: bool, edge: Edge, look: Look },
    Stop,
}

/// Windows that looked soft all over when they were last seen (a dark film): so they may when they are back.
static SOFT: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());

/// The second thread: takes pictures, one after the other.
fn take(me: usize, inbox: Receiver<Ask>, stage: Pane, orders: Post<Order>) {
    super::urgent();
    let mut m = MSG::default();
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&m) };
        while let Ok(ask) = inbox.try_recv() {
            match ask {
                Ask::Take { id, seen, icon, back, opens, edge, look } => {
                    let live = Thumbnail::new(stage.0, handle(id));
                    let mut shot = live.as_ref().and_then(|l| shoot(&stage, l, id, seen, edge, look));
                    // (one that is back is perhaps not in its place yet, or has not painted itself: nobody sees
                    // it, so there is time)
                    let begun = Instant::now();
                    let mut all = SOFT.lock().unwrap_or_else(|e| e.into_inner());
                    let soft = all.contains(&id);
                    if let Some(s) = shot.as_ref().filter(|_| !back) {
                        if s.has_edges() { all.remove(&id) } else { all.insert(id) };
                    }
                    drop(all);
                    let blank = |s: &Shot| if opens { s.is_empty() } else if soft { s.is_flat() } else { s.is_blank() };
                    while back && begun.elapsed() < if opens { crate::launch::PAINTS } else { PAINTED } && shot.as_ref().is_none_or(blank) {
                        std::thread::sleep(Duration::from_millis(8));
                        shot = live.as_ref().and_then(|l| shoot(&stage, l, id, seen, edge, look));
                    }
                    drop(live);
                    stage.hide();
                    let shot = shot.map(|s| Shot { room: icon.filter(|_| look == Look::Genie).and_then(|i| canvas(sky_of(s.at, i, s.point))), ..s });
                    #[cfg(test)]
                    while STALLS.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if orders.send(Order::Picture(me, id, shot)).is_err() {
                        return;
                    }
                }
                Ask::Stop => return,
            }
        }
    }
}

fn shoot(stage: &Pane, live: &Thumbnail, id: u64, seen: Option<Area>, edge: Edge, look: Look) -> Option<Shot> {
    #[cfg(test)]
    SHOTS.fetch_add(1, Ordering::SeqCst);
    let h = handle(id);
    let size = live.size()?;
    let at = if unsafe { IsIconic(h) }.as_bool() { place_of(h, size, seen)? } else { visible(h)? };
    if at.w <= 0 || at.h <= 0 || at.w as i64 * at.h as i64 > LARGEST || is_parked(at) {
        return None;
    }
    live.fill(at.w, at.h);
    stage.cloak(true);
    stage.show(&[], Some(at));
    let mut canvas = Canvas::new(at.w, at.h)?;
    let done = unsafe { PrintWindow(stage.0, canvas.dc, EVERYTHING) }.as_bool();
    let mut pixels = canvas.pixels()?;
    // (None: nothing at all)
    if !done || pixels.data_mut().as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]) {
        return None;
    }
    // (the stage is on the same screen by now)
    let dpi = unsafe { GetDpiForWindow(stage.0) }.max(96);
    cut_corners(&mut pixels, 8 * dpi / 96);
    let turned = if edge.stands() && look == Look::Genie { Some(turned(canvas.picture()?, edge)?) } else { None };
    // (then the first one is not needed any more)
    let canvas = if turned.is_some() { Canvas::new(1, 1)? } else { canvas };
    Some(Shot { canvas, turned, edge, look, at, point: dpi as f32 / 96.0, taken: Instant::now(), room: None })
}

// ---- its thread ----

thread_local! {
    /// Windows that were just minimised, or brought back, or are about to be, by whomever.
    static WENT: RefCell<Vec<(u64, News)>> = const { RefCell::new(Vec::new()) };
    /// Windows shows another desktop of its own.
    static MOVED: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum News {
    Went,
    Comes,
    Back,
    /// Another one is in front.
    Front,
}

unsafe extern "system" fn heard(_: HWINEVENTHOOK, what: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if [EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED].contains(&what) && object == OBJID_WINDOW.0 && child == 0 && !is_ours(h) && !MOVED.replace(true) {
        let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)) };
    }
    let news = match what {
        EVENT_SYSTEM_MINIMIZESTART => Some(News::Went),
        EVENT_SYSTEM_MINIMIZEEND => Some(News::Back),
        // (in front, and still minimised)
        EVENT_SYSTEM_FOREGROUND if unsafe { IsIconic(h) }.as_bool() => Some(News::Comes),
        // (nobody sees that one: Windows has it in front for a moment while it moves the others)
        EVENT_SYSTEM_FOREGROUND if is_called(h, &["ForegroundStaging"]) => None,
        EVENT_SYSTEM_FOREGROUND => Some(News::Front),
        _ => None,
    };
    if let Some(news) = news.filter(|_| object == OBJID_WINDOW.0 && child == 0) {
        WENT.with_borrow_mut(|w| w.push((h.0 as u64, news)));
        // (waiting for a message does not end by itself when this is called)
        let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

/// Tells when a window is minimised, by whomever.
struct Hook(HWINEVENTHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { UnhookWinEvent(self.0) };
        }
    }
}

fn work(mut w: Worker) {
    super::urgent();
    HEARS.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    let mut m = MSG::default();
    // (the hook is called while it waits here)
    while !w.stops {
        // (a timer would be too slow: a window that is before the veil is on the screen with the next picture)
        while w.watches() && !unsafe { PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE) }.as_bool() {
            w.hold();
            std::thread::sleep(Duration::from_millis(1));
        }
        if unsafe { GetMessageW(&mut m, None, 0, 0) }.0 <= 0 {
            break;
        }
        w.message(&m);
        w.listen();
        while !w.flying.is_empty() && !w.stops {
            w.frame();
            w.listen();
        }
    }
    w.end();
}

/// A window that is to fly, or was put away or brought back without us and is only to be shown on its
/// way (`gone`): then nothing may be done to it, it may have hidden itself since.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flight {
    id: u64,
    way: Way,
    gone: bool,
}

/// A window on its way: its picture, and the sky it is painted on.
struct Flying {
    id: u64,
    trip: Trip,
    shot: Shot,
    from: Rect,
    icon: Area,
    sky: Pane,
    canvas: Canvas,
    /// Not painted, but a card that Windows moves; then its table is what is seen, and the sky is not used.
    card: Option<card::Played>,
    /// Where the sky is, and where something is painted on it.
    all: Area,
    last: Painted,
    /// What was painted or wiped away since it was shown.
    new: Painted,
}

/// One that is to be painted at this moment of its way, with or without its shadow.
struct Job<'a>(&'a mut Flying, f32, bool);

// SAFETY: it paints on its canvas and shows that, which nobody else uses meanwhile. Windows let other threads
// of their program do so.
unsafe impl Send for Job<'_> {}

impl Job<'_> {
    fn run(self) {
        self.0.make(self.1, self.2);
        self.0.show();
    }
}

impl Flying {
    /// With its first picture on the sky, which nobody sees yet.
    fn new(f: Flight, mut shot: Shot, icon: Area, sky: Pane, every: Duration) -> Option<Flying> {
        let all = sky_of(shot.at, icon, shot.point);
        let ready = shot.room.take().filter(|c| c.size == (all.w.max(0) as u32, all.h.max(0) as u32));
        let (canvas, trip) = (ready.or_else(|| canvas(all))?, trip(f, every));
        let mut new = Flying { id: f.id, trip, from: rect(shot.at), icon, shot, sky, canvas, card: None, all, last: (0, 0, 0, 0), new: (0, 0, 0, 0) };
        new.paint(trip.at(), true, true);
        Some(new)
    }

    /// The same, as a card.
    fn card(f: Flight, shot: Shot, icon: Area, card: card::Played, every: Duration) -> Option<Flying> {
        let nothing = Canvas::new(1, 1)?;
        // (what it looks like is on the table now)
        let shot = Shot { canvas: Canvas::new(1, 1)?, ..shot };
        Some(Flying {
            id: f.id, trip: trip(f, every).as_card(), from: rect(shot.at), icon, shot, sky: Pane::none(), canvas: nothing, card: Some(card),
            all: Area::default(), last: (0, 0, 0, 0), new: (0, 0, 0, 0),
        })
    }

    /// Show it right behind these windows of ours; a card that is near to its icon before all.
    fn show_behind(&self, after: &[u64]) {
        match &self.card {
            Some(c) => c.table.sky.show(if c.front { &[] } else { after }, None),
            None => self.sky.show(after, None),
        }
    }

    /// Paint it, and show that; `anew`: all of it.
    fn paint(&mut self, t: f32, shadow: bool, anew: bool) {
        self.make(t, shadow);
        if anew {
            self.sky.picture(&self.canvas, self.all, None);
        } else {
            self.show();
        }
    }

    /// Only paint it: any thread can do that.
    fn make(&mut self, t: f32, shadow: bool) {
        self.canvas.clear(self.last);
        let (point, origin) = (if shadow { self.shot.point } else { 0.0 }, (self.all.x, self.all.y));
        let now = match (self.shot.picture(), self.canvas.pixels()) {
            (Some(p), Some(mut onto)) => frame(p, self.from, rect(self.icon), self.shot.edge, t, point, &mut onto, origin),
            _ => (0, 0, 0, 0),
        };
        (self.new, self.last) = (both(self.last, now), now);
    }

    /// Show what is new.
    fn show(&self) {
        self.sky.picture(&self.canvas, self.all, Some(self.new));
    }

    fn away(&self) -> bool {
        away(self.id)
    }

    fn trip_of(&self, f: Flight, every: Duration) -> Trip {
        if self.card.is_some() { trip(f, every).as_card() } else { trip(f, every) }
    }

    /// Made ready for this, with the icon still there, and still what the window looks like.
    fn fits(&self, f: Flight, icon: Area, edge: Edge) -> bool {
        let good = if f.way == Way::In { FRESH } else { KEPT };
        (self.id, self.trip.way, self.shot.edge) == (f.id, f.way, edge) && (self.icon == icon || self.card.is_some())
            && self.shot.taken.elapsed() < good && (away(f.id) || visible(handle(f.id)) == Some(self.shot.at))
    }
}

/// Where one is painted that flies from here to this icon.
fn sky_of(at: Area, icon: Area, point: f32) -> Area {
    room(at, icon, reach(point).ceil() as i32)
}

/// Something to paint so much on, with its memory there already. None: too much.
fn canvas(all: Area) -> Option<Canvas> {
    let mut c = Canvas::new(all.w, all.h).filter(|_| all.w as i64 * all.h as i64 <= LARGEST)?;
    c.bytes().iter_mut().step_by(4096).for_each(|b| *b = 0);
    Some(c)
}

/// How this one sets out.
fn trip(f: Flight, every: Duration) -> Trip {
    if f.way == Way::Out && f.gone { Trip::come(every, Instant::now()) } else { Trip::begin(f.way, f.gone, every, Instant::now()) }
}

/// The thread that hears `soon`; 0: there is none.
static HEARS: AtomicU32 = AtomicU32::new(0);
/// Windows of ours are on the lid.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Something flies, before which our own windows are to be seen: a picture of them, live. One that is
/// hidden now would become a grey sheet there, so that has to wait.
pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

const SOON: u32 = WM_APP + 1;
const SWITCHES: u32 = WM_APP + 2;
const SETTLE: u32 = WM_APP + 3;
const BACK: u32 = WM_APP + 5;
const HOVERS: u32 = WM_APP + 4;
const LOWERS: u32 = WM_APP + 6;
const ANEW: u32 = WM_APP + 7;
/// The pointer is on a window's button to minimise it: so often it is looked whether that is pressed (ms).
const PRESSES: u32 = 8;
/// The same where a program has painted its buttons itself and does not say which is which: only a picture is
/// needed then, and it is put away when the button is let go.
const GUESSES: u32 = 24;
/// ... as long as it stays so near (pixels), and for so long at most.
const NEARBY: i32 = 24;
const HOVERING: Duration = Duration::from_secs(20);

/// The pointer is here. Returns whether it is where windows have their buttons: then it is worth looking
/// again soon. (Windows says nothing before a window goes that is minimised with its own button. So the veil
/// is there when that is pressed.)
pub fn pointer_at(x: i32, y: i32) -> bool {
    if HEARS.load(Ordering::Relaxed) == 0 {
        return false;
    }
    let front = unsafe { GetForegroundWindow() };
    let Some(a) = visible(front).filter(|_| !front.is_invalid()) else { return false };
    let point = unsafe { GetDpiForWindow(front) }.max(96) as i32;
    let near = (a.x + a.w - 280 * point / 96..a.x + a.w).contains(&x) && (a.y..a.y + 56 * point / 96).contains(&y);
    if near && ASKED.load(Ordering::Relaxed) != place(front, pointer()) {
        say(HOVERS);
    }
    near
}

/// Here it was looked already, and there is nothing to wait for: not again before something changes.
static ASKED: AtomicU64 = AtomicU64::new(0);

fn place(front: HWND, (x, y): (i32, i32)) -> u64 {
    (front.0 as u64) << 32 | (x as u64 & 0xFFFF) << 16 | y as u64 & 0xFFFF
}

/// The button people click with: they may have exchanged them.
fn is_pressed() -> bool {
    let key = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

/// The pointer is on the button to minimise this window, or may be (not `sure`).
struct Hover {
    sure: bool,
    tick: usize,
    window: HWND,
    at: (i32, i32),
    since: Instant,
    /// The mouse's button was up here once: a press that began elsewhere does not count.
    up: bool,
}

#[derive(Debug, PartialEq)]
enum Hovers {
    On,
    Pressed,
    /// `rests`: it has been there for too long.
    Over { rests: bool },
}

impl Hover {
    fn next(&mut self, now: (i32, i32), down: bool, t: Instant) -> Hovers {
        if (now.0 - self.at.0).abs().max((now.1 - self.at.1).abs()) > NEARBY {
            return Hovers::Over { rests: false };
        }
        if down {
            return if self.up { Hovers::Pressed } else { Hovers::On };
        }
        self.up = true;
        if t.saturating_duration_since(self.since) > HOVERING { Hovers::Over { rests: true } } else { Hovers::On }
    }
}

fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Whether the button to minimise this window is here. None: its program does not say what is here. A program that
/// hangs is not waited for.
fn is_minimise(h: HWND, (x, y): (i32, i32)) -> Option<bool> {
    let mut what = 0;
    let at = LPARAM(((y as u32) << 16 | x as u32 & 0xFFFF) as i32 as isize);
    let said = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), at, SMTO_ABORTIFHUNG, 20, Some(&mut what)) };
    if said.0 == 0 {
        return Some(false);
    }
    says(what as u32)
}

/// The same, by what it answers.
fn says(what: u32) -> Option<bool> {
    match what {
        HTMINBUTTON => Some(true),
        // (one that paints its buttons itself says that it is a part of the window like any other, or its title)
        HTCLIENT | HTCAPTION => None,
        _ => Some(false),
    }
}

/// All windows may be put away in a moment: a key was pressed for that. Windows gets the key once the veil is
/// on the screen: a window that goes in the same moment is empty on it for a picture or two, and that is a flash.
pub fn soon() {
    let (there, told) = &KEYED;
    *there.lock().unwrap_or_else(|e| e.into_inner()) = false;
    // (they come back to an empty desktop: that is not to wait)
    if say(SOON) && !super::desktop_in_front() {
        let there = there.lock().unwrap_or_else(|e| e.into_inner());
        let _ = told.wait_timeout_while(there, KEY, |there| !*there);
    }
}

/// Whether the veil is there for the last key, or is not needed.
static KEYED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Win and the arrow down: the window in front may go.
pub fn lowers() {
    say(LOWERS);
}

/// Another window comes to the front in a moment.
pub fn switches() {
    say(SWITCHES);
}

/// Someone begins to choose another window: those that are nearly there are there.
pub fn settle() {
    say(SETTLE);
}

/// The desktop was before the widgets, and they are before it again.
pub fn widgets_are_back() {
    say(BACK);
}

/// Returns whether somebody hears it.
fn say(what: u32) -> bool {
    let to = HEARS.load(Ordering::Relaxed);
    to != 0 && unsafe { PostThreadMessageW(to, what, WPARAM(0), LPARAM(0)) }.is_ok()
}

struct Worker {
    inbox: Receiver<Order>,
    /// Those who take pictures: several windows may come back at once.
    pictures: Vec<Post<Ask>>,
    /// How many each of them still has to take.
    busy: [usize; FLOCK],
    takers: Vec<JoinHandle<()>>,
    tell: Tell,
    note: PathBuf,
    _hooks: [Hook; 3],
    /// What goes before windows that are back too soon, and the live pictures on it; and those that are
    /// about to come back.
    veil: Pane,
    behind: Vec<(u64, Area, Thumbnail)>,
    /// The screens for which that was made.
    screens: Area,
    /// What of ours is before the pictures: the Dock and the pill, once more.
    lid: Pane,
    lid_id: [u64; 1],
    lids: Vec<(u64, Area, Thumbnail)>,
    lid_at: Area,
    /// All that was to be seen when nothing moved, the lowest first; and those of it that are not always on
    /// top.
    seen: Vec<(u64, Area)>,
    /// Those that went by themselves just now, and are on the veil until they fly; and when the last one did.
    leaving: Vec<u64>,
    left: Instant,
    /// The veil is to be seen.
    up: bool,
    /// They may go in a moment: said then.
    holds: Option<Instant>,
    touchpad: Touchpad,
    hovers: Option<Hover>,
    /// It is held for one window only: its own button was pressed.
    one_goes: bool,
    /// All went and one of them flies: the veil stays behind it until the widgets are back on the desktop.
    bares: Option<Instant>,
    /// The widgets are back before the desktop.
    desktop: Option<Instant>,
    veils: Vec<u64>,
    /// The window in front.
    front: u64,
    /// All of them are about to go.
    all_go: bool,
    /// One that is open is about to come to the front: said then; and it has, and flies as if it was minimised.
    switches: Option<Instant>,
    switched: bool,
    /// The window in use, of those that may fly.
    used: u64,
    /// The one that flew into its icon the last time: it is likely to be in front when they come back.
    flew: Option<u64>,
    /// Whether they were always on top when they were left.
    pinned: HashMap<u64, bool>,
    /// These came to the front or back, then.
    came: Vec<(u64, Instant)>,
    /// Where icons are that are not at rest.
    aims: Vec<(u64, Area)>,
    /// The timer to look after them, and when it is due; and whether it was just now.
    tick: Option<(usize, Instant)>,
    ticked: bool,
    coming: Vec<(u64, Instant)>,
    layout: Layout,
    /// Where windows were when they were last seen.
    areas: HashMap<u64, Area>,
    calm: Calm,
    /// What we have put away or brought back ourselves just now: that is no news.
    ours: Vec<(u64, Way, Instant)>,
    /// Those that wait for their picture, and the icon they were said to fly to.
    waiting: Vec<(Flight, Area, Instant)>,
    flying: Vec<Flying>,
    /// Those that are ready, and wait for others that come back at the same time; and when the last one did.
    gathered: Vec<(Flight, Flying)>,
    joined: Instant,
    /// The one that is expected to fly next, with its first picture; the one whose picture is
    /// being taken for that; and who comes after it.
    ready: Option<Flying>,
    expected: Option<Flight>,
    /// Since when.
    asked_for: Instant,
    /// A picture did not come in time, and none has come since.
    late: bool,
    /// The computer was asleep, or the screens are others: what cards are made with may be of no use any more.
    anew: bool,
    /// Those whose programs somebody wants to be left alone, and games that have the whole screen.
    alone: BTreeSet<u64>,
    games: games::Games,
    next: Option<Flight>,
    /// What was about to happen while something still flew, and since when that is known.
    asked: Option<(Way, Instant)>,
    /// The last one of which there was no picture, and when: not again and again.
    failed: Option<(Flight, Instant)>,
    /// What the Dock was told that flies.
    told: Vec<Flies>,
    beat: Beat,
    every: Duration,
    /// Skies for the next ones.
    spare: Vec<Pane>,
    /// The same for cards, once there was one.
    deck: Option<card::Deck>,
    tables: Vec<card::Table>,
    /// Programs that start.
    starts: launch::Starts,
    stops: bool,
}

/// How long it took to put the veil before all windows.
#[cfg(test)]
static VEILED: std::sync::Mutex<Vec<Duration>> = std::sync::Mutex::new(Vec::new());
/// The next look at what cards are made with says that it is gone, as after a driver began anew.
#[cfg(test)]
static BREAKS: AtomicBool = AtomicBool::new(false);
/// No picture comes, as if DWM hung.
#[cfg(test)]
static STALLS: AtomicBool = AtomicBool::new(false);
/// How many pictures of windows were taken, or tried.
#[cfg(test)]
static SHOTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// When the last pictures were begun, and how long each took.
#[cfg(test)]
static FRAMES: std::sync::Mutex<Vec<(Instant, Duration)>> = std::sync::Mutex::new(Vec::new());

impl Worker {
    fn new(inbox: Receiver<Order>, me: Post<Order>, note: PathBuf, tell: Tell) -> Option<Worker> {
        let hook = |from, to| Hook(unsafe { SetWinEventHook(from, to, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT) });
        super::keys::tell_genie(true);
        let hooks = [hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED), hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND)];
        let taker = |i| {
            let me = me.clone();
            thread("genie pictures", |inbox, _| Some((inbox, Pane::stage()?)), move |(inbox, stage)| take(i, inbox, stage, me)).ok()
        };
        let (pictures, takers) = (0..FLOCK).map(taker).collect::<Option<Vec<_>>>()?.into_iter().unzip();
        // (the first time takes DWM longer: nobody sees it)
        let (veil, lid) = (Pane::stage()?, Pane::stage()?);
        let touchpad = Touchpad::listen(veil.0);
        for p in [&veil, &lid] {
            p.cloak(true);
            p.show(&[], Some(all_screens()));
            p.hide();
            p.cloak(false);
        }
        Some(Worker {
            inbox,
            pictures,
            takers,
            busy: [0; FLOCK],
            tell,
            note,
            _hooks: hooks,
            veil,
            behind: Vec::new(),
            screens: Area::default(),
            lid_id: [lid.0.0 as u64],
            lid,
            lids: Vec::new(),
            lid_at: Area::default(),
            seen: Vec::new(),
            leaving: Vec::new(),
            left: Instant::now(),
            up: false,
            holds: None,
            touchpad,
            hovers: None,
            one_goes: false,
            bares: None,
            desktop: None,
            veils: Vec::new(),
            front: unsafe { GetForegroundWindow() }.0 as u64,
            all_go: false,
            flew: None,
            switches: None,
            switched: false,
            used: unsafe { GetForegroundWindow() }.0 as u64,
            pinned: HashMap::new(),
            came: Vec::new(),
            aims: Vec::new(),
            tick: None,
            ticked: false,
            coming: Vec::new(),
            layout: Layout::default(),
            areas: HashMap::new(),
            calm: Calm::default(),
            ours: Vec::new(),
            waiting: Vec::new(),
            flying: Vec::new(),
            gathered: Vec::new(),
            joined: Instant::now(),
            ready: None,
            asked: None,
            expected: None,
            asked_for: Instant::now(),
            late: false,
            anew: false,
            alone: BTreeSet::new(),
            games: games::Games::default(),
            next: None,
            failed: None,
            told: Vec::new(),
            beat: Beat::new(Duration::ZERO),
            every: Duration::ZERO,
            spare: (0..FLOCK).map(|_| Pane::sky()).collect::<Option<_>>()?,
            deck: None,
            tables: Vec::new(),
            starts: launch::Starts::default(),
            stops: false,
        })
    }

    fn message(&mut self, m: &MSG) {
        self.stops |= m.message == WM_QUIT;
        if m.message == SOON && m.hwnd.is_invalid() {
            self.drop_start();
            self.hold_still(None);
            if self.holds.is_some() && self.up && !super::desktop_in_front() {
                let _ = unsafe { DwmFlush() };
            }
            *KEYED.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            KEYED.1.notify_all();
        }
        // (one that fills the screen only becomes smaller)
        if m.message == LOWERS && m.hwnd.is_invalid() && self.idle() {
            let window = unsafe { GetForegroundWindow() };
            if self.calm.has(window.0 as u64) && !unsafe { IsZoomed(window) }.as_bool() {
                self.expect(Flight { id: window.0 as u64, way: Way::In, gone: false });
            }
        }
        if m.message == ANEW && m.hwnd.is_invalid() {
            self.anew = true;
        }
        if m.message == BACK && m.hwnd.is_invalid() {
            self.desktop = Some(Instant::now());
            unsafe { SetTimer(None, 0, WIDGETS.as_millis() as u32 + 1, None) };
        }
        if m.hwnd.is_invalid() && [SWITCHES, SETTLE].contains(&m.message) {
            self.drop_start();
            self.finish();
            if self.idle() && allowed() && !super::keys::elsewhere() {
                // (Tab goes down some time before Alt is let go)
                if m.message == SETTLE {
                    self.prepare();
                    self.look();
                } else {
                    self.switch();
                }
            }
        }
        // (not while something flies: that would have to wait for the other program. It is asked again soon)
        if m.message == HOVERS && m.hwnd.is_invalid() && self.hovers.is_none() && self.idle() && self.holds.is_none() {
            let (window, at) = (unsafe { GetForegroundWindow() }, pointer());
            let button = if self.calm.has(window.0 as u64) { is_minimise(window, at) } else { Some(false) };
            if button != Some(false) {
                let sure = button.is_some();
                let tick = unsafe { SetTimer(None, 0, if sure { PRESSES } else { GUESSES }, None) };
                self.hovers = (tick != 0).then(|| Hover { sure, tick, window, at, since: Instant::now(), up: false });
            } else {
                ASKED.store(place(window, at), Ordering::Relaxed);
            }
        }
        if let Some(h) = self.hovers.as_mut().filter(|h| m.message == WM_TIMER && m.hwnd.is_invalid() && m.wParam.0 == h.tick) {
            let (now, window, sure) = (pointer(), h.window, h.sure);
            let what = h.next(now, is_pressed(), Instant::now());
            if what != Hovers::On {
                let _ = unsafe { KillTimer(None, h.tick) };
                self.hovers = None;
            }
            match what {
                // (it may be any other: so only its picture is taken, which nobody sees)
                Hovers::Pressed if !sure => {
                    if self.idle() && unsafe { GetForegroundWindow() } == window {
                        self.expect(Flight { id: window.0 as u64, way: Way::In, gone: false });
                    }
                }
                // (it may be on the button beside it by now)
                Hovers::Pressed if self.idle() && self.holds.is_none() && unsafe { GetForegroundWindow() } == window && is_minimise(window, now) == Some(true) => {
                    self.hold_still(Some(Way::In));
                    self.one_goes = self.holds.is_some();
                }
                Hovers::Over { rests: true } => ASKED.store(place(window, now), Ordering::Relaxed),
                _ => {}
            }
            return;
        }
        if let Some(down) = (m.message == WM_INPUT).then(|| self.touchpad.swiped(m.lParam)).flatten() {
            self.drop_start();
            self.hold_still(Some(if down { Way::In } else { Way::Out }));
        }
        if m.message == WM_TIMER && m.hwnd.is_invalid() {
            // (what was made ready is not kept for long)
            let _ = unsafe { KillTimer(None, m.wParam.0) };
            self.starts.ticked(m.wParam.0);
            if self.tick.take_if(|t| t.0 == m.wParam.0).is_some() {
                self.ticked = true;
            }
            if self.ready.as_ref().is_some_and(|r| r.shot.taken.elapsed() >= KEPT) {
                let r = self.ready.take();
                self.put_back(r);
            }
        }
        unsafe { DispatchMessageW(m) };
    }

    /// Listen to what is new, without waiting.
    fn listen(&mut self) {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            self.message(&m);
        }
        while let Ok(o) = self.inbox.try_recv() {
            match o {
                Order::Layout(l) => self.set(l),
                Order::Aim(icons) => self.aims = icons,
                Order::Expect(id, way) => self.expect(Flight { id, way, gone: false }),
                Order::Fly(id, way) => {
                    self.drop_start();
                    self.go(Flight { id, way, gone: false });
                }
                Order::Prime(l) => self.prime(l),
                Order::Begin(l) => self.begin(l),
                Order::Recall(id) => self.recall(id),
                Order::Picture(from, id, shot) => {
                    self.busy[from] = self.busy[from].saturating_sub(1);
                    self.late = false;
                    self.picture(id, shot);
                }
                Order::Stop => self.stops = true,
            }
        }
        // (a program that is busy may take long to do it)
        self.ours.retain(|(.., t)| t.elapsed() < Duration::from_secs(10));
        let mut all = WENT.take();
        self.listen_for_start(&all);
        // (those we knew of already: see below)
        all.retain(|n| n.1 != News::Went || !self.leaving.contains(&n.0));
        // (one that was behind others has come to the front: it flies there, as if it had just come back)
        // (not once the veil is gone: then it is seen already)
        if self.up && self.switches.is_some_and(|t| t.elapsed() < SWITCHED) {
            // (the one that was in front may be so once more for a moment)
            for n in all.iter_mut().filter(|n| n.1 == News::Front && n.0 != self.used && self.calm.has(n.0) && !away(n.0)) {
                self.switches = None;
                // (Windows says so also when it does not let it, and then another one is in front)
                let front = unsafe { GetForegroundWindow() };
                let there = front.0 as u64 == n.0 || front.is_invalid() || is_called(front, &["ForegroundStaging"]) || is_called(front, &SWITCHER);
                if there && self.is_behind(n.0) {
                    let left = std::mem::replace(&mut self.front, n.0);
                    if self.layout.spots.iter().any(|s| s.id == left) && !self.came.iter().any(|c| c.0 == left) {
                        self.pinned.insert(left, is_on_top(left));
                    }
                    (n.1, self.switched) = (News::Back, true);
                } else {
                    // (it was to be seen already)
                    self.holds = None;
                }
                break;
            }
        }
        // (another one is wanted while one is on its way, and the veil is before it)
        let another = |n: &(u64, News)| n.1 == News::Front && self.calm.has(n.0) && !away(n.0) && !self.flying.iter().any(|f| f.id == n.0);
        if self.flying.iter().any(|f| f.trip.veiled()) && all.iter().any(another) {
            self.finish();
        }
        if let Some(n) = all.iter().rev().find(|n| n.1 != News::Went && self.calm.has(n.0)) {
            self.used = n.0;
        }
        // (Windows says it late sometimes, and by then another one would have set out)
        if self.all_go && !self.leaving.is_empty() {
            let late = |id: &u64| self.calm.has(*id) && !self.ours.iter().any(|o| (o.0, o.1) == (*id, Way::In)) && unsafe { IsIconic(handle(*id)) }.as_bool() && !self.leaving.contains(id) && !all.contains(&(*id, News::Went));
            let late: Vec<u64> = self.seen.iter().map(|s| s.0).filter(late).collect();
            all.extend(late.into_iter().map(|id| (id, News::Went)));
        }
        // (one that comes back before the veil is to be seen: nothing else is as urgent)
        self.not_on_top(&all);
        self.hold();
        // (first of all the veil: all else may wait for DWM, and each frame counts)
        for (id, _) in all.iter().filter(|n| n.1 == News::Went) {
            let theirs = self.calm.has(*id) && !self.ours.iter().any(|o| (o.0, o.1) == (*id, Way::In)) && allowed();
            if theirs && self.flying.is_empty() && self.seen.iter().any(|s| s.0 == *id) {
                if self.leaving.is_empty() {
                    self.all_go = self.holds.is_some() && !self.one_goes;
                }
                self.leaving.push(*id);
                // (someone pressed its button, or there is no other: no more will come)
                let pressed = self.expected.is_some_and(|e| (e.id, e.way) == (*id, Way::In)) || self.ready.as_ref().is_some_and(|r| (r.id, r.trip.way) == (*id, Way::In));
                let more = self.layout.spots.iter().any(|s| s.id != *id && !away(s.id));
                let now = Instant::now();
                self.left = if pressed || !more { now.checked_sub(GOES).unwrap_or(now) } else { now };
                unsafe { SetTimer(None, 0, GOES.as_millis() as u32 + 5, None) };
            }
        }
        for (id, _) in all.iter().filter(|n| matches!(n.1, News::Comes | News::Back)) {
            let theirs = self.calm.has(*id) && !self.ours.iter().any(|o| (o.0, o.1) == (*id, Way::Out)) && allowed();
            if theirs && self.flying.is_empty() && !self.coming.iter().any(|c| c.0 == *id) {
                self.coming.push((*id, Instant::now()));
            }
        }
        // (something else has come to the front: that is to be seen. But while they all go or come one after
        // the other is in front for a moment, and the veil is not to go for that)
        for (id, _) in all.iter().filter(|n| n.1 == News::Front && (self.switches.is_none() || !is_called(handle(n.0), &SWITCHER))) {
            let desktop = is_called(handle(*id), &["Progman", "WorkerW"]);
            if desktop {
                (self.tell)(self.told.clone()); // (the widgets are put back then, see `widgets_are_back`)
            } else {
                self.bares = None;
            }
            let theirs = self.calm.has(*id) || desktop;
            self.holds = self.holds.filter(|_| theirs).map(|t| t.min(Instant::now().checked_sub(HOLDS - PASSES).unwrap_or(t)));
        }
        self.cover();
        for (id, news) in all.iter().filter(|n| n.1 != News::Front) {
            let (id, way) = (*id, if *news == News::Went { Way::In } else { Way::Out });
            let ours = self.ours.iter().position(|o| (o.0, o.1) == (id, way));
            let theirs = self.calm.has(id) && ours.is_none();
            if let Some(i) = ours.filter(|_| *news != News::Comes) {
                self.ours.remove(i);
            }
            // (one that is leaving stays on the veil until it flies)
            if *news != News::Comes && !self.leaving.contains(&id) {
                self.behind.retain(|b| b.0 != id);
            }
            let covered = *news == News::Went && (self.is_covered(id) || self.goes_behind(id) || self.all_go && !self.leaving.is_empty() && self.in_front() != Some(id));
            let flies = self.flying.iter_mut().find(|f| f.id == id);
            match (news, flies) {
                (News::Went, Some(f)) => {
                    f.trip.went();
                    // (it may have begun to fade)
                    if let (Some(c), Some(d)) = (&f.card, &self.deck) {
                        let _ = d.fade(&c.table, 1.0);
                    }
                }
                (News::Back, Some(f)) => f.trip.came(Instant::now()),
                (News::Comes, Some(_)) => {}
                // (one behind another nobody sees go: to show it now would be a flash)
                (News::Went, None) if theirs && !covered => self.go(Flight { id, way, gone: true }),
                (News::Back, None) if theirs => self.go(Flight { id, way, gone: true }),
                // (its picture is taken now, and the veil is there before the window is)
                (News::Comes, None) if theirs && allowed() => {
                    self.expect(Flight { id, way, gone: false });
                    unsafe { SetTimer(None, 0, COMES.as_millis() as u32 + 20, None) };
                }
                _ => {}
            }
            if *news != News::Comes {
                self.coming.retain(|c| c.0 != id);
            }
            // (each takes a while, and one may come before the veil at any time)
            self.hold();
        }
        self.coming.retain(|c| c.1.elapsed() < COMES);
        self.waiting.retain(|(f, _, since)| !f.gone || since.elapsed() < WAITS);
        self.without_picture();
        if all.iter().any(|n| matches!(n.1, News::Comes | News::Back)) {
            // (it is alone: nobody to wait for)
            let now = Instant::now();
            self.joined = if self.switched { now.checked_sub(GATHERS).unwrap_or(now) } else { now };
        }
        self.cover();
        self.set_out();
        self.hold();
        // (for a while Windows moves them without a word)
        // (and one of them may have gone just now, before we heard of it: then it is needed as it was)
        let ticked = std::mem::take(&mut self.ticked) && !self.seen.iter().any(|s| self.calm.has(s.0) && away(s.0));
        if (!all.is_empty() || ticked) && self.idle() {
            self.prepare();
            self.look();
        }
        // (a swipe while the last one was landing)
        if self.idle() && let Some((way, _)) = self.asked.take().filter(|a| a.1.elapsed() < LANDS) {
            self.hold_still(Some(way));
        }
        // (what is on the veil has to be there before it is needed)
        if MOVED.take() {
            self.look_again(MOVES);
        }
        self.renew();
        // (that was only for the one of just now)
        self.switched = false;
        // (who hears of it asks at once)
        BUSY.store(!self.idle(), Ordering::SeqCst);
        self.report();
    }

    /// Pictures that don't come: nobody waits for them any longer. (DWM may hang, or the graphics card.)
    fn without_picture(&mut self) {
        for i in (0..self.waiting.len()).rev().filter(|i| self.waiting[*i].2.elapsed() >= WAITS).collect::<Vec<_>>() {
            let (f, ..) = self.waiting.remove(i);
            self.late = true;
            self.failed = Some((f, Instant::now()));
            self.misses(|t| t.id == f.id);
            self.plainly(f);
        }
        if self.expected.is_some() && self.asked_for.elapsed() >= WAITS && self.expected.take().is_some() {
            self.late = true;
        }
    }

    /// Everything that is made with DWM's or the graphics card's help is made again, before the next one flies.
    fn renew(&mut self) {
        if !self.idle() || !std::mem::take(&mut self.anew) {
            return;
        }
        self.start_gives_way();
        self.ready = None;
        self.expected = None;
        self.deck = None;
        self.tables.clear();
        self.behind.clear();
        self.lids.clear();
        self.lid_at = Area::default();
        if self.layout.look == Look::Card {
            self.lay_out();
        }
        self.prepare();
        self.look();
    }

    /// All that fly are there now: someone wants something else.
    fn finish(&mut self) {
        let mut on = Vec::new();
        let mut there = Vec::new();
        for f in std::mem::take(&mut self.flying) {
            match (f.trip.way, f.away()) {
                (Way::Out, true) if f.trip.owes() => {
                    self.plainly(Flight { id: f.id, way: Way::Out, gone: false });
                    there.push(f);
                }
                (Way::Out, false) | (Way::In, true) => there.push(f),
                // (Windows is about to do it)
                _ => on.push(f),
            }
        }
        self.flying = on;
        if there.is_empty() {
            return;
        }
        // (first the veil: each of them is right behind it)
        self.cover();
        there.into_iter().for_each(|f| self.land(f));
        if self.idle() {
            self.prepare();
            self.look();
        }
    }

    /// A window that is open already is about to come to the front: the veil shows how it was until that flies.
    fn switch(&mut self) {
        let now = Instant::now();
        (self.switches, self.switched) = (Some(now), false);
        self.holds = Some(now.checked_sub(HOLDS - PASSES).unwrap_or(now));
        self.one_goes = false;
        unsafe { SetTimer(None, 0, PASSES.as_millis() as u32 + 10, None) };
        self.cover();
    }

    /// Others were before it, so that much of it was not to be seen.
    fn is_behind(&self, id: u64) -> bool {
        let Some(i) = self.seen.iter().position(|s| s.0 == id) else { return false };
        let a = self.seen[i].1;
        let common = |b: &Area| {
            let (w, h) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
            w.max(0) as i64 * h.max(0) as i64
        };
        self.seen[i + 1..].iter().filter(|(o, _)| self.layout.spots.iter().any(|s| s.id == *o)).any(|(_, b)| common(b) * 2 >= a.w as i64 * a.h as i64)
    }

    /// The veil is there before anything goes, or comes back to an empty desktop. `way`: what is about to
    /// happen, if that is known. (Not when something of Windows is in front: that may be about to go instead,
    /// and is not on the veil.)
    fn hold_still(&mut self, way: Option<Way>) {
        self.one_goes = false;
        if self.holds.is_some() || !self.idle() || !allowed() {
            // (the last one is about to land: then this comes right after it)
            self.asked = way.filter(|_| !self.idle()).map(|w| (w, Instant::now()));
            return;
        }
        self.asked = None;
        self.calm_again();
        // (after a swipe Windows has something in front that nobody sees: then it is the one before all others)
        let front = unsafe { GetForegroundWindow() };
        let none = front.is_invalid() || is_called(front, &["ForegroundStaging"]);
        let id = if none { behind(&[], &self.layout.over).iter().rev().map(|l| l.0.0 as u64).find(|id| self.layout.spots.iter().any(|s| s.id == *id)).unwrap_or(0) } else { front.0 as u64 };
        let goes = self.layout.spots.iter().any(|s| s.id == id) && self.calm.has(id);
        let comes = || (none || is_called(front, &["Progman", "WorkerW"])) && self.layout.spots.iter().any(|s| self.calm.has(s.id)) && self.layout.spots.iter().all(|s| away(s.id));
        if !match way {
            Some(Way::In) => goes,
            Some(Way::Out) => comes(),
            None => goes || comes(),
        } {
            return;
        }
        // (what is there now is on it. Before an empty desktop there is nothing new, and no time: with a key
        // they are back at once)
        // (it may go while we look, or have gone already: then what we saw before is right. And both must
        // have seen the same)
        if goes {
            if !away(id) || !self.behind.iter().any(|b| b.0 == id) {
                self.prepare();
            }
            self.seen = self.behind.iter().map(|b| (b.0, b.1)).collect();
            self.used = id;
        }
        self.holds = Some(Instant::now());
        self.desktop = None;
        // (its picture at once: that takes a while)
        if goes {
            self.expect(Flight { id, way: Way::In, gone: false });
        } else if let Some(id) = self.flew {
            self.expect(Flight { id, way: Way::Out, gone: false });
        }
        unsafe { SetTimer(None, 0, HOLDS.as_millis() as u32 + 10, None) };
        // (nobody says when one is before the veil: look for it)
        self.came.push((0, Instant::now()));
        self.look_again(10);
        self.cover();
    }

    /// The veil is before all windows that nobody is to see yet.
    fn cover(&mut self) {
        let flies = self.flying.iter().filter(|f| f.trip.veiled()).map(|f| f.id);
        let waits = self.waiting.iter().filter(|(f, ..)| f.way == Way::Out && f.gone).map(|(f, ..)| f.id);
        let ready = self.gathered.iter().map(|(f, _)| f.id);
        let now: Vec<u64> = flies.chain(waits).chain(ready).chain(self.coming.iter().map(|c| c.0)).chain(self.starts.veiled()).collect();
        self.veils = now;
        let goes = |f: &Flight| f.way == Way::In && f.gone;
        // (once they fly the screen itself is as the veil: what comes to the front then is to be seen)
        let leave = !self.leaving.is_empty() || self.waiting.iter().any(|w| goes(&w.0)) || self.gathered.iter().any(|g| goes(&g.0));
        self.holds = self.holds.filter(|t| t.elapsed() < HOLDS && !leave);
        let back = self.desktop.is_some_and(|t| t.elapsed() >= WIDGETS);
        self.bares = self.bares.filter(|t| t.elapsed() < DESKTOP && !back);
        match (self.up, leave || self.holds.is_some() || !self.veils.is_empty() || self.bares.is_some()) {
            (false, true) => {
                self.up = true;
                #[cfg(test)]
                let t = Instant::now();
                // (each frame counts: it is shown as it was prepared. And it stays as it is while it is to
                // be seen: others may be coming back at the same time, which are not to be on it)
                if self.behind.is_empty() {
                    self.prepare();
                }
                // (one may have been back already when it was prepared, before we heard of it)
                let not = &self.veils;
                self.behind.retain(|b| !not.contains(&b.0));
                self.raise(Some(all_screens()));
                // (one may have been moved a moment ago)
                // (when they are about to go, one may have gone already before we hear of it. It is needed as it was)
                let (corner, leaving, go) = (self.screens, &self.leaving, self.holds.is_some());
                self.behind.retain_mut(|(id, at, live)| {
                    if leaving.contains(id) || go && unsafe { IsIconic(handle(*id)) }.as_bool() {
                        return true;
                    }
                    let now = visible(handle(*id)).filter(|_| !away(*id));
                    if let Some(a) = now.filter(|a| a != at) {
                        live.place(Area { x: a.x - corner.x, y: a.y - corner.y, ..a });
                        *at = a;
                    }
                    now.is_some()
                });
                #[cfg(test)]
                VEILED.lock().unwrap().push(t.elapsed());
            }
            (true, false) => {
                self.up = false;
                self.switches = None;
                // (the Dock on the lid stays until the pictures are behind the real one)
                self.veil.hide();
                self.flying.iter().for_each(|f| f.show_behind(&self.layout.over));
                self.starts.show_behind(&self.layout.over);
                self.lid.hide();
                // (while something flies it would hold that up)
                if self.idle() {
                    self.prepare();
                }
            }
            _ => {}
        }
    }

    /// The veil shows all that is on the screen, without what is to stay unseen. DWM takes a frame or
    /// two for that while something moves, so it is done beforehand, as long as a window may come
    /// back. (Nothing is painted while the veil is hidden.)
    fn prepare(&mut self) {
        // (nobody to fly for)
        if self.layout.spots.is_empty() && !self.starts.any() {
            self.lids.clear();
            return self.behind.clear();
        }
        self.make_lid();
        // (some are back a moment before we hear of it)
        let not: Vec<u64> = self.veils.iter().copied().chain(self.layout.spots.iter().filter(|s| s.minimised).map(|s| s.id)).collect();
        let not = if self.veils.is_empty() { Vec::new() } else { not };
        let (all, now) = (all_screens(), behind(&not, &self.layout.over));
        if std::mem::replace(&mut self.screens, all) != all {
            self.behind.clear();
        }
        // (the later one is before the others: what comes after the first change is made anew)
        let same = self.behind.iter().zip(&now).take_while(|((id, at, _), (h, a))| *id == h.0 as u64 && at == a).count();
        self.behind.truncate(same);
        for (h, at) in now.into_iter().skip(same) {
            if let Some(live) = Thumbnail::new(self.veil.0, h) {
                live.place(Area { x: at.x - all.x, y: at.y - all.y, ..at });
                self.behind.push((h.0 as u64, at, live));
            }
        }
    }

    /// The veil goes before all windows. (First of all the Dock's: otherwise it would be missing for a moment.)
    fn raise(&mut self, at: Option<Area>) {
        BUSY.store(true, Ordering::SeqCst);
        self.put_lid();
        // (a card that is out already is never behind it, not for one picture)
        self.starts.show_behind(self.above_veil());
        let above: Vec<u64> = self.above_veil().iter().copied().chain(self.starts.sky()).collect();
        self.veil.show(&above, at);
        self.flying.iter().for_each(|f| f.show_behind(self.above_veil()));
    }

    /// What the veil and the pictures are behind: the lid, if there is one. (Without a Dock it lies anywhere,
    /// also behind the veil.)
    fn above_veil(&self) -> &[u64] {
        if self.lids.is_empty() { &[] } else { &self.lid_id }
    }

    /// The Dock and the pill are to be seen before the pictures.
    fn put_lid(&mut self) {
        self.make_lid();
        if self.lids.is_empty() {
            self.lid.hide();
        } else {
            self.lid.show(&[], Some(self.lid_at));
        }
    }

    /// (As the veil: quick as long as it is hidden, so it is done beforehand.) Returns whether something
    /// is different now: they come and go and move, also meanwhile.
    fn make_lid(&mut self) -> bool {
        // (DWM is not asked where they are: it would take a while, and they have no borders)
        let place = |id: u64| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(handle(id), &mut r) }.ok()?;
            Some(area(r)).filter(|a| a.w > 0 && a.h > 0 && !away(id))
        };
        let mut now: Vec<(u64, Area)> = self.layout.over.iter().filter_map(|id| Some((*id, place(*id)?))).collect();
        now.sort_unstable_by_key(|n| n.0);
        if self.lids.iter().map(|l| (l.0, l.1)).eq(now.iter().copied()) {
            return false;
        }
        self.lid_at = now.iter().map(|n| n.1).reduce(around).unwrap_or_default();
        self.lids.retain(|l| now.iter().any(|n| n.0 == l.0));
        for (id, at) in now {
            let i = self.lids.binary_search_by_key(&id, |l| l.0).or_else(|i| {
                let live = Thumbnail::new(self.lid.0, handle(id)).ok_or(())?;
                self.lids.insert(i, (id, at, live));
                Ok::<_, ()>(i)
            });
            if let Ok(i) = i {
                self.lids[i].1 = at;
            }
        }
        for (_, a, live) in &self.lids {
            live.place(Area { x: a.x - self.lid_at.x, y: a.y - self.lid_at.y, ..*a });
        }
        true
    }

    /// Look after those that came in so many milliseconds. (One timer is enough.)
    fn look_again(&mut self, ms: u32) {
        let due = Instant::now() + Duration::from_millis(ms as u64);
        if self.tick.is_some_and(|t| t.1 <= due) {
            return;
        }
        if let Some((old, _)) = self.tick.take() {
            let _ = unsafe { KillTimer(None, old) };
        }
        let new = unsafe { SetTimer(None, 0, ms, None) };
        self.tick = (new != 0).then_some((new, due));
    }

    /// None of them becomes one that is always on top by coming back: Windows takes that from where it puts
    /// them, and one before all others is all that is to be seen then. (Someone who wants that says so while
    /// it is in front.)
    fn not_on_top(&mut self, all: &[(u64, News)]) {
        for (id, news) in all {
            let left = match news {
                News::Went => *id,
                News::Back => 0,
                News::Front | News::Comes => std::mem::replace(&mut self.front, *id),
            };
            // (what it is just after it came says nothing)
            if left != 0 && (*news == News::Went || left != *id) && !self.came.iter().any(|c| c.0 == left) && self.layout.spots.iter().any(|s| s.id == left) {
                self.pinned.insert(left, is_on_top(left));
            }
            // (one that was only brought to the front is left alone: some are always on top just then)
            let came = match news {
                News::Went => false,
                News::Comes | News::Back => true,
                News::Front => left != *id && (self.up || self.holds.is_some()),
            };
            if came {
                self.came.retain(|c| c.0 != *id);
                self.came.push((*id, Instant::now()));
            }
        }
        if self.came.is_empty() {
            return;
        }
        let these: Vec<u64> = self.came.iter().map(|c| c.0).filter(|id| self.pinned.get(id) == Some(&false)).collect();
        for h in in_order(&these).into_iter().rev().filter(|h| is_on_top(h.0 as u64)) {
            let _ = unsafe { SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
        }
        self.came.retain(|c| c.1.elapsed() < SETTLES);
        if !self.came.is_empty() {
            self.look_again(if self.up { 10 } else { 40 });
        }
    }

    /// Windows are about to come back behind the veil: it takes a moment, and none is to get before it.
    fn watches(&self) -> bool {
        let comes = !self.veils.is_empty() || self.holds.is_some() && self.leaving.is_empty();
        self.up && comes && self.flying.is_empty()
    }

    /// A window that is always on top comes back before all others, also before the veil: that goes
    /// before it again.
    fn hold(&mut self) {
        if !self.up {
            return;
        }
        // (also those we have not heard of yet)
        let above = |id: u64| self.veils.contains(&id) || self.pinned.get(&id) == Some(&false) && self.layout.spots.iter().any(|s| s.id == id) && !away(id);
        let mut h = unsafe { GetWindow(self.veil.0, GW_HWNDPREV) }.ok();
        let mut is_above = false;
        for _ in 0..2000 {
            let Some(at) = h.filter(|h| !h.is_invalid() && !is_above) else { break };
            is_above = above(at.0 as u64);
            h = unsafe { GetWindow(at, GW_HWNDPREV) }.ok();
        }
        if is_above {
            self.raise(None);
        } else if self.make_lid() {
            self.put_lid();
        }
    }

    /// Say at once that this one sets out: the Dock needs a moment to come.
    fn announce(&mut self, f: Flight, icon: Area) {
        self.told.retain(|t| t.id != f.id);
        self.told.push(Flies { id: f.id, way: f.way, icon, brings: false });
        (self.tell)(self.told.clone());
    }

    /// These don't get to their icons after all: as if they had turned around, so that no icon
    /// takes them in.
    fn misses(&mut self, which: impl Fn(&Flies) -> bool) {
        let all: Vec<Flies> = self.told.iter().map(|t| if which(t) { Flies { way: Way::Out, brings: false, ..*t } } else { *t }).collect();
        if all != self.told {
            self.told = all;
            (self.tell)(self.told.clone());
        }
    }

    /// Say what has become of them: some have turned around, and some are there.
    fn report(&mut self) {
        let way = |id: u64| {
            let flies = self.flying.iter().find(|f| f.id == id).map(|f| f.trip.way);
            let flies = flies.or_else(|| self.gathered.iter().find(|(f, _)| f.id == id).map(|(f, _)| f.way));
            flies.or_else(|| Some(self.waiting.iter().find(|(f, ..)| f.id == id)?.0.way))
        };
        let brings = |id: u64| self.flying.iter().any(|f| f.id == id && f.trip.brings());
        let now = self.told.iter().filter(|t| !is_launch(t.id)).filter_map(|t| Some(Flies { way: way(t.id)?, brings: brings(t.id), ..*t }));
        let now: Vec<Flies> = now.chain(self.starts.flies()).collect();
        if now != self.told {
            self.told = now;
            (self.tell)(self.told.clone());
        }
    }

    fn set(&mut self, l: Layout) {
        self.areas.retain(|id, _| l.spots.iter().any(|s| s.id == *id));
        self.pinned.retain(|id, _| l.spots.iter().any(|s| s.id == *id));
        // (some were away before we were there)
        for s in l.spots.iter().filter(|s| s.minimised) {
            self.pinned.entry(s.id).or_insert_with(|| is_on_top(s.id));
        }
        // (a game that was put away is still one: it comes back to the whole screen)
        let was = std::mem::take(&mut self.alone);
        for s in &l.spots {
            if s.alone || if s.minimised { was.contains(&s.id) } else { fills_screen(s.area) && self.games.plays(handle(s.id)) } {
                self.alone.insert(s.id);
            }
        }
        let alone = &self.alone;
        self.calm.leave(|id| alone.contains(&id), &Real);
        self.areas.extend(l.spots.iter().filter(|s| !s.minimised).map(|s| (s.id, s.area)));
        if !ENDS.load(Ordering::SeqCst) && allowed() {
            if let Err(e) = self.calm.follow(l.spots.iter().map(|s| s.id).filter(|id| !alone.contains(id)), &self.note, &Real) {
                eprintln!("creative-island: no genie effect for new windows: {e}");
            }
            // (the app may have ended meanwhile)
            if ENDS.load(Ordering::SeqCst) {
                give_back(&self.note, &Real);
            }
        }
        // (made ready in another way)
        if l.look != self.layout.look {
            let r = self.ready.take();
            self.put_back(r);
            self.start_gives_way();
        }
        self.layout = l;
        if self.layout.look == Look::Card && self.deck.is_none() && self.idle() {
            self.lay_out();
        }
        // (not while something flies: that would have to wait)
        if self.idle() {
            self.prepare();
            self.look();
        }
    }

    fn calm_again(&mut self) {
        if !ENDS.load(Ordering::SeqCst) {
            self.calm.again(&Real);
            // (the app may have ended meanwhile, and the note is gone by then)
            if ENDS.load(Ordering::SeqCst) {
                self.calm.end(&Real);
            }
        }
    }

    /// Remember what is to be seen, as long as nothing moves.
    fn look(&mut self) {
        if self.idle() {
            if allowed() {
                self.calm_again();
            }
            self.seen = behind(&[], &self.layout.over).into_iter().map(|(h, a)| (h.0 as u64, a)).collect();
            // (a question of a program belongs to its window; what belongs to none is in front of all)
            let front = unsafe { GetForegroundWindow() };
            let has = |h: HWND| self.layout.spots.iter().any(|s| s.id == h.0 as u64);
            let owner = unsafe { GetAncestor(front, GA_ROOTOWNER) };
            if has(front) {
                self.used = front.0 as u64;
            } else if has(owner) {
                self.used = owner.0 as u64;
            } else if !front.is_invalid() && !self.layout.over.contains(&(front.0 as u64)) && !is_called(front, &["ForegroundStaging"]) && !is_called(front, &SWITCHER) {
                self.used = 0;
            }
        }
    }

    /// The one that was before all others of those that may fly.
    fn in_front(&self) -> Option<u64> {
        self.seen.iter().rev().map(|s| s.0).find(|id| self.calm.has(*id) && self.layout.spots.iter().any(|s| s.id == *id))
    }

    /// One that goes, too, was before it.
    fn goes_behind(&self, id: u64) -> bool {
        self.seen.iter().skip_while(|s| s.0 != id).skip(1).any(|s| self.leaving.contains(&s.0))
    }

    /// Another window that is still there was before all of this one.
    fn is_covered(&self, id: u64) -> bool {
        let Some(i) = self.seen.iter().position(|s| s.0 == id) else { return false };
        let a = self.seen[i].1;
        let hides = |b: &Area| b.x <= a.x + 2 && b.y <= a.y + 2 && b.x + b.w >= a.x + a.w - 2 && b.y + b.h >= a.y + a.h - 2;
        // (only windows of programs: others may be see-through)
        self.seen[i + 1..].iter().filter(|(o, _)| self.layout.spots.iter().any(|s| s.id == *o)).any(|(o, b)| hides(b) && (!away(*o) || self.leaving.contains(o)))
    }

    fn idle(&self) -> bool {
        self.flying.is_empty() && self.waiting.is_empty() && self.gathered.is_empty() && self.veils.is_empty() && self.leaving.is_empty() && !self.up
    }

    fn can(&self, f: Flight) -> bool {
        let away = away(f.id);
        // (one that went by itself may be back already, and the other way round)
        let there = if f.way == Way::In { f.gone == away } else { f.gone != away };
        there && self.calm.has(f.id) && allowed()
    }

    /// The window's icon, if it can fly.
    fn icon(&self, f: Flight) -> Option<Area> {
        self.icon_of(f.id).filter(|_| self.can(f))
    }

    /// The same for one that was to go, and has gone before we heard of it.
    fn icon_gone(&self, f: Flight) -> Option<Area> {
        self.icon_of(f.id).filter(|_| self.calm.has(f.id) && allowed() && away(f.id))
    }

    fn icon_of(&self, id: u64) -> Option<Area> {
        let rests = self.layout.spots.iter().find(|s| s.id == id).map(|s| s.icon)?;
        // (a painted one flies to where it rests, as it always did)
        let aimed = self.aims.iter().find(|a| a.0 == id && self.layout.look == Look::Card);
        Some(aimed.map_or(rests, |a| a.1))
    }

    fn ask(&mut self, f: Flight) -> bool {
        let back = f.way == Way::Out && (f.gone || self.holds.is_some() || self.coming.iter().any(|c| c.0 == f.id));
        self.ask_for(f, back)
    }

    /// `back`: it may have to paint itself first.
    fn ask_for(&mut self, f: Flight, back: bool) -> bool {
        let icon = self.icon_of(f.id);
        self.ask_picture(Ask::Take { id: f.id, seen: self.areas.get(&f.id).copied(), icon, back, opens: false, edge: self.layout.edge, look: self.layout.look })
    }

    /// The one with the least to do takes it.
    fn ask_picture(&mut self, ask: Ask) -> bool {
        let free = (0..FLOCK).min_by_key(|i| self.busy[*i]).unwrap_or(0);
        self.busy[free] += 1;
        self.pictures[free].send(ask).is_ok()
    }

    /// Take its picture now, so that it can fly at once.
    fn expect(&mut self, f: Flight) {
        // (a key may have put it away already, and it is still on the veil)
        let gone = || (f.way == Way::In && self.holds.is_some()).then(|| self.icon_gone(f)).flatten();
        let icon = self.icon(f).or_else(gone);
        let ready = self.ready.as_ref().is_some_and(|r| icon.is_some_and(|i| r.fits(f, i, self.layout.edge)));
        let failed = self.failed.is_some_and(|(o, t)| (o.id, o.way) == (f.id, f.way) && t.elapsed() < FRESH);
        if ready || failed || self.expected == Some(f) {
            return;
        }
        // (nothing gets in the way of what flies; and once that has landed, it may go back)
        if self.expected.is_some() || !self.waiting.is_empty() || !self.flying.is_empty() {
            self.next = Some(f);
        } else if icon.is_some() && self.ask(f) {
            (self.expected, self.asked_for) = (Some(f), Instant::now());
            unsafe { SetTimer(None, 0, WAITS.as_millis() as u32 + 20, None) };
        }
    }

    fn go(&mut self, f: Flight) {
        if let Some(o) = self.flying.iter_mut().find(|o| o.id == f.id) {
            if let Some(way) = o.trip.turn(f.way, twice(), Instant::now()) {
                // (its picture may have begun to fade)
                match (&o.card, &self.deck) {
                    (Some(c), Some(d)) => _ = d.fade(&c.table, 1.0),
                    _ => o.paint(o.trip.at(), true, false),
                }
                self.plainly(Flight { way, ..f });
            }
            return;
        }
        // (it is open, but perhaps behind others)
        if f.way == Way::Out && !f.gone && self.calm.has(f.id) && !away(f.id) && allowed() {
            self.finish();
            if self.idle() {
                self.prepare();
                self.look();
                if f.id != self.used && self.is_behind(f.id) {
                    self.switch();
                }
            }
            return self.plainly(f);
        }
        // (it sets out in a moment. Wanted elsewhere it is there, and only has to be shown)
        if let Some(i) = self.gathered.iter().position(|(o, _)| o.id == f.id) {
            if f.way == Way::In && self.gathered[i].0.way == Way::Out {
                let (_, new) = self.gathered.remove(i);
                self.put_back(Some(new));
                self.plainly(f);
            }
            return;
        }
        if let Some((o, _, since)) = self.waiting.iter_mut().find(|(o, ..)| o.id == f.id) {
            // (the other way before it has even begun: also a double click)
            if f.gone && !o.gone && o.way == Way::Out {
                *since = Instant::now();
                unsafe { SetTimer(None, 0, WAITS.as_millis() as u32 + 20, None) };
            }
            o.gone |= f.gone;
            return;
        }
        // (of those that go or come together only one flies)
        if f.gone && !self.flying.is_empty() {
            self.leaving.retain(|l| *l != f.id);
            self.behind.retain(|b| b.0 != f.id);
            return;
        }
        if f.gone && !self.makes_room(f) {
            return;
        }
        let Some(icon) = self.icon(f).filter(|_| self.waiting.len() + self.flying.len() + self.gathered.len() < FLOCK) else { return self.plainly(f) };
        if !f.gone {
            self.announce(f, icon);
        }
        let edge = self.layout.edge;
        self.check_deck();
        if let Some(mut r) = self.ready.take_if(|r| r.fits(f, icon, edge)) {
            if let (Some(c), Some(d), true) = (&mut r.card, &self.deck, r.icon != icon) {
                let _ = d.aim(c, icon, r.shot.at, f.way);
                r.icon = icon;
            }
            return self.launch(f, r);
        }
        if self.switched && f.gone && f.way == Way::Out && self.layout.look == Look::Card {
            if let Some(new) = self.early(f, icon) {
                // (it was open all the time)
                self.ask_for(f, false);
                return self.launch(f, new);
            }
        }
        // (those who take pictures are all held up: not again)
        if self.late && self.busy.iter().all(|b| *b > 0) {
            return self.plainly(f);
        }
        // (it may be on its way already)
        if self.expected.take_if(|e| (e.id, e.way) == (f.id, f.way)).is_some() || self.ask(f) {
            self.waiting.push((f, icon, Instant::now()));
            unsafe { SetTimer(None, 0, WAITS.as_millis() as u32 + 20, None) };
        } else {
            self.plainly(f);
        }
    }

    /// A picture has come.
    fn picture(&mut self, id: u64, shot: Option<Shot>) {
        self.show_picture(id, shot);
        self.go_on();
    }

    /// What had to wait may be made ready now.
    fn go_on(&mut self) {
        if let Some(f) = self.next.take() {
            self.expect(f);
        }
    }

    fn show_picture(&mut self, id: u64, shot: Option<Shot>) {
        // (someone may want to put it away again already, and waits for a picture, too)
        let wanted = self.expected.is_some_and(|e| e.id == id) || self.waiting.iter().any(|w| w.0.id == id);
        if self.start_picture(id, &shot) && !wanted {
            return;
        }
        // (its card did not wait for it)
        let on = self.flying.iter().chain(self.gathered.iter().map(|g| &g.1)).find(|f| f.id == id);
        match (on.and_then(|f| f.card.as_ref()), &shot) {
            (Some(c), Some(s)) => return c.table.fill(&s.canvas),
            // (it lets nobody take a picture: then it is just there)
            (Some(_), None) => return self.finish(),
            _ => {}
        }
        let waits = self.waiting.iter().position(|(f, ..)| f.id == id).map(|i| self.waiting.remove(i));
        let expected = self.expected.take_if(|e| e.id == id);
        let Some(f) = waits.map(|(f, ..)| f).or(expected) else { return };
        if shot.is_none() {
            self.failed = Some((f, Instant::now()));
        }
        // (one that has set out goes where it was said to: the layout may have changed since)
        // (one that was expected back may be there by now, behind the veil)
        let back = || (self.up && !away(f.id)).then(|| self.icon_of(f.id)).flatten();
        // (and one that was expected to go may have gone by now, before we heard of it)
        let already = || if f.way == Way::In { self.icon_gone(f) } else { back() };
        let icon = waits.map_or_else(|| self.icon(f).or_else(already), |(_, icon, _)| self.can(f).then_some(icon));
        let new = shot.zip(icon).and_then(|(shot, icon)| {
            self.every = period();
            let mut shot = shot;
            if shot.look == Look::Card {
                if let Some(c) = self.deal(f, &shot, card::Shows::Now, icon) {
                    return Flying::card(f, shot, icon, c, self.every);
                }
                // (Windows can't: painted, then)
                if shot.edge.stands() {
                    shot.turned = turned(shot.canvas.picture()?, shot.edge);
                }
            }
            Flying::new(f, shot, icon, self.spare.pop().or_else(Pane::sky)?, self.every)
        });
        match new {
            Some(new) if waits.is_some() => self.launch(f, new),
            Some(new) => {
                let r = self.ready.replace(new);
                self.put_back(r);
                unsafe { SetTimer(None, 0, KEPT.as_millis() as u32 + 50, None) };
            }
            None if waits.is_some() => self.plainly(f),
            None => {}
        }
    }

    /// A card is there already, but too faint to be seen.
    fn unveil(&self, f: &Flying) {
        if let (Some(c), Some(d)) = (&f.card, &self.deck) {
            let _ = d.fade(&c.table, 1.0);
        }
    }

    /// It does not fly after all.
    fn put_back(&mut self, f: Option<Flying>) {
        if let Some(c) = f.and_then(|f| f.card) {
            self.keep(c.table);
        }
    }

    /// Nothing is on this table any more: it is kept for the next card.
    fn keep(&mut self, table: card::Table) {
        // (or it would be seen once more as it was, the next time)
        if let Some(d) = &self.deck {
            let _ = d.fade(&table, 0.0);
        }
        table.clear();
        if self.tables.len() < 2 {
            self.tables.push(table);
        }
    }

    /// What cards are made with may be of no use any more: then neither are those that lie ready.
    fn check_deck(&mut self) {
        if self.deck.as_ref().is_none_or(|d| d.works()) {
            return;
        }
        self.deck = None;
        self.tables.clear();
        self.ready.take_if(|r| r.card.is_some());
        self.starts.no_card_waits();
    }

    /// The first table takes a moment: beforehand.
    fn lay_out(&mut self) {
        match card::Deck::new().and_then(|d| Ok((d.table()?, d))) {
            Ok((t, d)) => {
                self.tables.push(t);
                self.deck = Some(d);
            }
            Err(e) => eprintln!("creative-island: windows can't fly as cards: {e}"),
        }
    }

    /// A card of a window that is there already: at first only its icon is seen, so it need not wait for the
    /// picture of the window.
    fn early(&mut self, f: Flight, icon: Area) -> Option<Flying> {
        let at = visible(handle(f.id)).filter(|a| a.w > 0 && a.h > 0 && !is_parked(*a))?;
        let point = unsafe { GetDpiForWindow(handle(f.id)) }.max(96) as f32 / 96.0;
        let shot = Shot { canvas: Canvas::new(1, 1)?, turned: None, edge: self.layout.edge, look: Look::Card, at, point, taken: Instant::now(), room: None };
        self.every = period();
        let c = self.deal(f, &shot, card::Shows::Later, icon)?;
        Flying::card(f, shot, icon, c, self.every)
    }

    /// Make a card of it.
    fn deal(&mut self, f: Flight, shot: &Shot, shows: card::Shows, icon: Area) -> Option<card::Played> {
        let face = self.layout.faces.iter().find(|a| a.0 == f.id).map(|a| a.1.clone());
        // (nothing is to wait while windows come back or fly: they are looked after here. One that goes is still
        // in its place)
        let calm = (f.way == Way::In || !self.up || self.switched) && self.flying.is_empty();
        self.lay_card(shot, shows, icon, face.as_ref().map(|f| &*f.0), f.way, calm)
    }

    fn lay_card(&mut self, shot: &Shot, shows: card::Shows, icon: Area, face: Option<&crate::shell::Art>, way: Way, wait: bool) -> Option<card::Played> {
        // (Windows' part of it may have been started anew, or the graphics card: then so is ours, and this one flies all
        // the same)
        for again in [true, false] {
            self.check_deck();
            if self.deck.is_none() {
                self.lay_out();
            }
            let deck = self.deck.as_ref()?;
            let table = self.tables.pop().map_or_else(|| deck.table(), Ok);
            match table.and_then(|t| deck.lay(t, shot, shows, icon, face, way, wait)) {
                Ok(c) => return Some(c),
                Err(e) => {
                    eprintln!("creative-island: no card for a window{}: {e}", if again { ", once more" } else { "" });
                    self.deck = None;
                    self.tables.clear();
                }
            }
        }
        None
    }

    /// From now on its picture stands for the window.
    fn launch(&mut self, f: Flight, mut new: Flying) {
        // (too late: another one flies)
        if f.gone && !self.flying.is_empty() {
            self.misses(|t| t.id == f.id);
            self.leaving.retain(|l| *l != f.id);
            self.behind.retain(|b| b.0 != f.id);
            return self.put_back(Some(new));
        }
        if f.gone {
            self.gathered.push((f, new));
            unsafe { SetTimer(None, 0, 10, None) };
            return;
        }
        new.trip = new.trip_of(f, self.every);
        if !self.up {
            new.show_behind(&self.layout.over);
        } else {
            new.show_behind(self.above_veil());
        }
        self.unveil(&new);
        let leaves = f.way == Way::In && !f.gone;
        if leaves {
            self.flew = Some(f.id);
            self.plainly(f);
        }
        // (those that are on their way already are not to wait for this one)
        if !self.flying.is_empty() {
            return self.flying.push(new);
        }
        self.beat = Beat::new(self.every);
        if leaves {
            until(PROMPT, || new.away()); // (most are gone in a moment)
        }
        // (its next picture at once: the first one is on the screen soon, and that waits for nobody)
        self.go_all(vec![new], self.every);
    }

    /// Of these the one that is before the others. (Of those that are away we only know how it was.)
    fn foremost(&self, all: &[Flight]) -> Option<Flight> {
        let order = in_order(&all.iter().map(|f| f.id).collect::<Vec<_>>());
        all.iter().copied().max_by_key(|f| match f.way {
            Way::In => (0, self.seen.iter().position(|s| s.0 == f.id).map_or(0, |i| i + 1)),
            Way::Out => (1, order.len() - order.iter().position(|h| h.0 as u64 == f.id).unwrap_or(order.len())),
        })
    }

    /// Those that went or came back together and may fly.
    fn together(&self) -> Vec<Flight> {
        self.waiting.iter().map(|w| w.0).chain(self.gathered.iter().map(|g| g.0)).filter(|f| f.gone).collect()
    }

    /// Only so many pictures are taken at once, and only one of them is needed: that of the foremost. So
    /// when there are too many, only that one stays. Returns whether `f` is it.
    fn makes_room(&mut self, f: Flight) -> bool {
        if self.waiting.len() + self.gathered.len() < FLOCK {
            return true;
        }
        let mut all = self.together();
        all.push(f);
        let one = self.foremost(&all);
        self.only(one);
        one == Some(f)
    }

    /// The others that went or came back together don't fly.
    fn only(&mut self, one: Option<Flight>) {
        let not: Vec<u64> = self.together().into_iter().map(|f| f.id).filter(|id| one.is_none_or(|o| o.id != *id)).collect();
        self.waiting.retain(|(f, ..)| !not.contains(&f.id));
        for (f, new) in std::mem::take(&mut self.gathered) {
            if not.contains(&f.id) {
                self.put_back(Some(new));
            } else {
                self.gathered.push((f, new));
            }
        }
        self.misses(|t| not.contains(&t.id));
    }

    /// Of those that went or came back together the one in front sets out, once its picture is ready. The
    /// others are just gone, or there once it has landed.
    fn set_out(&mut self) {
        let all = self.together();
        if all.is_empty() && self.leaving.is_empty() {
            return;
        }
        // (some need longer than the others, and it would be to be seen if one was still there. Those on
        // another desktop of Windows stay)
        let some_stay = || self.left.elapsed() < GOES * 2 && self.seen.iter().any(|(id, _)| self.calm.has(*id) && self.layout.spots.iter().any(|s| s.id == *id) && !away(*id));
        // (Windows says it late sometimes: the one in front may have gone already)
        let unheard = || self.left.elapsed() < GOES * 2 && self.in_front().is_some_and(|id| !all.iter().any(|f| f.id == id));
        let more_go = !self.leaving.is_empty() && if self.all_go { some_stay() || unheard() } else { self.left.elapsed() < GOES };
        // (while Windows brings them back the screen itself is held up)
        // (and when there is no other on this desktop nobody has to be waited for)
        let others = || self.layout.spots.iter().any(|s| self.calm.has(s.id) && !all.iter().any(|f| f.id == s.id) && !is_elsewhere(s.id));
        if all.iter().any(|f| f.way == Way::Out) && self.joined.elapsed() < GATHERS && others() || more_go {
            unsafe { SetTimer(None, 0, 10, None) };
            return;
        }
        // (now it is known who went together: one that was behind another nobody saw)
        let all: Vec<Flight> = all.into_iter().filter(|f| f.way == Way::Out || !self.is_covered(f.id)).collect();
        let one = self.foremost(&all);
        self.only(one);
        if let Some(f) = one.filter(|f| f.way == Way::In) {
            self.flew = Some(f.id);
        }
        if let Some((f, icon)) = one.and_then(|f| Some((f, self.icon(f)?))).filter(|(f, _)| !self.told.iter().any(|t| (t.id, t.way) == (f.id, f.way))) {
            self.announce(f, icon);
        }
        if self.waiting.iter().any(|(f, ..)| f.gone) {
            return;
        }
        let lid = self.above_veil().to_vec();
        let all: Vec<Flying> = std::mem::take(&mut self.gathered).into_iter().filter(|(f, _)| self.can(*f)).map(|(f, mut new)| {
            new.trip = new.trip_of(f, self.every);
            new.show_behind(&lid);
            self.unveil(&new);
            new
        }).collect();
        // (what flies is before the veil now, and nobody sees the others go)
        for id in std::mem::take(&mut self.leaving) {
            self.behind.retain(|b| b.0 != id);
        }
        if self.all_go && self.up && all.iter().any(|f| f.trip.way == Way::In) {
            self.bares = Some(Instant::now());
            unsafe { SetTimer(None, 0, DESKTOP.as_millis() as u32 + 5, None) };
        }
        self.beat = Beat::new(self.every);
        self.go_all(all, self.every);
        // (perhaps it can't)
        self.cover();
    }

    /// Wait until the screen has shown the last pictures, and make the next ones of all that fly.
    fn frame(&mut self) {
        self.hold();
        let waits = Instant::now();
        if unsafe { DwmFlush() }.is_err() || waits.elapsed() < Duration::from_micros(200) {
            std::thread::sleep(self.every / 2); // (there is no screen just now)
        }
        let started = Instant::now();
        if let Some(time) = self.beat.next(started) {
            let all = std::mem::take(&mut self.flying);
            self.go_all(all, time);
            // (once all of them have moved: in between some are missing)
            self.cover();
            if self.idle() {
                self.prepare();
                self.look();
            }
            if self.flying.is_empty() {
                self.go_on();
            }
        }
        #[cfg(test)]
        FRAMES.lock().unwrap().push((started, started.elapsed()));
    }

    /// The next picture of all of these. They are painted at the same time, each by its own thread: one
    /// after the other they would take longer than the screen shows one.
    fn go_all(&mut self, all: Vec<Flying>, time: Duration) {
        let mut on: Vec<(Flying, Next)> = Vec::new();
        for mut f in all {
            // (one that is there waits for the others: the veil is before it, too)
            if f.trip.is_there() && !self.veils.is_empty() {
                f.trip.rest(Instant::now());
                on.push((f, Next::default()));
            // (a window that is no more does not come back)
            } else if f.trip.way == Way::Out && !unsafe { IsWindow(Some(handle(f.id))) }.as_bool() {
                self.land(f);
            } else {
                let next = f.trip.step(time, f.away(), Instant::now());
                on.push((f, next));
            }
        }
        // (a card only has to be told when it turns around, and is before the Dock near its icon)
        let after = if self.up && !self.lids.is_empty() { vec![self.lid.0.0 as u64] } else if self.up { Vec::new() } else { self.layout.over.clone() };
        for (f, n) in on.iter_mut().filter(|(f, n)| f.trip.is_off() && !f.trip.is_there() && !n.over) {
            if let (Some(c), Some(d), true) = (&mut f.card, &self.deck, n.paint.is_some()) {
                let way = f.trip.way;
                if d.steer(c, way).unwrap_or(false) {
                    f.show_behind(&after);
                }
            }
        }
        let mut jobs: Vec<Job> = on.iter_mut().filter(|(f, n)| !n.over && f.card.is_none()).filter_map(|(f, n)| {
            let (t, shadow) = n.paint?;
            Some(Job(f, t, shadow))
        }).collect();
        let last = jobs.pop();
        std::thread::scope(|s| {
            for j in jobs {
                s.spawn(move || {
                    super::urgent();
                    j.run();
                });
            }
            if let Some(j) = last {
                j.run();
            }
        });
        for (f, next) in on {
            self.step(f, next);
        }
    }

    fn step(&mut self, f: Flying, Next { seen, tell, over, .. }: Next) {
        let id = f.id;
        if over {
            if !f.away() {
                self.misses(|t| t.id == id);
            }
            self.land(f);
        } else {
            if let Some(s) = seen {
                match (&f.card, &self.deck) {
                    (Some(c), Some(d)) => _ = d.fade(&c.table, s),
                    _ => f.sky.fade(s),
                }
            }
            self.flying.push(f);
        }
        match tell {
            Some(_) if over => {
                self.ours.push((id, Way::Out, Instant::now()));
                call_back(id);
            }
            Some(way) => self.plainly(Flight { id, way, gone: false }),
            None => {}
        }
    }

    /// It is over: keep the sky for the next one, without what is on it.
    fn land(&mut self, f: Flying) {
        if f.card.is_some() {
            // (two are enough: one flies, and the next one is made ready)
            return self.put_back(Some(f));
        }
        f.sky.hide();
        if self.spare.len() < FLOCK {
            // (the system keeps the picture of a hidden window: a small one will do)
            if let Some(c) = Canvas::new(1, 1) {
                f.sky.picture(&c, Area { x: 0, y: 0, w: 1, h: 1 }, None);
                self.spare.push(f.sky);
            }
        }
    }

    fn plainly(&mut self, f: Flight) {
        if f.gone {
            return;
        }
        // (one that has nothing to do is no news)
        if (f.way == Way::Out) == unsafe { IsIconic(handle(f.id)) }.as_bool() {
            self.ours.push((f.id, f.way, Instant::now()));
        }
        plainly(f.id, f.way);
    }

    /// Nothing is left half done.
    fn end(&mut self) {
        HEARS.store(0, Ordering::Relaxed);
        BUSY.store(false, Ordering::SeqCst);
        super::keys::tell_genie(false);
        self.holds = None;
        self.misses(|_| true);
        for f in std::mem::take(&mut self.flying).into_iter().filter(|f| f.trip.owes()) {
            if f.trip.gone() { plainly(f.id, Way::Out) } else { call_back(f.id) }
        }
        for (f, ..) in std::mem::take(&mut self.waiting) {
            self.plainly(f);
        }
        self.gathered.clear();
        self.leaving.clear();
        self.end_starts();
        self.report();
        self.ready = None;
        self.coming.clear();
        self.cover();
        self.pictures.iter().for_each(|p| _ = p.send(Ask::Stop));
        let takers = std::mem::take(&mut self.takers);
        until(ENDS_IN, || takers.iter().all(|t| t.is_finished()));
        for t in takers.into_iter().filter(|t| t.is_finished()) {
            let _ = t.join();
        }
        // (from what we know ourselves: the note is for when we can't do this)
        self.calm.end(&Real);
    }
}

/// Whether it became so before long.
fn until(patience: Duration, so: impl Fn() -> bool) -> bool {
    let begun = Instant::now();
    while !so() {
        if begun.elapsed() > patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// How long the screen shows one picture.
fn period() -> Duration {
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let _ = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) };
    let (n, d) = (t.rateRefresh.uiNumerator, t.rateRefresh.uiDenominator);
    if n == 0 || d == 0 { Duration::from_micros(16_667) } else { Duration::from_secs_f64(d as f64 / n as f64) }
}

// ---- places ----

fn handle(id: u64) -> HWND {
    HWND(id as *mut _)
}

fn rect(a: Area) -> Rect {
    Rect::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32)
}

fn area(r: RECT) -> Area {
    Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

fn around(a: Area, b: Area) -> Area {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Area { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
}

/// Where a window is painted that flies to this icon: with room for its shadow, but not beyond its
/// screen.
fn room(from: Area, icon: Area, shadow: i32) -> Area {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let r = RECT { left: from.x, top: from.y, right: from.x + from.w, bottom: from.y + from.h };
    let there = unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool();
    let both = around(from, icon);
    let most = if there { around(both, area(info.rcMonitor)) } else { both };
    let (x, y) = ((both.x - shadow).max(most.x), (both.y - shadow).max(most.y));
    Area { x, y, w: (both.x + both.w + shadow).min(most.x + most.w) - x, h: (both.y + both.h + shadow).min(most.y + most.h) - y }
}

/// Both parts of a picture.
fn both(a: Painted, b: Painted) -> Painted {
    if a.2 == 0 {
        return b;
    }
    if b.2 == 0 {
        return a;
    }
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    (x, y, (a.0 + a.2).max(b.0 + b.2) - x, (a.1 + a.3).max(b.1 + b.3) - y)
}

/// Where Windows puts those that are minimised: one that comes back is there a moment longer, although it
/// is not minimised any more.
fn is_parked(at: Area) -> bool {
    at.x < -30_000 && at.y < -30_000
}

/// Whether it covers all of the screen it is on.
fn fills_screen(at: Area) -> bool {
    let r = RECT { left: at.x, top: at.y, right: at.x + at.w, bottom: at.y + at.h };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let known = unsafe { GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info) }.as_bool();
    let s = area(info.rcMonitor);
    known && at.x <= s.x && at.y <= s.y && at.x + at.w >= s.x + s.w && at.y + at.h >= s.y + s.h
}

/// Whether it is minimised, or has hidden itself.
fn away(id: u64) -> bool {
    unsafe { IsIconic(handle(id)).as_bool() || !IsWindowVisible(handle(id)).as_bool() }
}

/// Whether it is on another desktop of Windows.
fn is_elsewhere(id: u64) -> bool {
    let mut cloaked = 0u32;
    let known = unsafe { DwmGetWindowAttribute(handle(id), DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4) }.is_ok();
    known && cloaked & DWM_CLOAKED_SHELL != 0
}

fn is_ours(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid == std::process::id()
}

/// Its frame, without the shadow.
fn visible(h: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) }.ok()?;
    Some(area(r))
}

/// Where a minimised window of this size was, and will be again.
fn place_of(h: HWND, size: (i32, i32), seen: Option<Area>) -> Option<Area> {
    // (this also knows of those that were put to a side of the screen)
    if let Some(a) = seen.filter(|a| (a.w - size.0).abs() <= 2 && (a.h - size.1).abs() <= 2) {
        return Some(a);
    }
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        GetWindowPlacement(h, &mut p).ok()?;
        GetMonitorInfoW(MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut info).ok().ok()?;
    }
    let maximised = p.flags.contains(WPF_RESTORETOMAXIMIZED);
    Some(place_from(area(p.rcNormalPosition), maximised, size, area(info.rcMonitor), area(info.rcWork)))
}

/// The same, from what Windows has written down: `normal` counts from the corner of the work area,
/// and has borders that can't be seen at the sides and below.
fn place_from(normal: Area, maximised: bool, (w, h): (i32, i32), screen: Area, work: Area) -> Area {
    if maximised {
        return work;
    }
    Area { x: normal.x + work.x - screen.x + (normal.w - w).max(0) / 2, y: normal.y + work.y - screen.y, w, h }
}

// ---- windows and pictures of ours ----

/// Turn something of DWM's on or off for a window.
fn set(h: HWND, what: DWMWINDOWATTRIBUTE, on: bool) -> bool {
    let on = BOOL::from(on);
    unsafe { DwmSetWindowAttribute(h, what, &on as *const _ as *const _, size_of::<BOOL>() as u32) }.is_ok()
}

/// A see-through window of ours that lets clicks through; hidden at first.
struct Pane(HWND);

impl Pane {
    /// One to paint on.
    fn sky() -> Option<Pane> {
        Pane::new(false)
    }

    /// No window at all, where one is not needed.
    fn none() -> Pane {
        Pane(HWND::default())
    }

    /// It is here, whether someone sees it or not.
    fn lie(&self, a: Area) {
        let _ = unsafe { SetWindowPos(self.0, None, a.x, a.y, a.w, a.h, SWP_NOACTIVATE | SWP_NOZORDER) };
    }

    /// Show it where it is.
    fn appear(&self) {
        let _ = unsafe { SetWindowPos(self.0, None, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW) };
    }

    /// One for live pictures: it has none of its own, which would cost time.
    fn stage() -> Option<Pane> {
        let p = Pane::new(true)?;
        unsafe { SetLayeredWindowAttributes(p.0, COLORREF(0), 255, LWA_ALPHA) }.ok()?;
        Some(p)
    }

    fn new(bare: bool) -> Option<Pane> {
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            // (Windows' part of what flies may be another one from now on)
            if m == WM_DWMCOMPOSITIONCHANGED || m == WM_DISPLAYCHANGE || m == WM_POWERBROADCAST && w.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                say(ANEW);
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let class = w!("creative-island genie");
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let ex = if bare { ex | WS_EX_NOREDIRECTIONBITMAP } else { ex };
        let h = unsafe {
            // (the second time it is there already)
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() });
            CreateWindowExW(ex, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, None, None)
        }.ok()?;
        set(h, DWMWA_TRANSITIONS_FORCEDISABLED, true);
        // (it may cover the whole screen, which Windows would take for a full-screen program)
        let _ = unsafe { SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as *mut _))) };
        Some(Pane(h))
    }

    /// Directly behind these windows of ours (none: before all others); at another place, too.
    fn show(&self, behind: &[u64], at: Option<Area>) {
        let (a, how) = (at.unwrap_or_default(), if at.is_some() { SWP_NOACTIVATE } else { SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE });
        let _ = unsafe { SetWindowPos(self.0, Some(lowest(behind).unwrap_or(HWND_TOPMOST)), a.x, a.y, a.w, a.h, how | SWP_SHOWWINDOW) };
    }

    fn hide(&self) {
        let _ = unsafe { SetWindowPos(self.0, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_HIDEWINDOW) };
    }

    /// Shown, but nobody sees it.
    fn cloak(&self, on: bool) {
        set(self.0, DWMWA_CLOAK, on);
    }

    /// It gets this place, and the canvas from its corner on. `part`: only that is new.
    fn picture(&self, c: &Canvas, at: Area, part: Option<Painted>) {
        let (place, size, from) = (POINT { x: at.x, y: at.y }, SIZE { cx: at.w, cy: at.h }, POINT::default());
        let part = part.map(|p| RECT { left: p.0 as i32, top: p.1 as i32, right: (p.0 + p.2) as i32, bottom: (p.1 + p.3) as i32 });
        self.update(1.0, &UPDATELAYEREDWINDOWINFO {
            pptDst: &place,
            psize: &size,
            hdcSrc: c.dc,
            pptSrc: &from,
            prcDirty: part.as_ref().map_or(std::ptr::null(), |p| p),
            ..Default::default()
        });
    }

    /// Show only so much of its picture, 0 to 1.
    fn fade(&self, seen: f32) {
        self.update(seen, &UPDATELAYEREDWINDOWINFO::default());
    }

    fn update(&self, seen: f32, how: &UPDATELAYEREDWINDOWINFO) {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (seen * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = unsafe { UpdateLayeredWindowIndirect(self.0, &UPDATELAYEREDWINDOWINFO { cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, pblend: &blend, dwFlags: ULW_ALPHA, ..*how }) };
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        if self.0.is_invalid() {
            return;
        }
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// All screens together.
fn all_screens() -> Area {
    let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| unsafe { GetSystemMetrics(m) });
    Area { x, y, w, h }
}

/// Whether it is of one of these kinds.
fn is_called(h: HWND, names: &[&str]) -> bool {
    let mut name = [0u16; 32];
    // SAFETY: that is how long it is.
    let n = unsafe { GetClassNameW(h, &mut name) };
    names.contains(&String::from_utf16_lossy(&name[..n.max(0) as usize]).as_str())
}

fn is_on_top(id: u64) -> bool {
    unsafe { GetWindowLongW(handle(id), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

/// Something see-through that a live picture shows as a solid sheet: what lies over the screen while that is
/// recorded, for example. (A grey one for a window that was never given anything to show, its whole content for
/// one that is made invisible, a black one for one that is not to be recorded.)
fn is_ghost(h: HWND, at: Area) -> bool {
    let has = |what: WINDOW_EX_STYLE| unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 } & what.0 != 0;
    let (mut hidden, mut alpha, mut how) = (0, 255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    let over = has(WS_EX_TOPMOST);
    if over && unsafe { GetWindowDisplayAffinity(h, &mut hidden) }.is_ok() && hidden != 0 {
        return true;
    }
    if !has(WS_EX_LAYERED) {
        return false;
    }
    if unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), Some(&mut how)) }.is_ok() {
        return how.contains(LWA_ALPHA) && alpha == 0;
    }
    // (or it paints itself, dot by dot: small ones do, like a menu with a shadow)
    has(WS_EX_TRANSPARENT) || over && at.w >= 1000 && at.h >= 600
}

/// All that is to be seen besides `not`, and is not before the veil anyway: the lowest first.
fn behind(not: &[u64], over: &[u64]) -> Vec<(HWND, Area)> {
    let mut all = Vec::new();
    let mut h = unsafe { GetTopWindow(None) }.ok();
    for _ in 0..2000 {
        let Some(at) = h.filter(|h| !h.is_invalid()) else { break };
        let id = at.0 as u64;
        let (mut cloaked, mut name) = (0u32, [0u16; 32]);
        // SAFETY: both have room for what is asked for.
        let n = unsafe {
            let _ = DwmGetWindowAttribute(at, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            GetClassNameW(at, &mut name)
        };
        let called = String::from_utf16_lossy(&name[..n.max(0) as usize]);
        // (that is gone when it matters)
        let ours = called == "creative-island genie" || SWITCHER.contains(&called.as_str());
        if !away(id) && cloaked == 0 && !ours && !not.contains(&id) && !over.contains(&id) {
            // (some have a tiny one for themselves, with nothing on it)
            all.extend(visible(at).filter(|a| (a.w > 32 || a.h > 32) && !is_parked(*a) && !is_ghost(at, *a)).map(|a| (at, a)));
        }
        h = unsafe { GetWindow(at, GW_HWNDNEXT) }.ok();
    }
    all.reverse();
    all
}

/// The one of these windows that all others of them are before.
fn lowest(of: &[u64]) -> Option<HWND> {
    in_order(of).pop()
}

/// These windows, the one before all others first.
fn in_order(of: &[u64]) -> Vec<HWND> {
    let mut all = Vec::new();
    let mut h = unsafe { GetTopWindow(None) }.ok();
    // (the limit is for windows coming and going meanwhile)
    for _ in 0..2000 {
        let Some(at) = h.filter(|h| !h.is_invalid()) else { break };
        if of.contains(&(at.0 as u64)) {
            all.push(at);
        }
        h = unsafe { GetWindow(at, GW_HWNDNEXT) }.ok();
    }
    all
}

/// A copied picture is solid, and black where the window's round corners let something through.
fn cut_corners(pm: &mut PixmapMut, round: u32) {
    let (w, h) = (pm.width(), pm.height());
    let (all, _) = pm.data_mut().as_chunks_mut::<4>();
    all.iter_mut().for_each(|p| p[3] = 255);
    if w < round * 2 || h < round * 2 {
        return;
    }
    for (right, below) in [(false, false), (true, false), (false, true), (true, true)] {
        let at = |x: u32, y: u32| ((if below { h - 1 - y } else { y }) * w + if right { w - 1 - x } else { x }) as usize;
        if all[at(0, 0)][..3] != [0; 3] {
            continue;
        }
        for (x, y) in (0..round).flat_map(|y| (0..round).map(move |x| (x, y))) {
            let from = |v: u32| round as f32 - v as f32 - 0.5;
            let cover = (round as f32 + 0.5 - from(x).hypot(from(y))).clamp(0.0, 1.0);
            let p = &mut all[at(x, y)];
            p[3] = (cover * 255.0) as u8;
            *p = p.map(|c| c.min(p[3]));
        }
    }
}

/// A picture of ours that Windows can show and paint on. Empty at first.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    size: (u32, u32),
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Canvas> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            Some(Canvas { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits as *mut u8, size: (w as u32, h as u32) })
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the bitmap has four bytes for each pixel, and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.size.0 as usize * self.size.1 as usize * 4) }
    }

    fn picture(&self) -> Option<PixmapRef<'_>> {
        // SAFETY: as above.
        let bytes = unsafe { std::slice::from_raw_parts(self.bits, self.size.0 as usize * self.size.1 as usize * 4) };
        PixmapRef::from_bytes(bytes, self.size.0, self.size.1)
    }

    fn pixels(&mut self) -> Option<PixmapMut<'_>> {
        let (w, h) = self.size;
        PixmapMut::from_bytes(self.bytes(), w, h)
    }

    fn clear(&mut self, (x, y, w, h): Painted) {
        let line = self.size.0 as usize * 4;
        for row in self.bytes().chunks_exact_mut(line).skip(y as usize).take(h as usize) {
            row[x as usize * 4..][..w as usize * 4].fill(0);
        }
    }
}

// SAFETY: a memory DC and its bitmap may be used by any thread, by one at a time.
unsafe impl Send for Canvas {}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A live picture of a window on one of ours; gone when it is dropped.
struct Thumbnail(isize);

impl Thumbnail {
    fn new(on: HWND, of: HWND) -> Option<Thumbnail> {
        unsafe { DwmRegisterThumbnail(on, of) }.ok().map(Thumbnail)
    }

    fn size(&self) -> Option<(i32, i32)> {
        unsafe { DwmQueryThumbnailSourceSize(self.0) }.ok().map(|s| (s.cx, s.cy))
    }

    fn fill(&self, w: i32, h: i32) {
        self.place(Area { x: 0, y: 0, w, h });
    }

    fn place(&self, a: Area) {
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: RECT { left: a.x, top: a.y, right: a.x + a.w, bottom: a.y + a.h },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.0, &how) };
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

#[path = "behind_windows.rs"]
pub mod under;

#[cfg(test)]
#[path = "genie_windows_tests.rs"]
mod tests;
