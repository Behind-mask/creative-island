//! Why connecting or pairing did not work, in the words the page uses.

use crate::i18n::t;

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    /// Windows shows networks only to programs that may know where the computer is.
    NotAllowed,
    /// The password just typed.
    WrongPassword,
    /// The one the system has kept.
    SavedPassword,
    /// Needs more than a password: only the system's own settings can do it.
    NeedsSettings,
    /// It is not there any more, or does not answer.
    OutOfReach,
    /// The other device said no, or nobody answered it.
    Refused,
    /// The code was wrong, or not typed in time.
    Code,
    /// It is not waiting to be paired.
    NotReady,
    /// The person changed their mind: nothing to complain about.
    Cancelled,
    /// In the system's words.
    Other(String),
}

impl Fault {
    pub fn text(&self) -> &str {
        t(match self {
            Fault::NotAllowed => "control.denied",
            Fault::WrongPassword => "wifi.wrong",
            Fault::SavedPassword => "wifi.wrong_saved",
            Fault::NeedsSettings => "wifi.enterprise",
            Fault::OutOfReach => "control.no_answer",
            Fault::Refused => "bluetooth.refused",
            Fault::Code => "bluetooth.wrong_code",
            Fault::NotReady => "bluetooth.not_ready",
            Fault::Cancelled => "control.failed",
            Fault::Other(s) if s.trim().is_empty() => "control.failed",
            Fault::Other(s) => return s,
        })
    }
}
