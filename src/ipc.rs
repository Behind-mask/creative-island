//! One copy at a time, and commands from the command line:
//!   creative-island --timer 5        start a 5-minute timer
//!   creative-island --pause-timer    pause it, or let it go on
//!   creative-island --cancel-timer
//!   creative-island --pomodoro       start the Pomodoro cycle (--skip: its next step)
//!   creative-island --level volume 40   show a level bar (for scripts and other programs)
//!   creative-island --announce "Title" "Text" [--icon wifi] [--color "#0a84ff"]
//!   creative-island --pin            keep the notch open, or no longer
//!   creative-island --ask            open the line to ask something, or close it
//!   creative-island --capture        take a picture of the screen
//!   creative-island --standby        open Standby, or close it (--teleprompter: that)
//!   creative-island --stage          turn Stage Manager on or off
//!   creative-island --search         open or close Search
//!   creative-island --clipboard      open or close what was copied
//!   creative-island --settings       open the settings
//!   creative-island --quit
//! The first copy listens on a local-only TCP port (127.0.0.1); a second copy hands its
//! command over and exits.
//!
//! Other programs can skip starting a copy and talk to the port themselves: connect to
//! 127.0.0.1:48651, send one line of tab-separated fields, and read the reply line
//! "creative-island 1" (anything else: it is not running). The lines:
//!   timer SECONDS | pause-timer | cancel-timer | pomodoro | pomodoro-skip
//!   | level KIND VALUE | announce TITLE BODY [ICON [COLOUR]]
//!   | pin | ask | capture | standby | teleprompter | stage | start | search | clipboard | settings | quit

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
  --announce TITLE TEXT [--icon NAME] [--color #RRGGBB]
                           show a short message (NAME: battery, battery-charging,
                           bluetooth, wifi, wifi-off, calendar, alarm, music, info)
  --pin                    keep the notch open, or no longer
  --ask                    open the line to ask something, or close it
  --capture                take a picture of the screen
  --standby                open Standby, or close it
  --teleprompter           open the teleprompter, or close it
  --stage                  turn Stage Manager on or off
  --search                 open or close Search
  --clipboard              open or close what was copied
  --notifications          open or close what other programs have told
  --settings               open the settings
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
        ["--announce", rest @ ..] if !rest.is_empty() => announce(rest)?,
        ["--pin"] => Command::TogglePin,
        ["--ask"] => Command::Ask,
        ["--capture"] => Command::Capture,
        ["--standby"] => Command::Standby,
        ["--teleprompter"] => Command::Teleprompter,
        ["--stage"] => Command::Stage,
        // (there was a Start menu once: Search does what it did)
        ["--search" | "--start"] => Command::Search,
        ["--clipboard"] => Command::Clipboard,
        ["--notifications"] => Command::Notifications,
        ["--settings"] => Command::OpenSettings,
        ["--quit"] => Command::Quit,
        _ => return Err(format!("unknown option\n\n{USAGE}")),
    }))
}

/// --announce TITLE [TEXT] [--icon NAME] [--color HEX], options in any order after the title.
fn announce(rest: &[&str]) -> Result<Command, String> {
    let (mut words, mut icon, mut colour) = (Vec::new(), String::new(), String::new());
    let mut it = rest.iter();
    while let Some(&w) = it.next() {
        match w {
            "--icon" => icon = it.next().ok_or("--icon needs a name, e.g. --icon wifi")?.to_string(),
            "--color" | "--colour" => {
                colour = it.next().ok_or("--color needs a colour, e.g. --color \"#0a84ff\"")?.to_string()
            }
            _ => words.push(w),
        }
    }
    match words.as_slice() {
        [title] => Ok(Command::Announce { title: title.to_string(), body: String::new(), icon, colour }),
        [title, body] => Ok(Command::Announce { title: title.to_string(), body: body.to_string(), icon, colour }),
        _ => Err("--announce needs a title and an optional text, e.g. --announce \"Done\" \"All saved\"".into()),
    }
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
        Command::Announce { title, body, icon, colour } => {
            format!("announce\t{}\t{}\t{}\t{}", clean(title), clean(body), clean(icon), clean(colour))
        }
        Command::TogglePin => "pin".into(),
        Command::Ask => "ask".into(),
        Command::Capture => "capture".into(),
        Command::Standby => "standby".into(),
        Command::Teleprompter => "teleprompter".into(),
        Command::Stage => "stage".into(),
        Command::Search => "search".into(),
        Command::Clipboard => "clipboard".into(),
        Command::Notifications => "notifications".into(),
        Command::OpenSettings => "settings".into(),
        Command::Quit => "quit".into(),
        // (older ones don't know it, and only answer)
        Command::LookForCopies => "started".into(),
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
        ["announce", t, b, more @ ..] if more.len() <= 2 => Command::Announce {
            title: t.to_string(),
            body: b.to_string(),
            icon: more.first().unwrap_or(&"").to_string(),
            colour: more.get(1).unwrap_or(&"").to_string(),
        },
        ["pin"] => Command::TogglePin,
        ["ask"] => Command::Ask,
        ["capture"] => Command::Capture,
        ["standby"] => Command::Standby,
        ["teleprompter"] => Command::Teleprompter,
        ["stage"] => Command::Stage,
        ["search" | "start"] => Command::Search,
        ["clipboard"] => Command::Clipboard,
        ["notifications"] => Command::Notifications,
        ["settings"] => Command::OpenSettings,
        ["quit"] => Command::Quit,
        ["started"] => Command::LookForCopies,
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
                let line = cmd.map(encode).unwrap_or_else(|| encode(&Command::LookForCopies));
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
            Command::Announce { title: "Hi\tthere".into(), body: "x".into(), icon: "wifi".into(), colour: "#30d158".into() },
            Command::TogglePin,
            Command::Ask,
            Command::Standby,
            Command::Teleprompter,
            Command::Stage,
            Command::Search,
            Command::Clipboard,
            Command::Notifications,
            Command::Quit,
            Command::LookForCopies,
        ] {
            let back = decode(&encode(&c)).unwrap();
            match (&c, &back) {
                (Command::Announce { body, icon, colour, .. }, Command::Announce { title: t2, body: b2, icon: i2, colour: c2 }) => {
                    assert_eq!(t2, "Hi there");
                    assert_eq!((b2, i2, c2), (body, icon, colour));
                }
                _ => assert_eq!(c, back),
            }
        }
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse(&args(&["--timer", "1.5"])).unwrap(), Some(Command::Timer(90.0)));
        assert_eq!(parse(&args(&["--pin"])).unwrap(), Some(Command::TogglePin));
        assert!(parse(&args(&["--timer", "x"])).is_err());
        assert_eq!(
            parse(&args(&["--announce", "Wi-Fi connected", "Home", "--icon", "wifi"])).unwrap(),
            Some(Command::Announce { title: "Wi-Fi connected".into(), body: "Home".into(), icon: "wifi".into(), colour: String::new() })
        );
        // the older three-field line still works
        assert!(matches!(decode("announce\tA\tB"), Some(Command::Announce { ref icon, .. }) if icon.is_empty()));
    }
}
