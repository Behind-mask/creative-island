//! Agents that write code, in the pill and on their page.

use super::tests::*;
use super::*;
use crate::agents::tests::{heard, question};
use crate::agents::{Verdict, WAIT};
use crate::i18n;
use serde_json::{json, Value};
use std::sync::mpsc::Receiver;

/// As the app is once someone has connected an agent.
fn run() -> Run {
    let mut r = Run::new(Island::new());
    r.i.arrange_pages(&[], &[], "");
    r
}

fn tell(r: &mut Run, event: &str, more: Value) -> bool {
    r.i.agent(heard(event, more), &mut r.text)
}

fn ask(r: &mut Run, id: u64, tool: &str, input: Value) -> Receiver<Verdict> {
    let (h, rx) = question(id, tool, input);
    assert!(r.i.agent(h, &mut r.text));
    rx
}

fn has(r: &Run, key: &str) -> bool {
    r.i.hits.iter().any(|h| h.label == i18n::t(key))
}

#[test]
fn a_command_is_allowed_in_the_pill() {
    for (key, v) in [("agents.allow", Verdict::Allow), ("agents.deny", Verdict::Deny)] {
        let mut r = run();
        let rx = ask(&mut r, 1, "Bash", json!({"command": "cargo test"}));
        r.ms(300);
        assert_eq!(r.i.content, Some(Mode::Event));
        r.press(i18n::t(key));
        assert!(rx.try_recv().is_err(), "a click that was on its way already");
        r.ms(1000);
        r.press(i18n::t(key));
        assert_eq!(rx.try_recv(), Ok(v));
        r.ms(500);
        assert!(r.i.event.is_none());
    }
}

#[test]
fn what_does_not_fit_is_read_on_the_page() {
    let mut r = run();
    let rx = ask(&mut r, 1, "Bash", json!({"command": "one\ntwo\nthree\nfour\nfive\nrm -r /"}));
    r.ms(1000);
    assert!(!has(&r, "agents.allow") && !has(&r, "agents.always") && has(&r, "agents.deny"));
    r.press(i18n::t("notify.open"));
    r.ms(1000);
    assert_eq!((r.i.page, r.i.content), (PageId::Agents, Some(Mode::Open)));
    r.press(i18n::t("agents.allow"));
    assert_eq!(rx.try_recv(), Ok(Verdict::Allow));
}

#[test]
fn a_question_goes_when_its_time_is_over() {
    let mut r = run();
    let rx = ask(&mut r, 1, "Bash", json!({"command": "ls"}));
    r.ms(500);
    r.t += WAIT;
    r.ms(500);
    assert!(rx.recv().is_err() && r.i.event.is_none() && r.i.asked.is_empty());
}

#[test]
fn one_question_after_the_other() {
    let mut r = run();
    let (a, b) = (ask(&mut r, 1, "Bash", json!({"command": "one"})), ask(&mut r, 2, "Bash", json!({"command": "two"})));
    r.ms(1000);
    r.press(i18n::t("agents.allow"));
    r.ms(100);
    r.press(i18n::t("agents.allow")); // (a double click must not say yes to the next one)
    assert_eq!((a.try_recv(), b.try_recv().is_err()), (Ok(Verdict::Allow), true));
    r.ms(1000);
    r.press(i18n::t("agents.deny"));
    assert_eq!(b.try_recv(), Ok(Verdict::Deny));
}

#[test]
fn always_is_told_to_the_app() {
    let mut r = run();
    let rx = ask(&mut r, 1, "Bash", json!({"command": "cargo test", "description": "Test"}));
    r.ms(300);
    let at = |r: &Run| {
        let b = r.i.hits.iter().find(|h| h.label == i18n::t("agents.always")).unwrap().rect;
        (b.x + b.w / 2.0, b.y + b.h / 2.0)
    };
    let (x, y) = at(&r);
    assert!(r.i.click(x, y, false).is_none(), "a click that was on its way already");
    r.ms(1000);
    let (x, y) = at(&r);
    let Some(Outcome::AllowAlways(a)) = r.i.click(x, y, false) else { panic!() };
    assert_eq!((a.command.as_str(), a.folder.as_str(), rx.try_recv()), ("cargo test", "/home/me/garden", Ok(Verdict::Allow)));
    // (from now on nobody is asked)
    let (h, rx) = question(2, "Bash", json!({"command": "cargo test"}));
    assert!(!r.i.agent(h, &mut r.text));
    r.ms(500);
    assert!(rx.try_recv() == Ok(Verdict::Allow) && r.i.event.is_none());
    // a change to a file is asked about each time
    let _rx = ask(&mut r, 3, "Edit", json!({"file_path": "a", "old_string": "b", "new_string": "c"}));
    r.ms(1000);
    assert!(has(&r, "agents.allow") && !has(&r, "agents.always"));
}

#[test]
fn its_clock_goes_on_in_the_closed_pill() {
    let mut r = run();
    r.ms(500);
    assert_ne!(r.i.content, Some(Mode::Live));
    tell(&mut r, "UserPromptSubmit", json!({"prompt": "Go"}));
    r.ms(500);
    assert_eq!(r.i.content, Some(Mode::Live));
    // once a second, not more often
    let mut frames = 0;
    for _ in 0..500 {
        r.t += Duration::from_millis(16);
        frames += r.step().redraw as u32;
    }
    assert!((7..=9).contains(&frames), "{frames}");
    r.i.open_last_page = false;
    r.i.open();
    assert_eq!(r.i.page, PageId::Agents);
    r.i.expanded = false;
    tell(&mut r, "Stop", json!({}));
    r.ms(500);
    assert!(r.i.content != Some(Mode::Live) || r.i.mode != Some(Mode::Live));
}

#[test]
fn being_done_opens_its_page() {
    let mut r = run();
    tell(&mut r, "UserPromptSubmit", json!({"prompt": "Go"}));
    r.t += Duration::from_secs(20);
    r.ms(100);
    assert!(tell(&mut r, "Stop", json!({"last_assistant_message": "Gone."})));
    r.ms(800);
    assert_eq!(r.i.mode, Some(Mode::Event));
    let (x, y, w, h, _) = r.i.pill_rect();
    r.i.set_pointer(Some((x + w / 2.0, y + h / 2.0)), r.t);
    r.i.click(x + w / 2.0, y + h / 2.0, false);
    r.ms(800);
    assert_eq!((r.i.page, r.i.content), (PageId::Agents, Some(Mode::Open)));
}

#[test]
fn being_done_is_old_news_after_the_next_prompt() {
    let mut r = run();
    tell(&mut r, "UserPromptSubmit", json!({"prompt": "Go"}));
    r.t += Duration::from_secs(20);
    r.ms(100);
    tell(&mut r, "Stop", json!({}));
    r.ms(800);
    assert_eq!(r.i.mode, Some(Mode::Event));
    tell(&mut r, "UserPromptSubmit", json!({"prompt": "More"}));
    r.ms(800);
    assert_eq!(r.i.mode, Some(Mode::Live));
}

/// Every state of the page and its messages.
fn tour(r: &mut Run, look: &mut dyn FnMut(&mut Run, &str)) {
    r.open();
    r.i.go(PageId::Agents);
    r.ms(600);
    look(r, "none");
    let step = |r: &mut Run, i: u32, name: &str, input: Value, end: Option<Value>| {
        let mut v = json!({"tool_use_id": i.to_string(), "tool_name": name, "tool_input": input});
        tell(r, "PreToolUse", v.clone());
        if let Some(e) = end {
            v["tool_response"] = e;
            tell(r, "PostToolUse", v);
        }
    };
    tell(r, "UserPromptSubmit", json!({"prompt": "Garden: make the roses grow in the shade as well"}));
    step(r, 1, "Read", json!({"file_path": "Garden/roses.rs"}), Some(json!({})));
    step(r, 2, "Grep", json!({"pattern": "Garden shade"}), Some(json!({})));
    let mut other = heard("UserPromptSubmit", json!({"prompt": "Garden"}));
    (other.session, other.place, other.tool) = ("codex:two".into(), "island".into(), crate::agents::Tool::Codex);
    r.i.agent(other, &mut r.text);
    tell(r, "PreToolUse", json!({"tool_use_id": "0", "tool_name": "TodoWrite", "tool_input": {}}));
    r.i.expanded = false;
    r.t += Duration::from_secs(74);
    r.ms(800);
    look(r, "pill-works");
    r.i.open_on(PageId::Agents);
    r.ms(800);
    look(r, "reads");
    let edit = json!({"file_path": "src/Garden-roses.ts", "old_string": "Garden sun", "new_string": "Garden shade"});
    let lines = ["   const bed = beds.find((b) => b.id === id); // Garden", "   if (!bed) return null;", "-  return bed.light > 6 ? \"grows\" : \"waits\";", "+  const enough = bed.shade ? 3 : 6;", "+  return bed.light > enough ? \"grows\" : \"waits\";", " }", " ", " export function water(litres = 10) {"];
    step(r, 3, "Edit", edit.clone(), Some(json!({"structuredPatch": [{"oldStart": 41, "newStart": 41, "lines": lines}]})));
    r.ms(300);
    look(r, "edits");
    step(r, 4, "Bash", json!({"command": "npm test -- Garden-roses.test.ts"}), None);
    r.ms(300);
    look(r, "runs");
    r.i.act(Action::Agents(pages::agents::Do::Steps));
    r.ms(300);
    look(r, "steps");
    r.i.act(Action::Agents(pages::agents::Do::Steps));
    let _a = ask(r, 1, "Edit", json!({"file_path": "Garden/roses.rs", "old_string": "Garden sun", "new_string": "Garden shade\nGarden water\nGarden 3\nGarden 4\nGarden 5\nGarden 6\nGarden 7"}));
    r.ms(600);
    look(r, "asks-edit");
    r.i.expanded = false;
    r.ms(800);
    look(r, "pill-asks-long");
    r.i.cx.agents.asks.clear();
    let _b = ask(r, 2, "Bash", json!({"command": "npm install garden", "description": "Garden tools"}));
    r.ms(800);
    look(r, "pill-asks");
    r.i.open_on(PageId::Agents);
    r.ms(800);
    look(r, "asks");
    r.i.cx.agents.asks.clear();
    let _c = ask(r, 3, "Write", json!({"file_path": "Garden", "content": "Garden\n".repeat(9000)}));
    r.ms(800);
    look(r, "too-long");
    r.i.cx.agents.asks.clear();
    r.i.expanded = false;
    r.ms(500);
    let (h, _rx) = question(9, "AskUserQuestion", json!({}));
    r.i.agent(h, &mut r.text);
    r.ms(800);
    look(r, "pill-question");
    r.i.event = None;
    r.ms(300);
    tell(r, "Stop", json!({"last_assistant_message": "Garden done: the roses grow in the shade now, and all tests pass."}));
    r.ms(800);
    look(r, "pill-done");
    r.i.event = None;
    r.i.waiting.clear();
    r.i.open_on(PageId::Agents);
    r.i.act(Action::Agents(pages::agents::Do::Choose("claude:one".into())));
    r.ms(800);
    look(r, "done");
}

#[test]
fn they_fit_in_every_language() {
    let mut wrong = Vec::new();
    for l in i18n::Lang::ALL {
        i18n::choose(l.code());
        let mut r = run();
        tour(&mut r, &mut |r, name| {
            for c in r.text.cut.drain(..).filter(|c| !c.contains("Garden")) {
                wrong.push(format!("{} {name}: {c}", l.code()));
            }
        });
    }
    i18n::choose("en");
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// UI_GALLERY=/some/folder cargo test agents_gallery -- --ignored
#[test]
#[ignore]
fn agents_gallery() {
    let Some(dir) = std::env::var_os("UI_GALLERY").map(std::path::PathBuf::from) else { return };
    // (all themes at once: they take a while)
    std::thread::scope(|threads| {
        for (tone, theme) in crate::ui::theme::all() {
            let dir = &dir;
            threads.spawn(move || {
                let mut r = run();
                r.i.set_theme(theme);
                tour(&mut r, &mut |r, name| {
                    let (w, h) = r.i.win;
                    let mut pm = Pixmap::new(w as u32 * 2, h as u32 * 2).unwrap();
                    pm.fill(tiny_skia::Color::from_rgba8(110, 130, 160, 255));
                    r.i.paint(&mut Painter::new(pm.as_mut(), 2.0, &mut r.text), true);
                    pm.save_png(dir.join(format!("agents-{name}-{tone}.png"))).unwrap();
                });
            });
        }
    });
}
