//! What kind of device it is, for its picture.

use crate::draw::Icon;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    Computer,
    Watch,
    Screen,
    Other,
}

impl Kind {
    pub fn icon(self) -> Icon {
        match self {
            Kind::Headphones => Icon::Headphones,
            Kind::Speaker => Icon::Speaker(2),
            Kind::Keyboard => Icon::Keyboard,
            Kind::Mouse => Icon::Mouse,
            Kind::Gamepad => Icon::Gamepad,
            Kind::Phone => Icon::Phone,
            Kind::Computer => Icon::Computer,
            Kind::Watch => Icon::Watch,
            Kind::Screen => Icon::Screen,
            Kind::Other => Icon::Bluetooth,
        }
    }

    /// From the "class of device" of classic Bluetooth: major and minor part.
    pub fn of_class(major: u32, minor: u32) -> Kind {
        match (major, minor) {
            (1, _) => Kind::Computer,
            (2, _) => Kind::Phone,
            (4, 1 | 2 | 6) => Kind::Headphones,
            (4, 5 | 7 | 8 | 10) => Kind::Speaker,
            (4, 9 | 14 | 15) => Kind::Screen,
            (4, _) => Kind::Speaker,
            (5, m) if m & 0x30 == 0x10 || m & 0x30 == 0x30 => Kind::Keyboard,
            (5, m) if m & 0x30 == 0x20 => Kind::Mouse,
            (5, m) if matches!(m & 0xf, 1 | 2) => Kind::Gamepad,
            (7, 1) => Kind::Watch,
            _ => Kind::Other,
        }
    }

    /// From the "appearance" of Bluetooth LE.
    pub fn of_appearance(a: u32) -> Kind {
        match (a >> 6, a & 0x3f) {
            (1, _) => Kind::Phone,
            (2, _) => Kind::Computer,
            (3, _) => Kind::Watch,
            (5, _) => Kind::Screen,
            (0xf, 1) => Kind::Keyboard,
            (0xf, 2) => Kind::Mouse,
            (0xf, 3 | 4) => Kind::Gamepad,
            (0x21, _) => Kind::Speaker,
            (0x25, _) => Kind::Headphones,
            _ => Kind::Other,
        }
    }

    /// From the name of an icon, as BlueZ gives it.
    #[cfg(any(unix, test))]
    pub fn of_icon(name: &str) -> Kind {
        match name {
            "audio-headphones" | "audio-headset" => Kind::Headphones,
            "audio-card" | "multimedia-player" => Kind::Speaker,
            "input-keyboard" => Kind::Keyboard,
            "input-mouse" | "input-tablet" => Kind::Mouse,
            "input-gaming" => Kind::Gamepad,
            "phone" => Kind::Phone,
            "computer" => Kind::Computer,
            "video-display" => Kind::Screen,
            _ => Kind::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        // (0x240404: a headset; 0x2540: a keyboard; 0x2580: a mouse; 0x5a020c: a phone)
        let class = |c: u32| Kind::of_class(c >> 8 & 0x1f, c >> 2 & 0x3f);
        assert_eq!([class(0x240404), class(0x2540), class(0x2580), class(0x5a020c), class(0x2508), class(0)],
                   [Kind::Headphones, Kind::Keyboard, Kind::Mouse, Kind::Phone, Kind::Gamepad, Kind::Other]);
        assert_eq!([961, 962, 964, 192, 0x0941, 0].map(Kind::of_appearance),
                   [Kind::Keyboard, Kind::Mouse, Kind::Gamepad, Kind::Watch, Kind::Headphones, Kind::Other]);
        assert_eq!((Kind::of_icon("audio-headset"), Kind::of_icon("x")), (Kind::Headphones, Kind::Other));
    }
}
