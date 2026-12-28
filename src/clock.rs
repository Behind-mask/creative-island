//! The time of day as this computer shows it: "22:39" or "10:39 PM". What is saved, sent or compared is
//! not from here: that is always `days::hm`.

/// A piece of the pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bit {
    /// From 0 to 23, or from 1 to 12; with a zero before a single figure.
    Hour { twelve: bool, two: bool },
    Minute,
    Half,
    Sign(char),
}

/// How a time is written.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    bits: Vec<Bit>,
    /// What stands for the two halves of the day.
    halves: [String; 2],
}

impl Form {
    /// From a pattern as Windows has it for its short time: "HH:mm", "h:mm tt". None: there is no time in it.
    pub fn from_pattern(pattern: &str, am: &str, pm: &str) -> Option<Form> {
        let mut bits = Vec::new();
        let mut all = pattern.chars().peekable();
        while let Some(c) = all.next() {
            // (within quotes it is only text)
            if c == '\'' {
                bits.extend(all.by_ref().take_while(|c| *c != '\'').map(Bit::Sign));
                continue;
            }
            let mut two = false;
            while "hHmst".contains(c) && all.next_if_eq(&c).is_some() {
                two = true;
            }
            bits.push(match c {
                'h' | 'H' => Bit::Hour { twelve: c == 'h', two },
                'm' => Bit::Minute,
                't' => Bit::Half,
                // (no seconds here: nor what stands before them)
                's' => {
                    while matches!(bits.last(), Some(Bit::Sign(_))) {
                        bits.pop();
                    }
                    continue;
                }
                // (a thin space is not in every font)
                c => Bit::Sign(if c.is_whitespace() { ' ' } else { c }),
            });
        }
        let has = |f: fn(&Bit) -> bool| bits.iter().any(f);
        (has(|b| matches!(b, Bit::Hour { .. })) && has(|b| *b == Bit::Minute)).then(|| Form { bits, halves: [am.trim().into(), pm.trim().into()] })
    }

    pub fn write(&self, minutes: u32) -> String {
        let (h, m) = (minutes / 60 % 24, minutes % 60);
        let mut s = String::new();
        for b in &self.bits {
            match *b {
                Bit::Hour { twelve, two } => {
                    let h = if twelve { (h + 11) % 12 + 1 } else { h };
                    s += &if two { format!("{h:02}") } else { h.to_string() };
                }
                Bit::Minute => s += &format!("{m:02}"),
                Bit::Half => s += &self.halves[(h >= 12) as usize],
                Bit::Sign(c) => s.push(c),
            }
        }
        s.trim().into()
    }
}

impl Form {
    /// The hour alone, and the minute with the half of the day: for where they are set one by one.
    fn apart(&self, minutes: u32) -> (String, String) {
        let hour = self.bits.iter().find_map(|b| match b {
            Bit::Hour { .. } => Some(Form { bits: vec![*b], halves: Default::default() }.write(minutes)),
            _ => None,
        });
        let half = if self.bits.contains(&Bit::Half) { self.halves[(minutes / 60 % 24 >= 12) as usize].as_str() } else { "" };
        (hour.unwrap_or_default(), format!("{:02} {half}", minutes % 60).trim_end().into())
    }
}

impl Default for Form {
    fn default() -> Form {
        Form { bits: vec![Bit::Hour { twelve: false, two: true }, Bit::Sign(':'), Bit::Minute], halves: Default::default() }
    }
}

/// Minutes after midnight, as they are to be shown.
pub fn show(minutes: u32) -> String {
    now::with(|f| f.write(minutes))
}

/// "10" and "39 PM".
pub fn apart(minutes: u32) -> (String, String) {
    now::with(|f| f.apart(minutes))
}

/// Something that is different when times are written another way: for what is drawn once and kept.
pub fn mark() -> String {
    show(13 * 60 + 5)
}

/// Ask the system how it writes them. Returns whether that is another way now.
pub fn look() -> bool {
    use_form(system::form().unwrap_or_default())
}

pub fn use_form(new: Form) -> bool {
    now::set(new)
}

/// "10:39 PM" cut into the number and the words beside it, for where the number is very large. None: there
/// is only a number, or the words stand before it.
pub fn parts(s: &str) -> Option<(&str, &str)> {
    let end = s.rfind(|c: char| c.is_ascii_digit())? + 1;
    let (number, half) = (&s[..end], s[end..].trim());
    (!half.is_empty() && number.starts_with(|c: char| c.is_ascii_digit())).then_some((number, half))
}

#[cfg(windows)]
mod system {
    use windows::core::PCWSTR;
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_S1159, LOCALE_S2359, LOCALE_SSHORTTIME};

    /// (the taskbar goes by the short time. The other two, `iTime` and the long one, may say something else)
    pub fn form() -> Option<super::Form> {
        let get = |what: u32| {
            let mut s = [0u16; 81];
            // (no name: as the user has set it)
            let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut s)) };
            (n > 0).then(|| String::from_utf16_lossy(&s[..n as usize - 1]))
        };
        super::Form::from_pattern(&get(LOCALE_SSHORTTIME)?, &get(LOCALE_S1159).unwrap_or_default(), &get(LOCALE_S2359).unwrap_or_default())
    }
}

#[cfg(unix)]
mod system {
    use std::ffi::CStr;
    use std::process::{Command, Stdio};

    /// GNOME has a switch for it; elsewhere it is as in the country.
    pub fn form() -> Option<super::Form> {
        let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_lowercase().contains("gnome"));
        let set = gnome.then(|| Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "clock-format"]).stderr(Stdio::null()).output().ok()).flatten();
        let set = set.map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string());
        let (format, am, pm) = locale().unwrap_or_default();
        let twelve = match set.as_deref() {
            Some("12h") => true,
            Some("24h") => false,
            _ => ["%r", "%I", "%l", "%p"].iter().any(|p| format.contains(p)),
        };
        if !twelve {
            return None;
        }
        // (where the country has no words for the halves)
        let or = |s: String, usual: &str| if s.is_empty() { usual.into() } else { s };
        super::Form::from_pattern("h:mm tt", &or(am, "AM"), &or(pm, "PM"))
    }

    /// Its pattern for the time, and its words for the halves of the day.
    fn locale() -> Option<(String, String, String)> {
        // SAFETY: the locale is made here, only used while it is there, and what it hands out is copied.
        unsafe {
            let l = libc::newlocale(libc::LC_TIME_MASK | libc::LC_CTYPE_MASK, c"".as_ptr(), std::ptr::null_mut());
            if l.is_null() {
                return None;
            }
            let get = |what| CStr::from_ptr(libc::nl_langinfo_l(what, l)).to_string_lossy().into_owned();
            let all = (get(libc::T_FMT), get(libc::AM_STR), get(libc::PM_STR));
            libc::freelocale(l);
            Some(all)
        }
    }
}

// Threads of the app share it; tests run side by side and must not.
#[cfg(not(test))]
mod now {
    use std::sync::{PoisonError, RwLock};

    use super::Form;

    static NOW: RwLock<Option<Form>> = RwLock::new(None);

    pub fn with<R>(f: impl FnOnce(&Form) -> R) -> R {
        let now = NOW.read().unwrap_or_else(PoisonError::into_inner);
        match &*now {
            Some(form) => f(form),
            None => f(&Form::default()),
        }
    }

    pub fn set(new: Form) -> bool {
        let new = Some(new);
        if *NOW.read().unwrap_or_else(PoisonError::into_inner) == new {
            return false;
        }
        *NOW.write().unwrap_or_else(PoisonError::into_inner) = new;
        true
    }
}

#[cfg(test)]
mod now {
    use std::cell::RefCell;

    use super::Form;

    // (UI_CLOCK=12: how all of it looks with AM and PM)
    thread_local!(static NOW: RefCell<Form> = RefCell::new(match std::env::var_os("UI_CLOCK") {
        Some(_) => Form::from_pattern("hh:mm tt", "AM", "PM").unwrap(),
        None => Form::default(),
    }));

    pub fn with<R>(f: impl FnOnce(&Form) -> R) -> R {
        NOW.with_borrow(f)
    }

    pub fn set(new: Form) -> bool {
        NOW.with_borrow_mut(|now| std::mem::replace(now, new.clone()) != new)
    }
}

/// For tests of other files: "10:39 PM" from now on, on this thread.
#[cfg(test)]
pub fn twelve() {
    use_form(Form::from_pattern("hh:mm tt", "AM", "PM").unwrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_windows_writes_it() {
        let all = [0, 5, 12 * 60, 9 * 60 + 5, 22 * 60 + 39];
        for (pattern, want) in [
            ("HH:mm", ["00:00", "00:05", "12:00", "09:05", "22:39"]),
            ("H:mm", ["0:00", "0:05", "12:00", "9:05", "22:39"]),
            ("hh:mm tt", ["12:00 AM", "12:05 AM", "12:00 PM", "09:05 AM", "10:39 PM"]),
            ("h:mm tt", ["12:00 AM", "12:05 AM", "12:00 PM", "9:05 AM", "10:39 PM"]),
            ("tt h:mm", ["AM 12:00", "AM 12:05", "PM 12:00", "AM 9:05", "PM 10:39"]),
            ("H.mm", ["0.00", "0.05", "12.00", "9.05", "22.39"]),
            ("HH 'h' mm", ["00 h 00", "00 h 05", "12 h 00", "09 h 05", "22 h 39"]),
            // (someone has put the seconds there: they would stand still)
            ("h:mm:ss\u{202f}tt", ["12:00 AM", "12:05 AM", "12:00 PM", "9:05 AM", "10:39 PM"]),
        ] {
            let f = Form::from_pattern(pattern, "AM", "PM").unwrap();
            assert_eq!(all.map(|m| f.write(m)), want, "{pattern}");
        }
        let f = Form::from_pattern("hh:mm tt", "ص", "م").unwrap();
        assert_eq!([f.write(600), f.write(1200)], ["10:00 ص", "08:00 م"]);
        assert_eq!(Form::from_pattern("h:mm tt", "", "").unwrap().write(600), "10:00", "a country without such words");
        assert_eq!([Form::from_pattern("", "", ""), Form::from_pattern("tt", "a", "b"), Form::from_pattern("hh", "a", "b")], [None, None, None]);
        assert_eq!([parts("10:39 PM"), parts("22:39"), parts("PM 10:39"), parts("22 h 39")], [Some(("10:39", "PM")), None, None, None]);
    }

    /// What is drawn once and kept has to know that it is another way now.
    #[test]
    fn everything_that_shows_a_time_is_drawn_again() {
        use crate::draw::TextEngine;
        use crate::ui::theme::Theme;
        let (th, mut e) = (Theme::dark(), TextEngine::new());
        let cx = crate::widgets::tests::busy(std::time::Instant::now(), 1_798_230_600.0);
        let mut seen = Vec::new();
        for form in [Form::default(), Form::from_pattern("h:mm tt", "AM", "PM").unwrap()] {
            use_form(form);
            let mut all = Vec::new();
            for k in crate::widgets::KINDS {
                for size in k.sizes {
                    let mut w = (k.make)();
                    let looks = w.looks(&cx, *size);
                    all.push((format!("{} {size:?}", k.key), looks, crate::widgets::shot(&mut e, &th, &cx, w.as_mut(), *size, 1.0).unwrap()));
                }
            }
            for m in crate::dock::modules::ALL {
                for lies in [true, false] {
                    let face = crate::dock::modules::picture(m, &cx, &th, &mut e, 1.0, lies, None).unwrap();
                    all.push((format!("Dock: {} {lies}", m.key), m.looks(&cx, lies), face.picture));
                }
            }
            seen.push(all);
        }
        let mut others = 0;
        for (a, b) in seen[0].iter().zip(&seen[1]) {
            others += (a.2 != b.2) as u32;
            assert!(a.2 == b.2 || a.1 != b.1, "{}", a.0);
        }
        assert!(others > 12, "{others}");
    }

    #[test]
    fn this_computer_has_one() {
        println!("{:?}", system::form());
        #[cfg(windows)]
        assert!(system::form().is_some());
        use_form(Form::default());
        assert_eq!(show(22 * 60 + 39), "22:39", "tests have their own");
        assert_eq!(apart(9 * 60 + 5), ("09".into(), "05".into()));
        twelve();
        assert_eq!([apart(22 * 60 + 39), apart(5)], [("10".into(), "39 PM".into()), ("12".into(), "05 AM".into())]);
        assert_eq!((show(22 * 60 + 39), mark()), ("10:39 PM".into(), "01:05 PM".into()));
    }
}
