//! creative-island: a pill at the top centre of the screen, in the spirit of the "island"
//! around a phone's camera or a MacBook's notch. It shows what is playing, a timer, the
//! volume, brightness and battery when they change and your next meeting, and opens when you rest the pointer on it.
//! Runs on Windows and Linux (X11).

#![cfg_attr(windows, windows_subsystem = "windows")] // no console window on Windows

mod accessories;
mod addon;
mod agents;
mod app;
mod apps;
mod ask;
mod audio_meter;
mod battery;
mod brightness;
mod calendar;
mod capture;
#[cfg_attr(not(windows), allow(dead_code))]
mod card;
mod clipboard;
mod clock;
mod clips;
mod commands;
mod control;
mod crew;
mod copies;
mod days;
mod dock;
mod draw;
mod drop;
mod finance;
mod focus;
mod glass;
mod genie;
#[cfg_attr(not(windows), allow(dead_code))]
mod launch;
mod note;
mod notify;
mod online;
mod pick;
mod place;
mod prayer;
mod remind;
mod rhythm;
mod water;
mod hotkeys;
mod i18n;
#[cfg(unix)]
mod icon_theme;
mod icons;
mod idle;
mod ipc;
mod island;
mod jumps;
mod lyrics;
mod media;
mod mirror;
mod model;
mod net;
mod pages;
mod platform;
mod secrets;
mod settings;
mod settings_window;
mod sensors;
mod shelf;
mod shell;
mod sound;
mod speech;
mod stage;
mod standby;
mod store;
mod surface;
mod sys;
mod sysinfo;
mod tasks;
mod teleprompter;
mod timer;
mod search;
mod topbar;
mod transfer;
mod tray;
mod ui;
mod update;
mod volume;
mod weather;
mod widgets;

use winit::event_loop::EventLoop;

use model::AppEvent;

fn main() {
    #[cfg(unix)]
    platform::name_the_charset();

    // (the names of files, in whatever letters they are)
    if update::sleeping(&std::env::args_os().skip(1).collect::<Vec<_>>()) {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if let [platform::guard::ARGUMENT, pid] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return platform::guard::run(pid.parse().unwrap_or(0));
    }
    if let [stage::Guard::ARGUMENT] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return stage::Guard::run();
    }
    if let [agents::door::ARGUMENT, tool] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return agents::door::run(tool);
    }
    if let [agents::hooks::LEAVE] = args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        return agents::hooks::leave();
    }
    let new = update::is_new();
    let cmd = match ipc::parse(&args) {
        Ok(c) => c,
        Err(msg) => {
            println!("{msg}");
            let asked = args.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "--version" | "-V"));
            std::process::exit(if asked { 0 } else { 2 });
        }
    };
    // (not those that are being worked on, nor those that only pass a command on)
    if let (None, false, Ok(exe)) = (&cmd, cfg!(debug_assertions), std::env::current_exe()) {
        copies::note(&store::data_dir(), &exe, copies::VERSION);
    }
    let listener = match ipc::claim(cmd.as_ref()) {
        ipc::Start::Handed => return,
        ipc::Start::First(l) => l,
    };
    if matches!(cmd, Some(model::Command::Quit)) {
        return; // nothing to quit
    }

    let mut builder = EventLoop::<AppEvent>::with_user_event();
    platform::event_loop_options(&mut builder);
    let event_loop = match builder.build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("creative-island: can't reach the display: {e}");
            std::process::exit(1);
        }
    };
    let tx = event_loop.create_proxy();
    if let Some(l) = listener {
        ipc::serve(l, tx.clone());
    }
    let mut app = app::App::new(tx, cmd, new);
    // (windows that wait beside the screen since a crash)
    stage::restore();
    // (still hidden when neither this app nor its guard could bring it back)
    platform::guard::give_everything_back();
    #[cfg(windows)]
    platform::genie::restore();
    // a crash must not leave the system's popups and task bar out of sight
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        platform::guard::end();
        report(info);
    }));
    let end = event_loop.run_app(&mut app);
    platform::guard::end();
    if let Err(e) = end {
        eprintln!("creative-island: {e}");
        std::process::exit(1);
    }
}
