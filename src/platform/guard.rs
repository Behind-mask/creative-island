//! Windows: a second, sleeping copy of the app. When the first one has ended without tidying up
//! (it crashed or was killed), it gives back what was hidden: the task bar, the system's
//! notification popup and its popup for the volume, and its animation of windows.

use std::process::Child;
use std::sync::Mutex;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};

/// What it is started with; the number of the first copy follows.
pub const ARGUMENT: &str = "--guard";

static COPY: Mutex<Option<Child>> = Mutex::new(None);

/// Call it before something of the system is hidden: without a guard, better leave that.
pub fn ensure() -> Result<(), String> {
    let mut copy = COPY.lock().map_err(|e| e.to_string())?;
    if copy.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = crate::sys::quiet(&exe.to_string_lossy()).args([ARGUMENT, &std::process::id().to_string()]).spawn();
    *copy = Some(new.map_err(|e| e.to_string())?);
    Ok(())
}

/// False: there is no task bar just now that could come back.
pub fn give_everything_back() -> bool {
    super::maker_popup::give_back();
    super::replace_level_popup(false);
    super::toast::replace(false);
    super::taskbar::restore()
}

/// The app ends as it should.
pub fn end() {
    super::genie::end();
    super::maker_popup::give_back();
    super::replace_level_popup(false);
    super::toast::replace(false);
    super::taskbar::end();
    // (in a crash another thread may hold it; then the guard finds nothing left to do)
    if let Some(mut c) = COPY.try_lock().ok().and_then(|mut c| c.take()) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// The second copy: sleep until the first one has ended, however that was.
pub fn run(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
            let _ = CloseHandle(p);
        }
    }
    // (only once: a new copy of the app may be there soon, with a note of its own)
    super::genie::restore();
    // (the Explorer may be starting anew as well: give it some time)
    for _ in 0..120 {
        if give_everything_back() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
