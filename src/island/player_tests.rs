//! The music player on glass: the cover's colours, the words beside it, and what of it is painted anew.

use super::tests::{glass_over, media, wall, Run};
use super::*;
use crate::lyrics::{Answer, Lyrics};
use crate::model::{MediaCmd, MediaInfo};

type Art = std::sync::Arc<Pixmap>;

/// A made-up cover: a sun over the sea, in these colours.
fn cover(top: Rgb, low: Rgb, sun: Rgb) -> Art {
    let mut pm = Pixmap::new(300, 300).unwrap();
    let mut text = TextEngine::new();
    let mut p = Painter::new(pm.as_mut(), 1.0, &mut text);
    p.gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, top, low, 1.0);
    p.circle(200.0, 115.0, 60.0, sun, 1.0);
    for i in 0..5 {
        p.round_rect(0.0, 185.0 + 24.0 * i as f32, 300.0, 3.0 + 2.0 * i as f32, 0.0, low, 0.8);
    }
    pm.into()
}

fn evening() -> Art {
    cover((0.96, 0.48, 0.30), (0.42, 0.16, 0.56), (1.0, 0.85, 0.62))
}

const WORDS: &str = "[00:10.00]Paper boats along the shore, drifting where the light goes\n[01:05.00]Hold the morning in your hands a little longer than before\n[01:14.00]And every window on the hill is saying your name\n[02:00.00]Stay";

/// The page with a song, over a wallpaper.
fn player(th: Theme, art: Option<Art>, words: bool, scale: f32) -> (Run, Pixmap) {
    let mut r = Run::new(Island::new());
    r.i.fixed_window = true;
    r.i.set_theme(th);
    (r.i.cx.vinyl, r.i.cx.cassette) = (false, false);
    r.i.cx.lyrics.on = words;
    r.i.cx.volume = Some((0.6, false));
    r.i.open_last_page = true;
    song(&mut r, "Paper Boats", art);
    r.i.win = r.i.window_size();
    let (w, h) = ((r.i.win.0 * scale) as u32, (r.i.win.1 * scale) as u32);
    let wall = wall(w, h);
    r.i.set_glass(glass_over(&wall, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
    r.i.open_on(PageId::Music);
    r.ms(900);
    (r, wall)
}

fn song(r: &mut Run, title: &str, art: Option<Art>) {
    r.i.set_media(Some(MediaInfo { title: title.into(), artist: "The Harbour Lights".into(), art, can_prev: true, position_at: r.t, ..media(true) }));
    if let Some(s) = r.i.cx.lyrics.due(r.i.cx.media.as_ref()) {
        r.i.cx.lyrics.answer(Answer(s, Ok(Lyrics::parse(WORDS))));
    }
}

fn picture(r: &mut Run, on: Option<&Pixmap>, scale: f32) -> Pixmap {
    let mut pm = on.cloned().unwrap_or_else(|| Pixmap::new((r.i.win.0 * scale) as u32, (r.i.win.1 * scale) as u32).unwrap());
    r.i.paint(&mut Painter::new(pm.as_mut(), scale, &mut r.text), true);
    pm
}

/// An empty place on the notch, near its lower edge: left of the day and time, which are in the middle there. (A
/// letter on that very spot, with other fonts or in another time zone, is no colour of the glass.)
fn glass_there(r: &mut Run) -> [i32; 3] {
    let (x, y, w, h, _) = r.i.pill_rect();
    let pm = picture(r, None, 1.0);
    let c = pm.pixel((x + w * 0.15) as u32, (y + h - 12.0) as u32).unwrap();
    [c.red() as i32, c.green() as i32, c.blue() as i32]
}

#[test]
fn the_glass_takes_the_covers_colours() {
    let glass = Theme::of(Style::Glass, true);
    let plain = glass_there(&mut player(glass, None, false, 1.0).0);
    let green = cover((0.1, 0.8, 0.2), (0.1, 0.8, 0.2), (0.1, 0.8, 0.2));
    let (mut r, _) = player(glass, Some(green.clone()), false, 1.0);
    let there = glass_there(&mut r);
    assert!(there[1] > there[0] + 30 && there[1] > there[2] + 30 && plain[1] < plain[2], "{there:?} {plain:?}");
    // another song: its colours come little by little
    let red = cover((0.9, 0.1, 0.1), (0.9, 0.1, 0.1), (0.9, 0.1, 0.1));
    song(&mut r, "Another", Some(red));
    r.t += Duration::from_millis(100);
    (0..6).for_each(|_| { r.t += Duration::from_millis(16); r.step(); });
    let between = glass_there(&mut r);
    r.ms(500);
    let after = glass_there(&mut r);
    assert!(after[0] > after[1] + 30 && between[1] < there[1] && between[1] > after[1], "{there:?} {between:?} {after:?}");
    // the next one's cover comes a little late: nothing goes in between
    song(&mut r, "Late", None);
    r.ms(400);
    assert_eq!(glass_there(&mut r), after);
    song(&mut r, "Late", Some(green));
    r.ms(600);
    assert_eq!(glass_there(&mut r), there);
    // and one that never gets any
    song(&mut r, "None", None);
    r.ms(1500);
    assert_eq!(glass_there(&mut r), plain);
    assert!(r.i.dye.to.is_none() && r.i.dye.from.is_none(), "no picture is kept");
}

/// Only the music page has them; once it is left nothing of them stays, and nothing goes on moving.
#[test]
fn other_pages_keep_their_glass() {
    let (mut r, _) = player(Theme::of(Style::Glass, true), Some(evening()), true, 1.0);
    assert!(r.i.dye.to.is_some());
    r.i.go(PageId::Home);
    r.ms(900);
    assert!(r.i.dye.to.is_none() && r.i.dye.from.is_none() && !r.i.moving);
    r.i.go(PageId::Music);
    r.ms(900);
    r.i.close();
    r.ms(900);
    assert!(r.i.dye.to.is_none() && r.i.dye.from.is_none() && !r.i.moving);
    // and only glass
    let (r, _) = player(Theme::of(Style::Matte, true), Some(evening()), true, 1.0);
    assert!(r.i.dye.to.is_none());
}

/// The cassette's own colour is not there on top of the cover's, nor when that goes: nothing jumps.
#[test]
fn a_cassette_closes_softly() {
    let (mut r, _) = player(Theme::of(Style::Glass, true), Some(evening()), true, 1.0);
    r.i.cx.cassette = true;
    r.ms(900);
    let before = glass_there(&mut r);
    r.i.close();
    r.t += Duration::from_millis(1);
    r.step();
    let after = glass_there(&mut r);
    assert!(before.iter().zip(after).all(|(a, b)| (a - b).abs() <= 3), "{before:?} {after:?}");
}

/// What is painted while the song goes on is all that changes: the wave, the times and, now and then, the words.
#[test]
fn the_player_is_painted_in_parts() {
    for (words, scale) in [(true, 1.5), (false, 1.0)] {
        let (mut r, _) = player(Theme::of(Style::Glass, true), Some(evening()), words, scale);
        let mut pm = Pixmap::new((r.i.win.0 * scale) as u32, (r.i.win.1 * scale) as u32).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), scale, &mut r.text), true);
        let (mut parts, mut lines) = (0, 0);
        // (the next line of the words begins meanwhile)
        for i in 0..340 {
            r.t += Duration::from_millis(16);
            if !r.i.step(r.t).redraw {
                continue;
            }
            let alone = r.i.only_moving;
            let d = r.i.draw(&mut Painter::new(pm.as_mut(), scale, &mut r.text), false);
            parts += alone as u32;
            lines += (alone && d.3 > 150.0) as u32;
            if i % 23 == 0 || d.3 > 150.0 {
                let whole = picture(&mut r, None, scale);
                let off = whole.data().iter().zip(pm.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(off <= 2, "words {words}, frame {i}: {off}");
            }
        }
        assert!(parts > 60 && lines == words as u32, "{words}: {parts} {lines}");
    }
}

/// The keys do what they did, and whoever can't see them hears what they are.
#[test]
fn the_keys_have_names() {
    for words in [true, false] {
        let (mut r, _) = player(Theme::of(Style::Glass, true), Some(evening()), words, 1.0);
        for (name, does) in [("Previous", MediaCmd::Previous), ("Pause", MediaCmd::PlayPause), ("Next", MediaCmd::Next)] {
            let h = r.i.hits.iter().find(|h| h.label.starts_with(name)).unwrap_or_else(|| panic!("{name}: {:?}", r.i.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>()));
            let (x, y) = (h.rect.x + h.rect.w / 2.0, h.rect.y + h.rect.h / 2.0);
            let out = r.i.click(x, y, false);
            assert!(matches!(out, Some(Outcome::Media(ref c)) if *c == does), "{name}");
        }
    }
}

/// UI_GALLERY=/some/folder cargo test player_gallery -- --ignored
#[test]
#[ignore]
fn player_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    let white = cover((0.97, 0.97, 0.96), (0.90, 0.91, 0.93), (1.0, 0.8, 0.2));
    let blue = cover((0.10, 0.45, 0.95), (0.02, 0.10, 0.35), (0.75, 0.95, 1.0));
    // (nearly black, with some skin and a little green)
    let mut dark = Pixmap::new(300, 300).unwrap();
    let mut text = TextEngine::new();
    let mut p = Painter::new(dark.as_mut(), 1.0, &mut text);
    p.gradient_rect(0.0, 0.0, 300.0, 300.0, 0.0, (0.06, 0.03, 0.04), (0.03, 0.05, 0.03), 1.0);
    p.circle(130.0, 110.0, 55.0, (0.62, 0.47, 0.36), 1.0);
    p.round_rect(210.0, 80.0, 70.0, 26.0, 6.0, (0.35, 0.68, 0.16), 1.0);
    p.round_rect(60.0, 190.0, 160.0, 90.0, 40.0, (0.24, 0.26, 0.15), 1.0);
    let dark: Art = dark.into();
    let covers = [("dark", Some(dark)), ("evening", Some(evening())), ("white", Some(white)), ("blue", Some(blue)), ("none", None)];
    let looks: [(&str, fn(&mut Cx)); 4] = [("words", |_| ()), ("alone", |c| c.lyrics.on = false), ("record", |c| c.vinyl = true), ("cassette", |c| (c.vinyl, c.cassette) = (true, true))];
    for (style, dark) in [Style::Glass, Style::Gradient].into_iter().flat_map(|s| [(s, true), (s, false)]).filter(|(s, d)| crate::ui::theme::all().iter().any(|t| t.1.key() == (*s, *d))) {
        let mut all = Pixmap::new(2 * 1530, 8 * 440).unwrap();
        for (n, (name, art, look)) in covers.iter().map(|(n, a)| (*n, a.clone(), looks[0].1)).chain(looks[1..].iter().map(|(n, f)| (*n, Some(evening()), *f))).enumerate() {
            let (mut r, wall) = player(Theme::of(style, dark), art, true, 1.5);
            look(&mut r.i.cx);
            r.ms(900);
            let pm = picture(&mut r, Some(&wall), 1.5);
            println!("{name} {}x{}", pm.width(), pm.height());
            all.draw_pixmap((n as i32 % 2) * 1530, (n as i32 / 2) * 440, pm.as_ref(), &Default::default(), Default::default(), None);
        }
        image::save_buffer(dir.join(format!("player-{style:?}-{}.png", if dark { "dark" } else { "light" })), all.data(), all.width(), all.height(), image::ColorType::Rgba8).unwrap();
    }
}

/// How long a frame takes: cargo test --release player_times -- --ignored --nocapture
#[test]
#[ignore]
fn player_times() {
    for (name, art) in [("plain", None), ("cover", Some(evening()))] {
        let (mut r, _) = player(Theme::of(Style::Glass, true), art, true, 1.5);
        r.i.close();
        r.ms(900);
        let mut pm = Pixmap::new((r.i.win.0 * 1.5) as u32, (r.i.win.1 * 1.5) as u32).unwrap();
        let mut film = |r: &mut Run, what: &str, n: usize| {
            let mut all = Vec::new();
            for _ in 0..n {
                r.t += Duration::from_millis(16);
                if r.i.step(r.t).redraw {
                    let t = Instant::now();
                    r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), false);
                    all.push(t.elapsed().as_secs_f64() * 1000.0);
                }
            }
            println!("{name} {what}: {}", all.iter().map(|v| format!("{v:.1}")).collect::<Vec<_>>().join(" "));
        };
        r.i.open_on(PageId::Music);
        film(&mut r, "opens", 30);
        film(&mut r, "plays", 30);
        let next = r.i.cx.media.as_ref().and_then(|m| m.art.as_ref()).map(|_| cover((0.1, 0.5, 0.9), (0.0, 0.1, 0.4), (1.0, 1.0, 1.0)));
        song(&mut r, "Another", next);
        film(&mut r, "next song", 24);
        r.i.go(PageId::Home);
        film(&mut r, "home", 24);
    }
}

/// How much of the time goes into drawing, at rest and under a pointer that moves:
/// cargo test --release player_load -- --ignored --nocapture
#[test]
#[ignore]
fn player_load() {
    for (name, art) in [("plain", None), ("cover", Some(evening()))] {
        let (mut r, _) = player(Theme::of(Style::Glass, true), art, true, 1.5);
        let mut pm = Pixmap::new((r.i.win.0 * 1.5) as u32, (r.i.win.1 * 1.5) as u32).unwrap();
        r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), true);
        for moves in [false, true] {
            let (mut spent, mut frames, mut whole) = (Duration::ZERO, 0, 0);
            for i in 0..300 {
                r.t += Duration::from_millis(16);
                if moves {
                    r.i.set_pointer(Some((r.i.win.0 / 2.0 + 300.0 * (i as f32 / 20.0).sin(), 150.0)), r.t);
                }
                if r.i.step(r.t).redraw {
                    whole += !r.i.only_moving as u32;
                    let t = Instant::now();
                    r.i.draw(&mut Painter::new(pm.as_mut(), 1.5, &mut r.text), false);
                    (spent, frames) = (spent + t.elapsed(), frames + 1);
                }
            }
            println!("{name}, pointer moves {moves}: {frames} frames, {whole} whole, {:.1} % of a core", spent.as_secs_f64() / 4.8 * 100.0);
        }
    }
}

// -- the words in the closed pill ---------------------------------------------

/// The closed pill with a song, 70 seconds into it.
fn pill(th: Theme, art: Option<Art>, scale: f32) -> (Run, Pixmap) {
    let mut r = Run::new(Island::new());
    r.i.set_theme(th);
    (r.i.cx.lyrics.on, r.i.cx.lyrics.pill) = (true, true);
    r.i.win = r.i.window_size();
    let (w, h) = ((r.i.win.0 * scale) as u32, (r.i.win.1 * scale) as u32);
    let wall = wall(w, h);
    r.i.set_glass(glass_over(&wall, crate::shell::Area { x: 0, y: 0, w: w as i32, h: h as i32 }, &th));
    song(&mut r, "Paper Boats", art);
    r.ms(900);
    (r, wall)
}

fn sung(r: &Run) -> Option<&str> {
    r.i.sung.as_ref().map(|s| s.text.as_str())
}

#[test]
fn the_closed_pill_shows_what_is_sung() {
    let (mut r, _) = pill(Theme::of(Style::Matte, true), None, 1.0);
    assert_eq!(r.i.mode, Some(Mode::Live));
    assert_eq!((r.i.cur[0], r.i.cur[1]), SINGS);
    assert_eq!(sung(&r), Some("Hold the morning in your hands a little longer than before"));
    r.ms(3300);
    assert_eq!(sung(&r), Some("And every window on the hill is saying your name"));
    assert!(r.i.sung.as_ref().unwrap().before.is_some() && r.i.moving, "one goes as the other comes");
    r.ms(500);
    assert!(r.i.sung.as_ref().unwrap().before.is_none() && !r.i.moving);
    // nothing is sung for long: the small pill
    r.ms(16_000);
    assert_eq!((sung(&r), r.i.cur[0]), (None, COMPACT.0));
}

#[test]
fn other_things_come_before_the_words() {
    let (mut r, _) = pill(Theme::of(Style::Matte, true), None, 1.0);
    r.i.start_timer(60.0);
    r.ms(900);
    assert_eq!((sung(&r), r.i.cur[0]), (None, COMPACT.0));
    r.i.cancel_timer();
    r.ms(900);
    assert!(sung(&r).is_some());
    // it stops: at rest
    r.i.set_media(Some(MediaInfo { playing: false, artist: "The Harbour Lights".into(), title: "Paper Boats".into(), ..media(false) }));
    r.ms(900);
    assert_eq!((sung(&r), r.i.mode), (None, Some(Mode::Idle)));
}

#[test]
fn a_song_is_only_asked_about_with_the_page_closed_when_that_is_wanted() {
    let mut r = Run::new(Island::new());
    r.i.cx.lyrics.on = true;
    r.play();
    r.ms(500);
    assert!(r.i.cx.lyrics_ask.is_none(), "only on the page");
    r.i.fullscreen = true;
    r.i.cx.lyrics.pill = true;
    r.ms(500);
    assert!(r.i.cx.lyrics_ask.is_none(), "nobody sees the pill");
    r.i.fullscreen = false;
    r.ms(500);
    assert_eq!(r.i.cx.lyrics_ask.take().map(|s| s.title), Some("Sunset".into()));
    r.ms(500);
    assert!(r.i.cx.lyrics_ask.is_none(), "once");
    assert_eq!((sung(&r), r.i.cur[0]), (None, COMPACT.0), "none yet");
}

#[test]
fn the_pill_takes_the_colour_of_the_cover_with_the_words() {
    let (mut r, _) = pill(Theme::of(Style::Glass, true), Some(evening()), 1.0);
    assert!(r.i.dye.to.is_some());
    r.i.start_timer(60.0);
    r.ms(1500);
    assert!(r.i.dye.to.is_none(), "and gives it back");
}

/// UI_GALLERY=/some/folder cargo test pill_words_gallery -- --ignored
#[test]
#[ignore]
fn pill_words_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    const S: f32 = 2.0;
    let blue = || cover((0.10, 0.45, 0.95), (0.02, 0.10, 0.35), (0.75, 0.95, 1.0));
    let texts = ["Hold the morning in your hands a little longer than before", "Stay", "And if the river ever asks you where the summer went with all of its lanterns, tell it we were only passing through on our way to the sea", "خذ الصباح بين يديك قليلا أطول من قبل"];
    for (name, th) in crate::ui::theme::all() {
        let mut all = Pixmap::new(960, 8 * 130).unwrap();
        for n in 0..8 {
            let (mut r, wall) = pill(th, match n { 6 => None, 7 => Some(blue()), _ => Some(evening()) }, S);
            if (1..4).contains(&n) {
                r.i.sung.as_mut().unwrap().text = texts[n].into();
            } else if n == 4 || n == 5 {
                // on the way to the next words
                while r.i.sung.as_ref().is_none_or(|s| s.before.is_none()) {
                    r.t += Duration::from_millis(16);
                    r.step();
                }
                for _ in 0..if n == 4 { 2 } else { 7 } {
                    r.t += Duration::from_millis(16);
                    r.step();
                }
            }
            let pm = picture(&mut r, Some(&wall), S);
            all.draw_pixmap(0, n as i32 * 130, pm.as_ref(), &Default::default(), Default::default(), None);
        }
        image::save_buffer(dir.join(format!("words-{name}.png").replace(' ', "-")), all.data(), all.width(), all.height(), image::ColorType::Rgba8).unwrap();
    }
}
