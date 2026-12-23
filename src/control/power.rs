//! Locking the screen and going to sleep.
//!   Windows: LockWorkStation; SetSuspendState, or the screen off where that is how it sleeps
//!   Linux:   xdg-screensaver or logind; logind

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Power::{GetPwrCapabilities, SetSuspendState, SYSTEM_POWER_CAPABILITIES};
    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG, WM_SYSCOMMAND,
    };

    fn capabilities() -> Option<SYSTEM_POWER_CAPABILITIES> {
        let mut c = SYSTEM_POWER_CAPABILITIES::default();
        (unsafe { GetPwrCapabilities(&mut c) } != 0).then_some(c)
    }

    /// Newer computers sleep whenever their screen is off ("Modern Standby") and know no other way.
    fn modern(c: &SYSTEM_POWER_CAPABILITIES) -> bool {
        c.AoAc != 0
    }

    pub fn can_sleep() -> bool {
        capabilities().is_some_and(|c| modern(&c) || c.SystemS1 != 0 || c.SystemS2 != 0 || c.SystemS3 != 0)
    }

    pub fn lock() -> Result<(), String> {
        unsafe { LockWorkStation() }.map_err(|e| e.message().to_string())
    }

    pub fn sleep() -> Result<(), String> {
        if capabilities().is_some_and(|c| modern(&c)) {
            const OFF: isize = 2;
            // the hand is still on the mouse: its smallest movement would turn the screen on again
            std::thread::sleep(std::time::Duration::from_millis(900));
            unsafe {
                SendMessageTimeoutW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(OFF), SMTO_ABORTIFHUNG, 200, None);
            }
            return Ok(());
        }
        // not: hibernate, by force, without waking up for timers
        if unsafe { SetSuspendState(0, 0, 0) } != 0 { Ok(()) } else { Err(windows::core::Error::from_thread().message().to_string()) }
    }
}

#[cfg(unix)]
mod imp {
    use zbus::blocking::{Connection, Proxy};

    pub const LOGIND: &str = "org.freedesktop.login1";

    fn manager(c: &Connection) -> zbus::Result<Proxy<'static>> {
        Proxy::new(c, LOGIND, "/org/freedesktop/login1", "org.freedesktop.login1.Manager")
    }

    pub fn can_sleep() -> bool {
        let ask = || -> zbus::Result<String> { manager(&Connection::system()?)?.call("CanSuspend", &()) };
        ask().is_ok_and(|a| a == "yes")
    }

    pub fn lock() -> Result<(), String> {
        if crate::sys::quiet("xdg-screensaver").arg("lock").status().is_ok_and(|s| s.success()) {
            return Ok(());
        }
        let go = || -> zbus::Result<()> {
            Proxy::new(&Connection::system()?, LOGIND, "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session")?.call("Lock", &())
        };
        go().map_err(|e| e.to_string())
    }

    pub fn sleep() -> Result<(), String> {
        let go = || -> zbus::Result<()> { manager(&Connection::system()?)?.call("Suspend", &(false,)) };
        go().map_err(|e| e.to_string())
    }
}

pub use imp::{can_sleep, lock, sleep};
