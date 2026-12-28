//! The screens there are now, and a stop for the pointer where one screen ends and the next begins.

use winit::event_loop::ActiveEventLoop;

use crate::shell::Area;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// As `screen_name` has it.
    pub name: String,
    pub area: Area,
    pub scale: f64,
}

impl Screen {
    pub fn has(&self, (x, y): (f64, f64)) -> bool {
        self.area.meets(&Area { x: x as i32, y: y as i32, w: 1, h: 1 })
    }
}

/// All of them, the main one first; one that shows the same as another is left out.
pub fn all(el: &ActiveEventLoop) -> Vec<Screen> {
    let main = el.primary_monitor().or_else(|| el.available_monitors().next());
    let known = main.into_iter().chain(el.available_monitors()).map(|m| {
        let (p, s) = (m.position(), m.size());
        Screen { name: super::screen_name(&m), area: Area { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }, scale: m.scale_factor() }
    });
    // (on Linux winit does not hear of every change, and goes on with what it once saw)
    #[cfg(unix)]
    let known = super::linux::screens(known.collect()).into_iter();
    different(known)
}

/// The one the notch belongs to: the computer's own, which other screens are only connected to. Without one
/// (it may be off, with the lid closed) the main one.
pub fn own(all: &[Screen]) -> Option<&Screen> {
    // (as Linux calls them)
    let built_in = |s: &&Screen| ["eDP", "LVDS", "DSI"].iter().any(|n| s.name.starts_with(n));
    all.iter().find(built_in).or(all.first())
}

fn different(all: impl Iterator<Item = Screen>) -> Vec<Screen> {
    all.fold(Vec::new(), |mut all, s| {
        if s.area.w > 0 && !all.iter().any(|o| o.area == s.area) {
            all.push(s);
        }
        all
    })
}

/// What the system says now (name, place, whether it is the main one), with what winit knew of it.
#[cfg_attr(windows, allow(dead_code))]
pub(super) fn with_known(now: Vec<(String, Area, bool)>, known: &[Screen]) -> Vec<Screen> {
    let usual = known.first().map_or(1.0, |k| k.scale);
    let main = now.iter().position(|n| n.2).or_else(|| now.iter().position(|n| known.first().is_some_and(|k| k.name == n.0))).unwrap_or(0);
    let mut all: Vec<Screen> = now.into_iter().map(|(name, area, _)| {
        let scale = known.iter().find(|k| k.name == name).map_or(usual, |k| k.scale);
        Screen { name, area, scale }
    }).collect();
    if main < all.len() {
        all[..=main].rotate_right(1);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Area {
        Area { x, y, w: 1920, h: 1080 }
    }

    #[test]
    fn the_notch_is_on_the_computers_own_screen() {
        let s = |name: &str, y| Screen { name: name.into(), area: at(0, y), scale: 1.0 };
        let all = [s("HDMI-1", 0), s("eDP-1", 1080)];
        assert_eq!(own(&all).map(|s| s.name.as_str()), Some("eDP-1"), "though another is the main one");
        assert_eq!(own(&all[..1]).map(|s| s.name.as_str()), Some("HDMI-1"), "the lid is closed");
        assert_eq!(own(&[s("DP-1", 0), s("DP-2", 1080)]).map(|s| s.name.as_str()), Some("DP-1"));
        assert!(own(&[]).is_none());
    }

    #[test]
    fn what_the_system_says_counts() {
        // both were at the same place when the app started, as they are while one logs in
        let known = [Screen { name: "HDMI-1".into(), area: at(0, 0), scale: 1.25 }, Screen { name: "eDP-1".into(), area: at(0, 0), scale: 1.5 }];
        assert_eq!(different(known.iter().cloned()).len(), 1);
        let now = |main| vec![("eDP-1".to_string(), at(0, 1080), main), ("HDMI-1".to_string(), at(0, 0), false), ("DP-2".to_string(), at(1920, 0), false)];
        let names = |all: &[Screen]| all.iter().map(|s| (s.name.clone(), s.area.x, s.area.y, s.scale)).collect::<Vec<_>>();
        let all = different(with_known(now(false), &known).into_iter());
        assert_eq!(names(&all), [("HDMI-1".into(), 0, 0, 1.25), ("eDP-1".into(), 0, 1080, 1.5), ("DP-2".into(), 1920, 0, 1.25)]);
        assert_eq!(with_known(now(true), &known)[0].name, "eDP-1");
        assert!(with_known(Vec::new(), &known).is_empty());
        assert!(all[1].has((5.0, 1080.0)) && !all[1].has((5.0, 1079.0)));
    }
}
