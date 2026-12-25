//! Which tiles the Control Center has, how large each is, and where that puts them.
//!
//! They stand in one order. Each takes the first free place in it, from the left and from above:
//! so there are never holes one has to fill, and all that is kept is the order and the sizes.

pub const COLUMNS: usize = 8;
pub const ROWS: usize = 5;

/// In cells: across and down.
pub type Size = (u8, u8);
pub type Cell = (u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Wifi,
    Bluetooth,
    Media,
    /// The brightness of one screen.
    Screen(u8),
    Volume,
    Airplane,
    Quiet,
    Night,
    Saver,
    Hotspot,
    Dark,
    Cast,
    Project,
    Mic,
    Capture,
    Lock,
    Sleep,
    Power,
    Captions,
    Access,
    NearShare,
    Vpn,
    Mirror,
    Colour,
    Phone,
    Cellular,
    Rotation,
    CameraFx,
    Speed,
}

const SWITCH: &[Size] = &[(1, 1), (2, 1)];
const LIST: &[Size] = &[(1, 1), (2, 1), (2, 2)];
const LEVEL: &[Size] = &[(1, 2), (1, 3), (2, 1), (4, 1)];

impl Tile {
    /// All there are, in the order in which they are offered.
    pub const ALL: [Tile; 31] = [
        Tile::Wifi, Tile::Bluetooth, Tile::Media, Tile::Screen(0), Tile::Screen(1), Tile::Screen(2), Tile::Volume, Tile::Airplane, Tile::Quiet,
        Tile::Night, Tile::Saver, Tile::Hotspot, Tile::Dark, Tile::Cast, Tile::Project, Tile::Mic, Tile::Capture, Tile::Lock, Tile::Sleep,
        Tile::Power, Tile::Captions, Tile::Access, Tile::NearShare, Tile::Vpn, Tile::Mirror, Tile::Colour, Tile::Phone, Tile::Cellular,
        Tile::Rotation, Tile::CameraFx, Tile::Speed,
    ];

    /// Its name in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Tile::Wifi => "wifi",
            Tile::Bluetooth => "bluetooth",
            Tile::Media => "media",
            Tile::Screen(0) => "brightness",
            Tile::Screen(1) => "brightness2",
            Tile::Screen(_) => "brightness3",
            Tile::Volume => "volume",
            Tile::Airplane => "airplane",
            Tile::Quiet => "quiet",
            Tile::Night => "night_light",
            Tile::Saver => "energy_saver",
            Tile::Hotspot => "hotspot",
            Tile::Dark => "dark_mode",
            Tile::Cast => "cast",
            Tile::Project => "project",
            Tile::Mic => "microphone",
            Tile::Capture => "screenshot",
            Tile::Lock => "lock",
            Tile::Sleep => "sleep",
            Tile::Power => "power_mode",
            Tile::Captions => "live_captions",
            Tile::Access => "accessibility",
            Tile::NearShare => "nearby_sharing",
            Tile::Vpn => "vpn",
            Tile::Mirror => "mirror",
            Tile::Colour => "colour",
            Tile::Phone => "phone",
            Tile::Cellular => "cellular",
            Tile::Rotation => "rotation_lock",
            Tile::CameraFx => "camera_effects",
            Tile::Speed => "speed_test",
        }
    }

    /// The sizes it can have; the first one is what it gets when it is added.
    pub fn sizes(self) -> &'static [Size] {
        match self {
            Tile::Wifi | Tile::Bluetooth => LIST,
            Tile::Media => &[(2, 2), (4, 1)],
            Tile::Screen(_) | Tile::Volume => LEVEL,
            _ => SWITCH,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub tile: Tile,
    pub size: Size,
}

/// As it is until someone changes it.
pub fn usual() -> Vec<Placed> {
    let of = |tile: Tile| {
        let size = match tile {
            Tile::Wifi | Tile::Bluetooth => (2, 1),
            t => t.sizes()[0],
        };
        Placed { tile, size }
    };
    // (four rows; the rest is for whoever wants it)
    Tile::ALL.into_iter().filter(|t| !matches!(t, Tile::CameraFx | Tile::Speed)).map(of).collect()
}

/// From the settings. What it does not know belongs to a newer version.
pub fn read(saved: &[String]) -> Vec<Placed> {
    if saved.is_empty() {
        return usual();
    }
    let mut all: Vec<Placed> = Vec::new();
    for s in saved {
        let (key, size) = s.split_once(' ').unwrap_or((s, ""));
        let Some(tile) = Tile::ALL.into_iter().find(|t| t.key() == key) else { continue };
        if all.iter().any(|p| p.tile == tile) {
            continue;
        }
        let size = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        all.push(Placed { tile, size: size.filter(|s| tile.sizes().contains(s)).unwrap_or(tile.sizes()[0]) });
    }
    all
}

/// For the settings.
pub fn write(all: &[Placed]) -> Vec<String> {
    if all.is_empty() {
        return vec!["none".into()]; // (an empty list means the usual ones)
    }
    all.iter().map(|p| format!("{} {}x{}", p.tile.key(), p.size.0, p.size.1)).collect()
}

/// The place of each; None: there is no room left for it.
pub fn pack(all: impl IntoIterator<Item = Size>) -> Vec<Option<Cell>> {
    let mut taken = [0u16; ROWS]; // a bit for each column
    all.into_iter().map(|(w, h)| {
        let wide = (1u16 << w) - 1;
        for y in 0..(ROWS + 1).saturating_sub(h as usize) {
            for x in 0..(COLUMNS + 1).saturating_sub(w as usize) {
                let rows = &mut taken[y..y + h as usize];
                if rows.iter().all(|r| r & wide << x == 0) {
                    rows.iter_mut().for_each(|r| *r |= wide << x);
                    return Some((x as u8, y as u8));
                }
            }
        }
        None
    }).collect()
}

/// How many of them there is no room for: more than were there when they were arranged, say because
/// a second screen is back.
pub fn left_over(all: &[Placed]) -> usize {
    pack(all.iter().map(|p| p.size)).iter().filter(|c| c.is_none()).count()
}

/// How many rows they take.
pub fn rows(all: &[Placed]) -> usize {
    let at = pack(all.iter().map(|p| p.size));
    at.iter().zip(all).filter_map(|(c, p)| Some(c.as_ref()?.1 as usize + p.size.1 as usize)).max().unwrap_or(0)
}

/// Where in the order something of this size has to stand to be as near as possible to `middle` (in
/// cells). `now`: where it stands already, which it only leaves for something clearly better.
pub fn nearest(others: &[Placed], one: Placed, middle: (f32, f32), now: Option<usize>) -> Option<usize> {
    const BETTER: f32 = 0.2;
    let mut best: Option<(usize, f32, usize)> = None;
    for i in 0..=others.len() {
        let mut all = others.to_vec();
        all.insert(i, one);
        let at = pack(all.iter().map(|p| p.size));
        let Some((x, y)) = at[i] else { continue };
        // (it pushes out as few as it can)
        let out = at.iter().filter(|c| c.is_none()).count();
        let far = (x as f32 + one.size.0 as f32 / 2.0 - middle.0).hypot(y as f32 + one.size.1 as f32 / 2.0 - middle.1);
        let far = if now == Some(i) { far - BETTER } else { far };
        if best.is_none_or(|(o, b, _)| out < o || out == o && far < b - 0.001) {
            best = Some((out, far, i));
        }
    }
    best.map(|(.., i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(tile: Tile, size: Size) -> Placed {
        Placed { tile, size }
    }

    #[test]
    fn saved_and_read_again() {
        let all = usual();
        assert_eq!(read(&write(&all)), all);
        assert_eq!(read(&[]), all);
        assert_eq!(read(&write(&[])), [], "someone wants none");
        let s = ["wifi 2x2", "jetpack 9x9", "lock 7x7", "lock 2x1", "volume", "sleep x"].map(String::from);
        assert_eq!(read(&s), [one(Tile::Wifi, (2, 2)), one(Tile::Lock, (1, 1)), one(Tile::Volume, (1, 2)), one(Tile::Sleep, (1, 1))]);
        for (i, t) in Tile::ALL.into_iter().enumerate() {
            assert!(Tile::ALL.iter().position(|o| o.key() == t.key()) == Some(i) && !t.sizes().is_empty());
        }
    }

    #[test]
    fn each_takes_the_first_free_place() {
        let at = pack([(2, 1), (2, 1), (2, 2), (1, 2), (1, 2), (1, 1), (4, 1)]);
        assert_eq!(at, [(0, 0), (2, 0), (4, 0), (6, 0), (7, 0), (0, 1), (0, 2)].map(Some));
        // no more than there is room for, and never one on another
        let all = vec![(2, 2); 14];
        let at = pack(all.clone());
        assert_eq!(at.iter().flatten().count(), 8);
        let mut cells = std::collections::HashSet::new();
        for (x, y) in at.into_iter().flatten() {
            for c in 0..4 {
                assert!(cells.insert((x + c % 2, y + c / 2)));
            }
        }
    }

    #[test]
    fn the_usual_ones_fit() {
        // a computer with one screen, no SIM card and no sensor for turning
        let here: Vec<Placed> = usual().into_iter().filter(|p| !matches!(p.tile, Tile::Screen(1 | 2) | Tile::Cellular | Tile::Rotation)).collect();
        assert_eq!(left_over(&here), 0);
        assert_eq!(rows(&here), 4);
        assert_eq!(left_over(&usual()), 0, "and one that has everything");
    }

    #[test]
    fn goes_where_it_is_held() {
        let others = [one(Tile::Wifi, (2, 1)), one(Tile::Bluetooth, (2, 1)), one(Tile::Media, (2, 2)), one(Tile::Lock, (1, 1)), one(Tile::Sleep, (1, 1))];
        let small = one(Tile::Dark, (1, 1));
        assert_eq!(nearest(&others, small, (0.5, 0.5), None), Some(0));
        assert_eq!(nearest(&others, small, (7.5, 0.5), None), Some(4), "after the first that still leaves room there");
        // a little to the side is not worth a jump, back and forth
        let i = nearest(&others, small, (0.5, 0.5), None).unwrap();
        for x in 0..12 {
            let _ = nearest(&others, small, (0.5 + x as f32 * 0.04, 0.5), Some(i)).filter(|n| *n == i).unwrap();
        }
        // full: it still gets a place, and pushes out no more than one
        let full = vec![one(Tile::Media, (4, 1)); 10];
        let i = nearest(&full, small, (1.0, 1.0), None).unwrap();
        let mut all = full.clone();
        all.insert(i, small);
        assert_eq!(left_over(&all), 1);
    }
}
