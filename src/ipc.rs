//! One copy at a time, and commands from the command line:
//!   creative-island --timer 5        start a 5-minute timer
//!   creative-island --pause-timer    pause it, or let it go on
//!   creative-island --cancel-timer
//!   creative-island --pomodoro       start the Pomodoro cycle (--skip: its next step)
//!   creative-island --level volume 40   show a level bar (for scripts and other programs)
//!   creative-island --announce "Title" "Text"
//!   creative-island --settings       open the settings file
//!   creative-island --quit
//! The first copy listens on a local-only TCP port (127.0.0.1); a second copy hands its
//! command over and exits.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use crate::model::{AppEvent, Command, Tx};

const PORT: u16 = 48651;
const HELLO: &str = "creative-island 1";

pub const USAGE: &str = "\
creative-island: a pill at the top of the screen for music, timers, volume and meetings.

Usage: creative-island [OPTION]
  --timer MINUTES          start a timer
  --pause-timer            pause the timer, or let it go on
  --cancel-timer           stop the timer (or the Pomodoro cycle)
  --pomodoro               start focus rounds with breaks in between
  --skip                   go on to the next break or focus round
  --level KIND VALUE       show a level bar (KIND: volume or brightness, VALUE 0-100)
  --announce TITLE TEXT    show a short message
  --settings               open the settings file
  --quit                   quit the running copy
  --help, --version
With no option it starts (or does nothing if it already runs).";

/// The command on the command line. Err: a message to print, then exit.
pub fn parse(args: &[String]) -> Result<Option<Command>, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(Some(match a.as_slice() {
        [] => return Ok(None),
        ["--help" | "-h"] => return Err(USAGE.into()),
        ["--version" | "-V"] => return Err(format!("creative-island {}", env!("CARGO_PKG_VERSION"))),
        ["--timer", m] => match m.trim().replace(',', ".").parse::<f64>() {
            Ok(m) if m.is_finite() && m > 0.0 => Command::Timer((m * 60.0).round().max(1.0)),
            _ => return Err("--timer needs minutes, e.g. --timer 5".into()),
        },
        ["--cancel-timer"] => Command::CancelTimer,
        ["--pause-timer"] => Command::PauseTimer,
        ["--pomodoro"] => Command::Pomodoro,
        ["--skip"] => Command::PomodoroSkip,
        ["--level", kind, v] => match v.parse::<f64>() {
            Ok(value) if value.is_finite() => Command::Level { kind: kind.to_string(), value: value.clamp(0.0, 100.0) },
            _ => return Err("--level needs a kind and a number, e.g. --level volume 40".into()),
        },
        ["--announce", title, body] => Command::Announce { title: title.to_string(), body: body.to_string() },
        ["--announce", title] => Command::Announce { title: title.to_string(), body: String::new() },
        ["--settings"] => Command::OpenSettings,
        ["--quit"] => Command::Quit,
        _ => return Err(format!("unknown option\n\n{USAGE}")),
    }))
}

fn encode(c: &Command) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    match c {
        Command::Timer(s) => format!("timer\t{s}"),
        Command::CancelTimer => "cancel-timer".into(),
        Command::PauseTimer => "pause-timer".into(),
        Command::Pomodoro => "pomodoro".into(),
        Command::PomodoroSkip => "pomodoro-skip".into(),
        Command::Level { kind, value } => format!("level\t{}\t{value}", clean(kind)),
        Command::Announce { title, body } => format!("announce\t{}\t{}", clean(title), clean(body)),
        Command::OpenSettings => "settings".into(),
        Command::Quit => "quit".into(),
    }
}

fn decode(line: &str) -> Option<Command> {
    let f: Vec<&str> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
    Some(match f.as_slice() {
        ["timer", s] => Command::Timer(s.parse().ok().filter(|s: &f64| s.is_finite() && *s > 0.0)?),
        ["cancel-timer"] => Command::CancelTimer,
        ["pause-timer"] => Command::PauseTimer,
        ["pomodoro"] => Command::Pomodoro,
        ["pomodoro-skip"] => Command::PomodoroSkip,
        ["level", k, v] => Command::Level { kind: k.to_string(), value: v.parse::<f64>().ok()?.clamp(0.0, 100.0) },
        ["announce", t, b] => Command::Announce { title: t.to_string(), body: b.to_string() },
        ["settings"] => Command::OpenSettings,
        ["quit"] => Command::Quit,
        _ => return None,
    })
}

fn addr() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))
}

pub enum Start {
    /// We are the first copy: listen with this.
    First(Option<TcpListener>),
    /// Another copy runs and took the command.
    Handed,
}

/// Become the one running copy, or hand the command to the one that runs.
pub fn claim(cmd: Option<&Command>) -> Start {
    match TcpListener::bind(addr()) {
        Ok(l) => Start::First(Some(l)),
        Err(_) => {
            // something has the port: is it us?
            if let Ok(mut s) = TcpStream::connect_timeout(&addr(), Duration::from_millis(500)) {
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let line = cmd.map(encode).unwrap_or_else(|| "hello".into());
                if writeln!(s, "{line}").is_ok() {
                    let mut reply = String::new();
                    if BufReader::new(&s).read_line(&mut reply).is_ok() && reply.trim() == HELLO {
                        return Start::Handed;
                    }
                }
            }
            eprintln!("creative-island: port {PORT} is taken by another program; running without single-copy check");
            Start::First(None)
        }
    }
}

/// Take commands from later copies.
pub fn serve(listener: TcpListener, tx: Tx) {
    let _ = std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let mut reader = BufReader::new(std::io::Read::take(&stream, 4096)); // at most 4 KB
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let mut w = &stream;
            let _ = writeln!(w, "{HELLO}");
            if let Some(c) = decode(&line) {
                if tx.send_event(AppEvent::Command(c)).is_err() {
                    return;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for c in [
            Command::Timer(300.0),
            Command::CancelTimer,
            Command::PauseTimer,
            Command::Pomodoro,
            Command::PomodoroSkip,
            Command::Level { kind: "volume".into(), value: 40.0 },
            Command::Announce { title: "Hi\tthere".into(), body: "x".into() },
            Command::Quit,
        ] {
            let back = decode(&encode(&c)).unwrap();
            match (&c, &back) {
                (Command::Announce { body, .. }, Command::Announce { title: t2, body: b2 }) => {
                    assert_eq!(t2, "Hi there");
                    assert_eq!(b2, body);
                }
                _ => assert_eq!(c, back),
            }
        }
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse(&args(&["--timer", "1.5"])).unwrap(), Some(Command::Timer(90.0)));
        assert!(parse(&args(&["--timer", "x"])).is_err());
    }
}
