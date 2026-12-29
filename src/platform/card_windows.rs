//! The card of `crate::card`, moved by Windows itself: DirectComposition is told once along which curves the
//! picture goes, and then does so with each picture of the screen, whatever this program does meanwhile.
//!
//! The pictures are those of layered windows of ours that nobody sees. That needs no graphics device of our
//! own, which would take some 40 MB.

use windows::core::Result;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionAnimation, IDCompositionDevice, IDCompositionEffect, IDCompositionEffectGroup, IDCompositionTarget, IDCompositionVisual,
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, DCOMPOSITION_BORDER_MODE_SOFT,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

use super::*;
use crate::card::{plate, Card, LASTS};
use crate::launch::{FADES, SWAPS};
use crate::shell::Art;

/// A curve is made of so many parts.
const PARTS: usize = 21;
/// The plain part of a card has so many pixels in each direction, and is drawn out.
const PLAIN: i32 = 8;
/// Hardly anything: less than one step of the screen's brightness.
const FAINT: f32 = 0.0019;

/// What a card shows of the app.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Shows {
    /// Its picture is there, or comes on the way (see `Table::fill`).
    Now,
    Later,
    /// Its program only starts: a plain card with the icon, until `show_app`.
    Icon,
}

/// What all cards need.
pub(super) struct Deck {
    device: IDCompositionDevice,
}

/// What one card is shown with: a window as large as all screens, and what is on it. The card has round
/// corners; on it is the icon's own colour, then the app, and before both the icon.
pub(super) struct Table {
    pub sky: Pane,
    _target: IDCompositionTarget,
    card: IDCompositionVisual,
    /// Plain and app together.
    body: IDCompositionVisual,
    /// Plain, app, the icon, and that as it is in the Dock, and the windows with their pictures.
    layers: [(IDCompositionVisual, Pane); 4],
    /// The corner of the sky.
    corner: (i32, i32),
}

pub(super) struct Played {
    pub table: Table,
    card: Card,
    /// When it was told to go there (as Windows counts), and whether it was at all.
    since: i64,
    sets_out: bool,
    /// How wide the pictures of the app and the two of the icon are, and how high the plain one.
    wide: [f64; 3],
    plain: f64,
    /// The icon is a plate that the card goes on with; else that appears around it.
    plated: bool,
    /// What the icon's picture has on it, of all of it: from where, and how much.
    part: Rect,
    /// Round corners of the window.
    round: f64,
    pub front: bool,
    /// Since when a card that waited shows the app.
    shown: Option<i64>,
}

impl Deck {
    pub fn new() -> Result<Deck> {
        Ok(Deck { device: unsafe { DCompositionCreateDevice(None::<&IDXGIDevice>) }? })
    }

    /// Whether what it was made with is still there: a driver may have started anew.
    pub fn works(&self) -> bool {
        #[cfg(test)]
        if super::BREAKS.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        unsafe { self.device.CheckDeviceState() }.is_ok_and(|b| b.as_bool()) && self.time().is_ok()
    }

    /// Now, and how much of that is a second.
    fn time(&self) -> Result<(i64, f64)> {
        let s = unsafe { self.device.GetFrameStatistics() }?;
        Ok((s.currentTime, s.timeFrequency.max(1) as f64))
    }

    /// When Windows made its last picture of the screen (seconds).
    #[cfg(test)]
    pub fn last_picture(&self) -> Result<f64> {
        let s = unsafe { self.device.GetFrameStatistics() }?;
        Ok(s.lastFrameTime as f64 / s.timeFrequency.max(1) as f64)
    }

    /// It takes a moment, so tables are kept.
    pub fn table(&self) -> Result<Table> {
        let none = || windows::core::Error::from_thread();
        unsafe {
            let sky = Pane::stage().ok_or_else(none)?;
            let target = self.device.CreateTargetForHwnd(sky.0, true)?;
            let (card, body) = (self.device.CreateVisual()?, self.device.CreateVisual()?);
            card.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            target.SetRoot(&card)?;
            let layer = || -> Result<(IDCompositionVisual, Pane)> {
                let (v, p) = (self.device.CreateVisual()?, Pane::sky().ok_or_else(none)?);
                p.cloak(true);
                v.SetContent(&self.device.CreateSurfaceFromHwnd(p.0)?)?;
                v.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                Ok((v, p))
            };
            let layers = [layer()?, layer()?, layer()?, layer()?];
            card.AddVisual(&body, true, None)?;
            body.AddVisual(&layers[0].0, true, None)?;
            body.AddVisual(&layers[1].0, true, &layers[0].0)?;
            card.AddVisual(&layers[2].0, true, &body)?;
            card.AddVisual(&layers[3].0, true, &layers[2].0)?;
            Ok(Table { sky, _target: target, card, body, layers, corner: (0, 0) })
        }
    }

    /// The app on a table, at rest where it sets out. Nobody sees it yet: see `fade`. `wait`: until Windows has
    /// it ready.
    pub fn lay(&self, mut table: Table, shot: &Shot, shows: Shows, icon: Area, art: Option<&Art>, way: Way, wait: bool) -> Result<Played> {
        let all = all_screens();
        table.corner = (all.x, all.y);
        table.sky.lie(all);
        let show = |i: usize, c: &Canvas| {
            let (w, h) = (c.size.0 as i32, c.size.1 as i32);
            table.layers[i].1.picture(c, Area { x: all.x, y: all.y, w, h }, None);
            table.layers[i].1.appear();
        };
        let none = windows::core::Error::from_thread;
        let made = art.map(|a| (a.large(), plate(a.large())));
        // (an icon with a shape of its own: what is around it is like the app)
        let below = shot.canvas.picture().filter(|_| shows == Shows::Now).and_then(|p| p.pixel(p.width() / 2, p.height().saturating_sub(3)));
        // (one that starts will most likely be as light as Windows is)
        let light = shows == Shows::Icon && crate::platform::is_dark() == Some(false);
        let below = below.map_or(if light { [243; 3] } else { [36, 36, 40] }, |c| [c.blue(), c.green(), c.red()]);
        let sides = made.as_ref().and_then(|(_, m)| m.sides.clone()).unwrap_or_else(|| vec![below]);
        let mut plain = Canvas::new(PLAIN, sides.len() as i32).ok_or_else(none)?;
        for (row, c) in plain.bytes().chunks_exact_mut(PLAIN as usize * 4).zip(&sides) {
            row.as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = [c[2], c[1], c[0], 255]);
        }
        show(0, &plain);
        show(1, &shot.canvas);
        // (only what is on it: the card has its size)
        let mut part = Rect::new(0.0, 0.0, 1.0, 1.0);
        let mut faces = [None, None];
        if let Some((all, m)) = &made {
            let (x, y, w, h) = m.part;
            let (aw, ah) = (all.width() as f32, all.height() as f32);
            part = Rect::new(x as f32 / aw, y as f32 / ah, w as f32 / aw, h as f32 / ah);
            let img = image::RgbaImage::from_raw(all.width(), all.height(), all.data().to_vec());
            let cut = img.map(|i| image::imageops::crop_imm(&i, x, y, w, h).to_image());
            let fine = cut.as_ref().map(|c| {
                let to = |n: f32, of: i32| ((n * of as f32).round() as u32).max(1);
                image::imageops::resize(c, to(part.w, icon.w), to(part.h, icon.h), image::imageops::FilterType::Triangle)
            });
            // (the card has its colour: where the large one ends is not to be seen)
            let soft = cut.map(|mut c| {
                if m.sides.is_some() {
                    let (w, h) = (c.width() as f32, c.height() as f32);
                    for (x, y, p) in c.enumerate_pixels_mut() {
                        let to_edge = (x as f32 + 0.5).min(w - x as f32 - 0.5) / w;
                        let to_edge = to_edge.min((y as f32 + 0.5).min(h - y as f32 - 0.5) / h);
                        // (round corners have an edge, too)
                        let (dx, dy) = ((x as f32 + 0.5) / w - 0.5, (y as f32 + 0.5) / h - 0.5);
                        let seen = ((to_edge - 0.03) / 0.06).min((0.5 - (dx.powi(4) + dy.powi(4)).powf(0.25) - 0.03) / 0.06).clamp(0.0, 1.0);
                        p.0 = p.0.map(|v| (v as f32 * seen) as u8);
                    }
                }
                c
            });
            faces = [soft, fine];
        }
        let mut wide = [shot.at.w.max(1) as f64, 1.0, 1.0];
        for (i, f) in faces.iter().enumerate() {
            let c = f.as_ref().and_then(|f| {
                let mut c = Canvas::new(f.width() as i32, f.height() as i32)?;
                for (to, p) in c.bytes().as_chunks_mut::<4>().0.iter_mut().zip(f.as_raw().as_chunks::<4>().0) {
                    *to = [p[2], p[1], p[0], p[3]];
                }
                Some(c)
            });
            // (without an icon the card itself is all there is)
            let c = c.or_else(|| Canvas::new(1, 1)).ok_or_else(none)?;
            wide[i + 1] = c.size.0 as f64;
            show(i + 2, &c);
        }
        let here = |a: Area| Rect::new((a.x - all.x) as f32, (a.y - all.y) as f32, a.w as f32, a.h as f32);
        let corner = made.as_ref().map_or(0.24, |m| m.1.corner) as f64;
        let on = |i: Rect| Rect::new(i.x + part.x * i.w, i.y + part.y * i.h, part.w * i.w, part.h * i.h);
        let icon = on(here(icon));
        let mut card = Card::rest(icon, here(shot.at), corner * icon.w as f64, way == Way::In);
        card.waits = shows == Shows::Icon;
        let (since, _) = self.time()?;
        let played = Played { table, card, since, sets_out: false, wide, plain: sides.len() as f64, plated: made.is_some_and(|m| m.1.sides.is_some()), part, round: 8.0 * shot.point as f64, front: way == Way::Out, shown: None };
        self.play(&played)?;
        // (Windows gets the pictures ready only when they are to be seen, and takes several pictures of the
        // screen for that: so it is shown already, too faint for anybody to see)
        self.fade(&played.table, FAINT)?;
        played.table.sky.show(&[], None);
        if wait {
            unsafe {
                self.device.WaitForCommitCompletion()?;
                let _ = DwmFlush();
            }
        }
        Ok(played)
    }

    /// Windows moves something along this from then on.
    fn curve(&self, from: i64, f: impl Fn(f64) -> f64) -> Result<IDCompositionAnimation> {
        const NEAR: f64 = 0.0004;
        let a = unsafe { self.device.CreateAnimation() }?;
        unsafe { a.SetAbsoluteBeginTime(from) }?;
        let part = LASTS.as_secs_f64() / PARTS as f64;
        let speed = |t: f64| {
            let (a, b) = ((t - NEAR).max(0.0), t + NEAR);
            (f(b) - f(a)) / (b - a)
        };
        for i in 0..PARTS {
            let t = i as f64 * part;
            let (p, q, v, w) = (f(t), f(t + part), speed(t), speed(t + part));
            let (square, cube) = ((3.0 * (q - p) / part - 2.0 * v - w) / part, (2.0 * (p - q) / part + v + w) / (part * part));
            unsafe { a.AddCubic(t, p as f32, v as f32, square as f32, cube as f32) }?;
        }
        unsafe { a.End(LASTS.as_secs_f64(), f(LASTS.as_secs_f64()) as f32) }?;
        Ok(a)
    }

    /// Hand the way of a card over to Windows.
    fn play(&self, p: &Played) -> Result<()> {
        let (c, d, from) = (&p.card, &self.device, p.since);
        let curve = |f: &dyn Fn(f64) -> f64| self.curve(from, f);
        let seen = |f: &dyn Fn(f64) -> f64| -> Result<IDCompositionEffectGroup> {
            let e = unsafe { d.CreateEffectGroup() }?;
            unsafe { e.SetOpacity(&curve(f)?) }?;
            Ok(e)
        };
        unsafe {
            let clip = d.CreateRectangleClip()?;
            clip.SetLeft(&curve(&|t| c.at(t).0)?)?;
            clip.SetTop(&curve(&|t| c.at(t).1)?)?;
            clip.SetRight(&curve(&|t| c.at(t).0 + c.at(t).2)?)?;
            clip.SetBottom(&curve(&|t| c.at(t).1 + c.at(t).3)?)?;
            let r = curve(&|t| c.round(t, p.round))?;
            clip.SetTopLeftRadiusX(&r)?;
            clip.SetTopLeftRadiusY(&r)?;
            clip.SetTopRightRadiusX(&r)?;
            clip.SetTopRightRadiusY(&r)?;
            clip.SetBottomLeftRadiusX(&r)?;
            clip.SetBottomLeftRadiusY(&r)?;
            clip.SetBottomRightRadiusX(&r)?;
            clip.SetBottomRightRadiusY(&r)?;
            p.table.card.SetClip(&clip)?;
            // (each as wide as the card: the app from its upper edge on, the icon in its middle. What is plain
            // reaches far beyond it)
            type Way<'a> = &'a dyn Fn(f64) -> f64;
            let put = |v: &IDCompositionVisual, (wide, high): (Way, Way), x: Way, y: Way| -> Result<()> {
                let scale = d.CreateScaleTransform()?;
                scale.SetScaleX(&curve(wide)?)?;
                scale.SetScaleY(&curve(high)?)?;
                v.SetTransform(&scale)?;
                v.SetOffsetX(&curve(x)?)?;
                v.SetOffsetY(&curve(y)?)
            };
            // (the plain one is as high as the icon, with its colours, and goes on with the first and the last; and
            // far wider than the card)
            let far = |t: f64| c.at(t).2 * 2.0;
            let [(plain, _), (app, _), (icon, _), (fine, _)] = &p.table.layers;
            put(plain, (&|t| far(t) / PLAIN as f64, &|t| c.at(t).3 / p.plain), &|t| { let (x, _, w, _) = c.at(t); x + (w - far(t)) / 2.0 }, &|t| c.at(t).1)?;
            put(app, (&|t| c.at(t).2 / p.wide[0], &|t| c.at(t).2 / p.wide[0]), &|t| c.at(t).0, &|t| c.at(t).1)?;
            for (v, wide) in [(icon, p.wide[1]), (fine, p.wide[2])] {
                let size = |t: f64| c.icon_size(t) / wide;
                put(v, (&size, &size), &|t| { let (x, _, w, _) = c.at(t); x + (w - c.icon_size(t)) / 2.0 }, &|t| { let (_, y, _, h) = c.at(t); y + (h - c.icon_size(t)) / 2.0 })?;
            }
            if p.plated {
                p.table.body.SetEffect(None::<&IDCompositionEffect>)?;
            } else {
                p.table.body.SetEffect(&seen(&|t| c.card_seen(t))?)?;
            }
            // (the app comes on the icon's colour, and the icon goes. On one that waited that has a time of its own)
            let begins = p.shown.map_or(from, |s| s.max(from));
            let second = if p.shown.is_some() { self.time()?.1 } else { 1.0 };
            let (gone, old) = ((begins - from) as f64 / second, p.shown.map(|s| (begins - s) as f64 / second));
            let app_seen = |t: f64| match old {
                Some(old) => softly((t + old) / SWAPS.as_secs_f64()),
                None if c.waits => 0.0,
                None => 1.0 - c.icon_seen(t),
            };
            let left = |t: f64| if c.waits { 1.0 - app_seen(t) } else { 1.0 };
            let seen = |f: &dyn Fn(f64) -> f64| -> Result<IDCompositionEffectGroup> {
                let e = d.CreateEffectGroup()?;
                e.SetOpacity(&self.curve(begins, f)?)?;
                Ok(e)
            };
            app.SetEffect(&seen(&app_seen)?)?;
            icon.SetEffect(&seen(&|t| left(t) * c.icon_seen(t + gone))?)?;
            fine.SetEffect(&seen(&|t| left(t) * c.fine_seen(t + gone))?)?;
            d.Commit()
        }
    }

    /// Its icon is here now: before it sets out.
    pub fn aim(&self, p: &mut Played, icon: Area, app: Area, way: Way) -> Result<()> {
        p.card = p.card.aimed(p.icon(icon), p.table.on(app), way == Way::In);
        self.play(p)
    }

    /// How long ago it was told where to go (seconds), and what time it is.
    fn gone(&self, p: &Played) -> Result<(f64, i64)> {
        let (now, second) = self.time()?;
        Ok(((now - p.since).max(0) as f64 / second, now))
    }

    /// The window is here: the card goes on to there from where it is.
    pub fn send(&self, p: &mut Played, app: Area) -> Result<()> {
        let (t, now) = self.gone(p)?;
        p.card = p.card.sent(t, p.table.on(app), p.round);
        (p.since, p.sets_out) = (now, true);
        self.play(p)
    }

    /// Back into its icon, which is here now.
    pub fn call_back(&self, p: &mut Played, icon: Area) -> Result<()> {
        let (t, now) = self.gone(p)?;
        p.card = p.card.called_back(t, p.icon(icon), p.round);
        (p.since, p.sets_out) = (now, true);
        self.play(p)
    }

    /// The picture of the app is there: it takes the place of the plain card, wherever that is.
    pub fn show_app(&self, p: &mut Played, app: &Canvas) -> Result<()> {
        p.table.fill(app);
        p.wide[0] = app.size.0.max(1) as f64;
        p.shown = Some(self.time()?.0);
        self.play(p)
    }

    /// Where it is now on the desktop: left, upper edge, width and height.
    pub fn place(&self, p: &Played) -> Result<(f64, f64, f64, f64)> {
        let (x, y, w, h) = p.card.at(self.gone(p)?.0);
        Ok((x + p.table.corner.0 as f64, y + p.table.corner.1 as f64, w, h))
    }

    /// Windows lets it fade: see `launch::FADES`.
    pub fn vanish(&self, t: &Table) -> Result<()> {
        let from = self.time()?.0;
        unsafe {
            let e = self.device.CreateEffectGroup()?;
            e.SetOpacity(&self.curve(from, |t| 1.0 - softly(t / FADES.as_secs_f64()))?)?;
            t.card.SetEffect(&e)?;
            self.device.Commit()
        }
    }

    /// Whether the card goes the right way; it turns around when it does not. Returns whether it has to be put
    /// before the Dock now, or behind it.
    pub fn steer(&self, p: &mut Played, way: Way) -> Result<bool> {
        let (now, second) = self.time()?;
        let open = way == Way::Out;
        if !p.sets_out || p.card.open != open {
            p.card = p.card.go((now - p.since).max(0) as f64 / second, open);
            (p.since, p.sets_out) = (now, true);
            self.play(p)?;
        }
        // (one that opens and is behind it stays there, also when it is sent on to a larger window)
        let front = p.card.is_front((now - p.since).max(0) as f64 / second) && (p.front || !open);
        Ok(std::mem::replace(&mut p.front, front) != front)
    }

    /// Only so much of it is seen.
    pub fn fade(&self, t: &Table, seen: f32) -> Result<()> {
        unsafe {
            let e = self.device.CreateEffectGroup()?;
            e.SetOpacity2(seen)?;
            t.card.SetEffect(&e)?;
            self.device.Commit()
        }
    }
}

/// From 0 to 1, without a jolt at either end.
fn softly(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Played {
    /// It opens, and does not go back.
    pub fn is_open(&self) -> bool {
        self.card.open
    }

    /// The part of the icon that has something on it, as the card counts.
    fn icon(&self, a: Area) -> Rect {
        let i = self.table.on(a);
        Rect::new(i.x + self.part.x * i.w, i.y + self.part.y * i.h, self.part.w * i.w, self.part.h * i.h)
    }
}

impl Table {
    /// A place on the desktop, as it is on this.
    fn on(&self, a: Area) -> Rect {
        Rect::new((a.x - self.corner.0) as f32, (a.y - self.corner.1) as f32, a.w as f32, a.h as f32)
    }

    /// The picture of the app has come, perhaps while the card is on its way.
    pub fn fill(&self, app: &Canvas) {
        let (w, h) = (app.size.0 as i32, app.size.1 as i32);
        self.layers[1].1.picture(app, Area { x: self.corner.0, y: self.corner.1, w, h }, None);
    }

    /// Nobody sees it any more, and its pictures are given back.
    pub fn clear(&self) {
        self.sky.hide();
        for (_, p) in &self.layers {
            p.hide();
            if let Some(c) = Canvas::new(1, 1) {
                p.picture(&c, Area { x: self.corner.0, y: self.corner.1, w: 1, h: 1 }, None);
            }
        }
    }
}
