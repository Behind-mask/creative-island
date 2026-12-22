//! What is playing, per operating system. Each backend runs on threads of its own, sends
//! `AppEvent::Media` when what the pill shows changes, and takes commands on the returned
//! channel.

use std::sync::mpsc::Sender;

use crate::model::{MediaCmd, Tx};

#[cfg(all(unix, not(target_os = "macos")))]
mod mpris;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod gsmtc;

pub fn start(tx: Tx) -> Option<Sender<MediaCmd>> {
    #[cfg(all(unix, not(target_os = "macos")))]
    return mpris::start(tx);
    #[cfg(target_os = "macos")]
    return macos::start(tx);
    #[cfg(windows)]
    return gsmtc::start(tx);
    #[allow(unreachable_code)]
    {
        let _ = tx;
        None
    }
}
