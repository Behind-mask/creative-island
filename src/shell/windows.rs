//! Windows: the windows a task bar would show, and the programs they belong to.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use windows::core::{w, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    TerminateProcess, PROCESS_TERMINATE,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, IShellItem, SHCreateItemFromParsingName, SHGetKnownFolderPath, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetWindowPlacement, SetWindowPos, KillTimer, PeekMessageW, PostMessageW, PostThreadMessageW, SetForegroundWindow, SetTimer, ShowWindowAsync,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GW_OWNER, MSG, OBJID_WINDOW, PM_NOREMOVE,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_CLOSE, WM_QUIT, WM_TIMER, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use super::{in_order, Area, Art, Do, Program, State, Win, ICON};

/// Many events come at once: look when they have been coming for so long (ms); a window that is
/// moved or resized sends them all the time.
const SETTLE: u32 = 60;
const MOVES: u32 = 250;

/// The thread that waits for events; 0: not yet, 1: it is not to begin.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicU32>);

impl Stop {
    pub fn now(&self) {
        let thread = self.0.swap(1, Ordering::SeqCst);
        if thread > 1 {
            let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }
}

thread_local! {
    /// Something has happened; the timer for the next look runs, and how long at most.
    static NEWS: Cell<Option<u32>> = const { Cell::new(None) };
}

unsafe extern "system" fn heard(_: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    // (the pointer, the caret and parts of windows are of no interest)
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    // things move all the time: only where the window in use goes
    if event == EVENT_OBJECT_LOCATIONCHANGE && h != unsafe { GetForegroundWindow() } {
        return;
    }
    let wait = if event == EVENT_OBJECT_LOCATIONCHANGE { MOVES } else { SETTLE };
    if NEWS.get().is_none_or(|w| wait < w) {
        NEWS.set(Some(wait));
        unsafe { SetTimer(None, 0, wait, None) };
    }
}

struct Hooks(Vec<HWINEVENTHOOK>);

impl Hooks {
    fn new() -> Hooks {
        let on = |from: u32, to: u32| unsafe { SetWinEventHook(from, to, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT) };
        Hooks(vec![
            on(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            on(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            on(EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
            on(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE),
            on(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            on(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ])
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for h in self.0.iter().filter(|h| !h.is_invalid()) {
            let _ = unsafe { UnhookWinEvent(*h) };
        }
    }
}

pub fn watch(stop: &Stop, tell: &mut dyn FnMut(State) -> bool) {
    let mut m = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // (from now on it can be sent messages)
        if stop.0.compare_exchange(0, GetCurrentThreadId(), Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
    }
    let _hooks = Hooks::new();
    let mut known = Known::default();
    if !tell(known.look()) {
        return;
    }
    // (the hooks are called while it waits here)
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        if m.message == WM_TIMER && m.hwnd.is_invalid() {
            let _ = unsafe { KillTimer(None, m.wParam.0) };
            NEWS.set(None);
            if !tell(known.look()) {
                return;
            }
        } else {
            unsafe { DispatchMessageW(&m) };
        }
    }
}

pub fn look_once() -> State {
    Known::default().look()
}

/// What was found out about programs already.
#[derive(Default)]
struct Known {
    programs: HashMap<String, Program>,
    order: Vec<String>,
    /// Which program a window belongs to.
    keys: HashMap<u64, String>,
}

impl Known {
    fn look(&mut self) -> State {
        let mut windows = Vec::new();
        for h in in_order_of_height() {
            let id = h.0 as u64;
            if !self.keys.contains_key(&id) {
                let Some(k) = key(h) else { continue };
                self.keys.insert(id, k);
            }
            let program = self.keys[&id].clone();
            windows.push(Win { id, program, minimised: unsafe { IsIconic(h) }.as_bool(), full: unsafe { IsZoomed(h) }.as_bool(), area: area(h).unwrap_or_default() });
        }
        // (the system gives a number again some day)
        self.keys.retain(|id, _| windows.iter().any(|w| w.id == *id));
        self.order = in_order(&self.order, &windows);
        let programs = self.order.iter().map(|k| self.programs.entry(k.clone()).or_insert_with(|| describe(k)).clone()).collect();
        let front = unsafe { GetForegroundWindow() }.0 as u64;
        State { programs, front: windows.iter().any(|w| w.id == front).then_some(front), windows }
    }
}

/// The windows the task bar would show, the topmost first.
fn in_order_of_height() -> Vec<HWND> {
    unsafe extern "system" fn one(h: HWND, all: LPARAM) -> BOOL {
        // SAFETY: `all` is the list below, which outlives the call.
        unsafe { &mut *(all.0 as *mut Vec<HWND>) }.push(h);
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|h| in_task_bar(*h));
    all
}

/// Whether the task bar would show it.
fn in_task_bar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if style & WS_EX_APPWINDOW.0 == 0 && (owned || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0) {
            return false;
        }
        // ours is on the screen anyway
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        // on another desktop, or a program from the Store that sleeps
        let mut hidden = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as *mut c_void, 4);
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        hidden == 0 && String::from_utf16_lossy(&name[..n]) != "Progman"
    }
}

/// Its frame, without the shadow.
fn area(h: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, size_of::<RECT>() as u32) }.ok()?;
    Some(Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

/// "id:" and the name the shell knows the program by, or "file:" and where it is.
fn key(h: HWND) -> Option<String> {
    if let Some(id) = own_id(h).filter(known) {
        return Some(format!("id:{id}"));
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    key_of(pid)
}

fn known(id: &String) -> bool {
    !id.is_empty() && item(&crate::apps::shell_name(id)).is_some()
}

/// The same for a running program.
fn key_of(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 512];
        let mut n = name.len() as u32;
        let id = (GetApplicationUserModelId(p, &mut n, Some(PWSTR(name.as_mut_ptr()))).0 == 0)
            .then(|| String::from_utf16_lossy(&name[..(n as usize).saturating_sub(1)]));
        let file = file_of(p);
        let _ = CloseHandle(p);
        id.filter(known).map(|i| format!("id:{i}")).or(file.map(|f| format!("file:{f}")))
    }
}

fn file_of(p: HANDLE) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut n = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n) }.ok()?;
    Some(String::from_utf16_lossy(&path[..n as usize]))
}

/// Programs that run with an icon beside the clock, but without a window: not those of `open`.
/// Windows writes down who ever had such an icon; of these, the ones that run now.
pub fn background(open: &[String]) -> Vec<Program> {
    let had: HashSet<String> = had_an_icon().into_iter().map(|f| f.to_lowercase()).collect();
    let short = |f: &str| f.rsplit('\\').next().unwrap_or_default().to_string();
    let names: HashSet<String> = had.iter().map(|f| short(f)).collect();
    let system = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
    let file = |pid: u32| unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let f = file_of(p);
        let _ = CloseHandle(p);
        Some(f?.to_lowercase())
    };
    // (a program may have one name for its windows and another one for itself)
    let shown: HashSet<String> = in_order_of_height().into_iter().filter_map(|h| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        file(pid)
    }).collect();
    let mut found: Vec<Program> = Vec::new();
    for pid in running(&names) {
        let Some(file) = file(pid) else { continue };
        if !had.contains(&file) || shown.contains(&file) || file.starts_with(&system) || short(&file) == "creative-island.exe" {
            continue;
        }
        if let Some(k) = key_of(pid).filter(|k| !open.contains(k) && !found.iter().any(|p| p.key == *k)) {
            found.push(describe(&k));
        }
    }
    found.sort_by_key(|p| p.name.to_lowercase());
    found
}

/// The numbers of the running programs with one of these file names.
fn running(names: &HashSet<String>) -> Vec<u32> {
    let mut all = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if e.th32ProcessID != std::process::id() && names.contains(&String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()) {
                all.push(e.th32ProcessID);
            }
            more = Process32NextW(list, &mut e).is_ok();
        }
        let _ = CloseHandle(list);
    }
    all
}

fn had_an_icon() -> Vec<String> {
    let mut all = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\NotifyIconSettings"), None, KEY_READ, &mut key).is_err() {
            return all; // Windows 10 has no such list
        }
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let mut file = [0u16; 1024];
            let mut bytes = size_of_val(&file) as u32;
            // (the name ends in a zero, as the call gives it)
            let got = RegGetValueW(key, PCWSTR(name.as_ptr()), w!("ExecutablePath"), RRF_RT_REG_SZ, None, Some(file.as_mut_ptr() as *mut c_void), Some(&mut bytes));
            if got.is_ok() {
                all.push(in_full(&String::from_utf16_lossy(&file[..(bytes as usize / 2).saturating_sub(1)])));
            }
        }
        let _ = RegCloseKey(key);
    }
    all
}

/// Some begin with the number of a folder Windows knows, instead of its place.
pub(crate) fn in_full(file: &str) -> String {
    let place = || {
        let (id, rest) = file.strip_prefix('{')?.split_once('}')?;
        let id = GUID::try_from(id).ok()?;
        unsafe {
            let dir = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
            let text = dir.to_string().ok();
            CoTaskMemFree(Some(dir.0 as *const c_void));
            Some(text? + rest)
        }
    };
    place().unwrap_or_else(|| file.to_string())
}

pub fn open(key: &str) {
    match key.split_once(':') {
        Some(("id", id)) => crate::apps::open_id(id),
        Some((_, file)) => crate::sys::open_file(std::path::Path::new(file)),
        None => {}
    }
}

/// On a thread of its own, which Windows wants to be told of (`SEE_MASK_NOASYNC`: it ends right after that).
pub fn open_aside(key: &str) {
    let what = match key.split_once(':') {
        Some(("id", id)) => crate::apps::shell_name(id),
        Some((_, file)) => file.to_string(),
        None => return,
    };
    let start = move || unsafe {
        let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let file = HSTRING::from(what);
        let mut how = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, lpVerb: w!("open"), lpFile: PCWSTR(file.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default()
        };
        // (it says itself what is wrong)
        let _ = ShellExecuteExW(&mut how);
        if begun {
            CoUninitialize();
        }
    };
    if std::thread::Builder::new().name("open".into()).spawn(start).is_err() {
        open(key);
    }
}

/// The name a window gives itself for the task bar.
fn own_id(h: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        (!v.is_empty()).then(|| v.to_string())
    }
}

/// The names that the windows of this program file give themselves for the task bar.
pub(crate) fn own_ids(file: &str) -> Vec<String> {
    let mut all = Vec::new();
    for h in in_order_of_height() {
        let Some(id) = own_id(h).filter(|i| !i.is_empty() && !all.contains(i)) else { continue };
        let mut pid = 0;
        let its = unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().and_then(|p| {
                let f = file_of(p);
                let _ = CloseHandle(p);
                f
            })
        };
        if its.is_some_and(|f| f.eq_ignore_ascii_case(file)) {
            all.push(id);
        }
    }
    all
}

pub(crate) fn item(name: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) }.ok()
}

/// All programs of the Start menu. One is known by its file, as its windows are, unless it is a
/// packaged one or something special that a program is started for.
pub fn installed() -> Vec<Program> {
    crate::jumps::installed().into_iter().map(|(key, name)| Program { key, name, icon: None }).collect()
}

pub fn icon(key: &str) -> Option<Arc<Art>> {
    describe(key).icon
}

pub fn describe(key: &str) -> Program {
    let (from_shell, place) = match key.split_once(':') {
        Some(("id", id)) => (true, crate::apps::shell_name(id)),
        Some((_, file)) => (false, file.to_string()),
        None => (false, String::new()),
    };
    let item = item(&place);
    let shown = || {
        let name = unsafe { item.as_ref()?.GetDisplayName(SIGDN_NORMALDISPLAY).ok()? };
        let s = unsafe { name.to_string() }.ok();
        unsafe { CoTaskMemFree(Some(name.0 as *const c_void)) };
        s
    };
    let stem = || std::path::Path::new(&place).file_stem().map(|n| n.to_string_lossy().into_owned());
    let name = if from_shell { shown() } else { description(&place).or_else(stem) };
    let icon = item.as_ref().and_then(|i| crate::notify::icon_of(i, ICON as i32)).and_then(Art::new).map(Arc::new);
    Program { key: key.into(), name: name.unwrap_or_else(|| stem().unwrap_or_default()), icon }
}

/// What a program file calls itself.
fn description(file: &str) -> Option<String> {
    let name = HSTRING::from(file);
    unsafe {
        let n = GetFileVersionInfoSizeW(&name, None);
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        GetFileVersionInfoW(&name, None, n, data.as_mut_ptr() as *mut c_void).ok()?;
        let ask = |what: &str| -> Option<(*const c_void, u32)> {
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            let what = HSTRING::from(what);
            (VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(what.as_ptr()), &mut at, &mut len).as_bool() && len > 0).then_some((at as *const c_void, len))
        };
        let (langs, bytes) = ask(r"\VarFileInfo\Translation")?;
        if bytes < 4 {
            return None;
        }
        // SAFETY: `langs` points into `data`, at `bytes` bytes of pairs of numbers.
        let (lang, page) = (std::ptr::read_unaligned(langs as *const u16), std::ptr::read_unaligned((langs as *const u16).add(1)));
        let (text, len) = ask(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription"))?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text as *const u16, len as usize));
        Some(text.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
    }
}

/// (as the system knows it: the other program is not asked)
pub fn title(id: u64) -> String {
    let mut text = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(id as *mut _), &mut text) }.max(0) as usize;
    String::from_utf16_lossy(&text[..n])
}

pub fn whose(id: u64) -> Option<String> {
    let h = HWND(id as *mut _);
    unsafe { IsWindow(Some(h)) }.as_bool().then(|| key(h))?
}

/// Window placements are told from the corner of the main screen's free part.
fn corner() -> (i32, i32) {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let there = unsafe { GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut m) }.as_bool();
    if there { (m.rcWork.left - m.rcMonitor.left, m.rcWork.top - m.rcMonitor.top) } else { (0, 0) }
}

/// Where it is when it is not maximised.
fn placement(h: HWND) -> Option<(WINDOWPLACEMENT, Area)> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut p) }.ok()?;
    let (r, (x, y)) = (p.rcNormalPosition, corner());
    Some((p, Area { x: r.left + x, y: r.top + y, w: r.right - r.left, h: r.bottom - r.top }))
}

fn set_placement(h: HWND, mut p: WINDOWPLACEMENT, a: Area, full: bool) {
    let (x, y) = corner();
    p.rcNormalPosition = RECT { left: a.x - x, top: a.y - y, right: a.x - x + a.w, bottom: a.y - y + a.h };
    p.showCmd = (if full { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE }).0 as u32;
    p.flags = WPF_ASYNCWINDOWPLACEMENT;
    let _ = unsafe { SetWindowPlacement(h, &p) };
}

/// With its frame, but without the shadow, as `area` tells it; `size`: that, too.
fn put(h: HWND, to: Area, size: bool) {
    let mut r = RECT::default();
    let (Some(now), true) = (area(h), unsafe { GetWindowRect(h, &mut r) }.is_ok()) else { return };
    let (wide, high) = (r.right - r.left + to.w - now.w, r.bottom - r.top + to.h - now.h);
    let how = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS | if size { Default::default() } else { SWP_NOSIZE };
    let _ = unsafe { SetWindowPos(h, None, to.x + r.left - now.x, to.y + r.top - now.y, wide, high, how) };
}

pub fn put_out(id: u64, to: Area, full: bool) -> Option<Area> {
    let h = HWND(id as *mut _);
    if !full {
        put(h, to, false);
        return None;
    }
    let (p, small) = placement(h)?;
    set_placement(h, p, Area { x: to.x, y: to.y, ..small }, false);
    Some(small)
}

pub fn put_in(id: u64, to: Area, full: bool, small: Option<Area>) {
    let h = HWND(id as *mut _);
    match placement(h).filter(|_| full) {
        Some((p, _)) => set_placement(h, p, small.unwrap_or(to), true),
        None => put(h, to, true),
    }
}

/// The process that made this window. For an app of the Store that is not the one of its frame.
fn process(h: HWND) -> Option<u32> {
    let of = |h: HWND| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        (pid != 0).then_some(pid)
    };
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    if String::from_utf16_lossy(&class[..n]) != "ApplicationFrameWindow" {
        return of(h);
    }
    of(unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) }.ok()?)
}

pub fn kill(ids: &[u64]) -> Result<(), String> {
    let mut wrong = None;
    let mut all: Vec<u32> = Vec::new();
    for id in ids {
        let h = HWND(*id as *mut _);
        match process(h).filter(|p| *p != std::process::id()) {
            Some(p) if !all.contains(&p) => all.push(p),
            Some(_) => {}
            None => act(Do::Close(*id)),
        }
    }
    for pid in all {
        // SAFETY: the handle is closed again. (Not 0: then Windows starts its own shell anew, if it was that.)
        let done = unsafe {
            OpenProcess(PROCESS_TERMINATE, false, pid).and_then(|p| {
                let r = TerminateProcess(p, 1);
                let _ = CloseHandle(p);
                r
            })
        };
        if let Err(e) = done {
            wrong = Some(e.message().to_string());
        }
    }
    wrong.map_or(Ok(()), Err)
}

pub fn act(d: Do) {
    unsafe {
        match d {
            Do::Show(id) => {
                let h = HWND(id as *mut _);
                if IsIconic(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            Do::Minimise(id) => {
                let _ = ShowWindowAsync(HWND(id as *mut _), SW_MINIMIZE);
            }
            Do::Close(id) => {
                let _ = PostMessageW(Some(HWND(id as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn folders_with_a_number() {
    assert!(in_full(r"{6D809377-6AF0-444B-8957-A3773F02200E}\x\y.exe").to_lowercase().ends_with(r"program files\x\y.exe"));
    assert_eq!(in_full(r"C:\a\b.exe"), r"C:\a\b.exe");
    assert_eq!(in_full(r"{nothing}\b.exe"), r"{nothing}\b.exe");
}
