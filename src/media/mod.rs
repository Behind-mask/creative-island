//! What is playing, per operating system. Each backend runs on threads of its own, sends
//! `AppEvent::Media` when what the pill shows changes, and takes commands on the returned
//! channel.

use std::sync::mpsc::Sender;

use crate::model::{MediaCmd, Tx};

#[cfg(unix)]
mod mpris;
#[cfg(windows)]
mod gsmtc;

pub fn start(tx: Tx) -> Option<Sender<MediaCmd>> {
    #[cfg(unix)]
    return mpris::start(tx);
    #[cfg(windows)]
    return gsmtc::start(tx);
    #[allow(unreachable_code)]
    {
        let _ = tx;
        None
    }
}
