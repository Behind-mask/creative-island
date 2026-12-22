//! What the pages ask of web services. One thread does it, one question after the other.

use std::sync::mpsc::{channel, Sender};

use crate::model::{AppEvent, Tx};
use crate::place::{self, Place};
use crate::weather::{self, Forecast};

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Cities of this name.
    Find(String),
    /// The city this computer is in.
    Here,
    Weather(Place),
}

#[derive(Debug)]
pub enum Answer {
    Found(String, Result<Vec<Place>, String>),
    Here(Result<Place, String>),
    Weather(Place, Result<Forecast, String>),
}

pub fn start(tx: Tx) -> Sender<Ask> {
    let (send, recv) = channel();
    std::thread::Builder::new()
        .name("online".into())
        .spawn(move || {
            for ask in recv {
                let answer = match ask {
                    Ask::Find(name) => {
                        let found = place::find(&name);
                        Answer::Found(name, found)
                    }
                    Ask::Here => Answer::Here(place::here()),
                    Ask::Weather(p) => {
                        let f = weather::ask(&p);
                        Answer::Weather(p, f)
                    }
                };
                if tx.send_event(AppEvent::Online(answer)).is_err() {
                    return;
                }
            }
        })
        .expect("online thread");
    send
}
