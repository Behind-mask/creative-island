//! The card of `crate::card`, moved by Windows itself: DirectComposition is told once along which curves the
//! picture goes, and then does so with each picture of the screen, whatever this program does meanwhile.
//!
//! The pictures are those of layered windows of ours that nobody sees. That needs no graphics device of our
//! own, which would take some 40 MB.

use windows::core::Result;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionAnimation, IDCompositionDevice, IDCompositionEffectGroup, IDCompositionTarget, IDCompositionVisual,
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, DCOMPOSITION_BORDER_MODE_SOFT,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;

use super::*;
use crate::card::{Card, LASTS};
use crate::shell::Art;

/// A curve is made of so many parts.
const PARTS: usize = 21;
/// The plain part of a card has so many pixels in each direction, and is drawn out.
const PLAIN: i32 = 8;
/// Hardly anything: less than one step of the screen's brightness.
const FAINT: f32 = 0.0019;

/// What all cards need.
pub(super) struct Deck {
    device: IDCompositionDevice,
}

/// What one card is shown with: a window as large as all screens, and what is on it. The card has round
/// corners; on it is something plain, then the app, and before both the icon.
pub(super) struct Table {
    pub sky: Pane,
    _target: IDCompositionTarget,
    card: IDCompositionVisual,
    /// Plain and app together.
    body: IDCompositionVisual,
    /// Plain, app and icon, and the windows with their pictures.
    layers: [(IDCompositionVisual, Pane); 3],
    /// The corner of the sky.
    corner: (i32, i32),
}

pub(super) struct Played {
    pub table: Table,
    card: Card,
    /// When it was told to go there (as Windows counts), and whether it was at all.
    since: i64,
    sets_out: bool,
    /// How wide the pictures of app and icon are.
    wide: (f64, f64),
    /// Round corners of the window.
    round: f64,
    pub front: bool,
}

impl Deck {
    pub fn new() -> Result<Deck> {
        Ok(Deck { device: unsafe { DCompositionCreateDevice(None::<&IDXGIDevice>) }? })
    }

    /// Now, and how much of that is a second.
    fn time(&self) -> Result<(i64, f64)> {
        let s = unsafe { self.device.GetFrameStatistics() }?;
        Ok((s.currentTime, s.timeFrequency.max(1) as f64))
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
            let layers = [layer()?, layer()?, layer()?];
            card.AddVisual(&body, true, None)?;
            body.AddVisual(&layers[0].0, true, None)?;
            body.AddVisual(&layers[1].0, true, &layers[0].0)?;
            card.AddVisual(&layers[2].0, true, &body)?;
            Ok(Table { sky, _target: target, card, body, layers, corner: (0, 0) })
        }
    }

    /// The app on a table, at rest where it sets out. Nobody sees it yet: see `fade`. `wait`: until Windows has
    /// it ready.
    pub fn lay(&self, mut table: Table, shot: &Shot, icon: Area, art: Option<&Art>, way: Way, wait: bool) -> Result<Played> {
        let all = all_screens();
        table.corner = (all.x, all.y);
        table.sky.lie(all);
        let show = |i: usize, c: &Canvas| {
            let (w, h) = (c.size.0 as i32, c.size.1 as i32);
            table.layers[i].1.picture(c, Area { x: all.x, y: all.y, w, h }, None);
            table.layers[i].1.appear();
        };
        // (where the card is higher than the app: as that is at its lower edge)
        let below = shot.canvas.picture().and_then(|p| p.pixel(p.width() / 2, p.height().saturating_sub(3)));
        let mut plain = Canvas::new(PLAIN, PLAIN).ok_or_else(windows::core::Error::from_thread)?;
        let colour = below.map_or([40, 36, 36, 255], |c| [c.red(), c.green(), c.blue(), 255]);
        plain.bytes().as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = colour);
        show(0, &plain);
        show(1, &shot.canvas);
        let mut icon_wide = 1.0;
        let face = art.map(Art::large).and_then(|a| {
            let mut c = Canvas::new(a.width() as i32, a.height() as i32)?;
            for (to, p) in c.bytes().as_chunks_mut::<4>().0.iter_mut().zip(a.data().as_chunks::<4>().0) {
                *to = [p[2], p[1], p[0], p[3]];
            }
            icon_wide = a.width() as f64;
            Some(c)
        });
        // (without one the card itself is all there is)
        show(2, &face.or_else(|| Canvas::new(1, 1)).ok_or_else(windows::core::Error::from_thread)?);
        let here = |a: Area| Rect::new((a.x - all.x) as f32, (a.y - all.y) as f32, a.w as f32, a.h as f32);
        let card = Card::rest(here(icon), here(shot.at), way == Way::In);
        let (since, _) = self.time()?;
        let played = Played { table, card, since, sets_out: false, wide: (shot.at.w.max(1) as f64, icon_wide), round: 8.0 * shot.point as f64, front: way == Way::Out };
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
            let put = |v: &IDCompositionVisual, size: &dyn Fn(f64) -> f64, x: &dyn Fn(f64) -> f64, y: &dyn Fn(f64) -> f64| -> Result<()> {
                let (scale, to) = (d.CreateScaleTransform()?, curve(size)?);
                scale.SetScaleX(&to)?;
                scale.SetScaleY(&to)?;
                v.SetTransform(&scale)?;
                v.SetOffsetX(&curve(x)?)?;
                v.SetOffsetY(&curve(y)?)
            };
            let far = |t: f64| { let (.., w, h) = c.at(t); w.max(h) * 2.0 };
            let [(plain, _), (app, _), (icon, _)] = &p.table.layers;
            put(plain, &|t| far(t) / PLAIN as f64, &|t| { let (x, _, w, _) = c.at(t); x + (w - far(t)) / 2.0 }, &|t| { let (_, y, _, h) = c.at(t); y + (h - far(t)) / 2.0 })?;
            put(app, &|t| c.at(t).2 / p.wide.0, &|t| c.at(t).0, &|t| c.at(t).1)?;
            put(icon, &|t| c.at(t).2 / p.wide.1, &|t| c.at(t).0, &|t| { let (_, y, w, h) = c.at(t); y + (h - w) / 2.0 })?;
            p.table.body.SetEffect(&seen(&|t| c.card_seen(t))?)?;
            icon.SetEffect(&seen(&|t| c.icon_seen(t))?)?;
            d.Commit()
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
        let front = p.card.is_front((now - p.since).max(0) as f64 / second);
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

impl Table {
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
