//! What `pactl -f json` prints.

use serde_json::Value;

use super::{Kind, Mix, Output, App};

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

/// `list sinks`, and the name of the default one.
pub fn outputs(json: &str, default: &str) -> Vec<Output> {
    let all: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    all.iter().filter(|s| !text(s, "name").is_empty()).map(|s| {
        let p = &s["properties"];
        let hint = format!("{} {} {}", text(p, "device.form_factor"), text(p, "device.icon_name"), text(s, "active_port")).to_lowercase();
        let kind = if ["headphone", "headset", "hands-free"].iter().any(|w| hint.contains(w)) {
            Kind::Headphones
        } else if hint.contains("hdmi") || hint.contains("displayport") || hint.contains("video-display") {
            Kind::Screen
        } else {
            Kind::Speaker
        };
        let name = text(s, "description");
        Output {
            id: text(s, "name").into(),
            name: if name.is_empty() { text(s, "name") } else { name }.into(),
            of: String::new(),
            kind,
            used: text(s, "name") == default.trim(),
        }
    }).collect()
}

/// The loudest channel, from "40%".
fn level(s: &Value) -> f32 {
    let percent = |c: &Value| text(c, "value_percent").trim_end_matches('%').trim().parse::<f32>().ok();
    s["volume"].as_object().into_iter().flatten().filter_map(|(_, c)| percent(c)).fold(0.0, f32::max) / 100.0
}

/// What the streams of one program have in common.
fn program(s: &Value) -> String {
    let p = &s["properties"];
    ["application.process.binary", "application.id", "application.name"].iter().map(|k| text(p, k)).find(|t| !t.is_empty()).unwrap_or("?").to_string()
}

/// `list sink-inputs`.
pub fn apps(json: &str) -> Vec<App> {
    let all: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    let mut mix = Mix::default();
    for s in &all {
        let id = program(s);
        let name = || {
            let given = text(&s["properties"], "application.name");
            if given.is_empty() { id.clone() } else { given.to_string() }
        };
        mix.add(&id, name, level(s), s["mute"].as_bool().unwrap_or(false));
    }
    mix.done()
}

/// The numbers of a program's streams; of all of them without one.
pub fn streams(json: &str, of: Option<&str>) -> Vec<u64> {
    let all: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    all.iter().filter(|s| of.is_none_or(|id| program(s) == id)).filter_map(|s| s["index"].as_u64()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINKS: &str = r#"[
      {"index":52,"name":"alsa_output.pci.analog-stereo","description":"Built-in Audio","mute":false,"active_port":"analog-output-speaker","properties":{"device.icon_name":"audio-card-pci"}},
      {"index":60,"name":"bluez_output.1","description":"Studio Buds","mute":false,"properties":{"device.form_factor":"headset"}},
      {"index":61,"name":"alsa_output.hdmi","description":"","mute":true,"active_port":"hdmi-output-0","properties":{}}]"#;
    const INPUTS: &str = r#"[
      {"index":7,"mute":false,"volume":{"front-left":{"value":26214,"value_percent":"40%","db":"-23.88 dB"},"front-right":{"value":32768,"value_percent":"50%"}},"properties":{"application.name":"Firefox","application.process.binary":"firefox"}},
      {"index":8,"mute":true,"volume":{"mono":{"value_percent":"10%"}},"properties":{"application.name":"Firefox","application.process.binary":"firefox"}},
      {"index":9,"mute":true,"volume":{},"properties":{"application.name":"Clock"}}]"#;

    #[test]
    fn reads_the_outputs() {
        let all = outputs(SINKS, "bluez_output.1\n");
        assert_eq!(all.iter().map(|o| (o.name.as_str(), o.kind, o.used)).collect::<Vec<_>>(),
            [("Built-in Audio", Kind::Speaker, false), ("Studio Buds", Kind::Headphones, true), ("alsa_output.hdmi", Kind::Screen, false)]);
    }

    #[test]
    fn reads_the_programs() {
        let all = apps(INPUTS);
        assert_eq!(all.iter().map(|a| (a.name.as_str(), a.level, a.muted)).collect::<Vec<_>>(), [("Clock", 0.0, true), ("Firefox", 0.5, false)]);
        assert_eq!((streams(INPUTS, Some("firefox")), streams(INPUTS, None)), (vec![7, 8], vec![7, 8, 9]));
    }

    #[test]
    fn an_older_pactl_gives_nothing() {
        assert!(outputs("Sink #52\n", "x").is_empty() && apps("").is_empty() && streams("{}", None).is_empty());
    }
}
