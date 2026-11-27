//! A phone's camera filming a laptop's code, for the scan path: a real sender frame placed with
//! perspective in a camera-size Y′CbCr picture, with lens blur, softer and weaker colour (a
//! Redmi K40's camera has about two fifths of the chroma of others), sensor noise, a rolling
//! shutter, a screen's few milliseconds over each frame change, and the blend of two frames
//! that an exposure spanning a frame change gives.
//!
//! Time is the screen's. The screen draws a new frame from its top row to its bottom one (a
//! panel refreshes row by row), and the camera exposes its rows one after another over its
//! readout; its own clock runs a little apart from the screen's ([`Lens::drift`]), so where a
//! frame change falls in its captures slides from one capture to the next, as between two real
//! clocks. With a readout of most of a camera frame and a sender as fast as the camera, every
//! capture then shows two sender frames, torn where the change crossed it.
//!
//! A camera can also do what the core asks of its exposure ([`Lens::steered`]): a new exposure
//! and gain take effect some captures after they are asked for ([`Lens::latency`]), each
//! capture reports the ones it was taken with, the picture is as bright as their product (and
//! clips), and its noise grows with the gain.
//!
//! It shows whether the scanner itself reads and keeps up with what such a camera would give
//! it. It is a simulation of the scanner's input, not evidence about a real lens.

#![allow(dead_code)]

use airkeys::AirkeysCore;
use airkeys::camera::{CameraAbilities, CameraControl, CameraExposure};
use airkeys::ops::{Action, RadioState};
use airkeys::plan::{ECC, MODE, QUIET};
use airkeys::runtime::{CameraFrame, CameraPlanes, Plane, PlaneAt, Update};
use airkeys::view::{ScanState, Screen};
use lumen::Renderer;
use lumen::scan::{apply_h, homography};
use lumen::transfer::{Sender, prepare};
use std::sync::Arc;
use std::time::Instant;

/// The camera and how it is held.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    /// The frame as the camera delivers it (landscape, as sensors are).
    pub width: usize,
    pub height: usize,
    /// The phone upright (the frame turned a quarter on the preview), or on its side.
    pub upright: bool,
    /// The share of the picture's limiting side the code (its quiet zone included) covers.
    pub fill: f64,
    /// Lens and demosaicing blur, in pixels (Gaussian sigma); colour twice as soft.
    pub blur: f64,
    /// Sensor noise (sigma, in levels of 255).
    pub noise: f64,
    /// Colour amplitude against an ideal camera.
    pub chroma: f64,
    /// Frames a second, and how long each row is exposed.
    pub fps: f64,
    pub exposure_ms: f64,
    /// Time from the sensor's first row to its last.
    pub readout_ms: f64,
    /// How much more often the camera takes a capture than its rate says, by the screen's
    /// clock (0.003: 0.3 % more often). Two clocks are never exactly alike: the phase between
    /// the camera's captures and the sender's frames slides by this share of a frame each
    /// capture. 0: they keep one phase.
    pub drift: f64,
    /// The camera does what the core asks of its exposure (`exposure_ms` is then its own, with
    /// automatic exposure), [`latency`](Self::latency) captures after it is asked; otherwise it
    /// keeps `exposure_ms` and a picture as bright as the code wants.
    pub steered: bool,
    /// Captures from a request to the first capture taken with it.
    pub latency: usize,
    /// A band across the middle of the picture, this share of its width (sensor columns),
    /// hidden by something dark in front of the code (a finger, a cable).
    pub cover: f64,
}

/// Exposure × gain (ns · ISO) at which a screen's white sits just under clipping, as the core
/// aims for: a Redmi K40 filming a laptop settled at 2 ms and about ISO 1400.
pub const RIGHT_PRODUCT: f64 = 2_000_000.0 * 1400.0;
/// What a camera's own exposure makes of a screen: half a stop brighter than that (its
/// brightest colours clip), at the camera's own exposure time.
pub const AUTO_PRODUCT: f64 = RIGHT_PRODUCT * 1.41;

/// What a Redmi K40 says it can do (Camera2, its main camera at 4000×2250).
pub const K40_ABILITIES: CameraAbilities = CameraAbilities {
    manual: true,
    iso_min: 50,
    iso_max: 3200,
    exposure_min_ns: 65_442,
    exposure_max_ns: 35_158_714_500,
    fps: 30,
    fast_fps: 0,
    ev_step: 1.0 / 6.0,
    ev_min: -24,
    ev_max: 24,
};

impl Lens {
    /// A Redmi K40 as far as is known: 30 frames a second, a rolling shutter of 32 ms (it
    /// reports a `SENSOR_ROLLING_SHUTTER_SKEW` of 32.7 ms at 4000×2250), weak colour, and a
    /// clock 0.3 % off the screen's (assumed: how far a K40's and a laptop's differ is not
    /// measured; 0.3 % slides the phase through a whole frame in 11 s); `exposure_ms` held
    /// short (Airkeys) or the camera's own (about 30 ms).
    pub fn k40(width: usize, height: usize, upright: bool, exposure_ms: f64) -> Lens {
        // frames at the sensor's own resolution (4000 wide) are a little softer per pixel than
        // the ISP's downscaled ones
        let blur = if width >= 3800 { 0.9 } else { 0.65 };
        Lens {
            width,
            height,
            upright,
            fill: 0.95,
            blur,
            noise: 3.0,
            chroma: 0.45,
            fps: 30.0,
            exposure_ms,
            readout_ms: 32.0,
            drift: 0.003,
            steered: false,
            // Lumen Code saw a K40 report a held exposure 11 frames after asking for it; a
            // camera's pipeline holds a few requests
            latency: 6,
            cover: 0.0,
        }
    }

    /// The upright picture's width and height.
    pub fn picture(&self) -> (f64, f64) {
        if self.upright {
            (self.height as f64, self.width as f64)
        } else {
            (self.width as f64, self.height as f64)
        }
    }

    /// Camera pixels a cell for a code `gx` × `gy` cells (quiet zone added) covering `fill`.
    pub fn cell_px(&self, (gx, gy): (usize, usize), fill: f64) -> f64 {
        let (pw, ph) = self.picture();
        let (cw, ch) = ((gx + 2 * QUIET) as f64, (gy + 2 * QUIET) as f64);
        (fill * pw / cw).min(fill * ph / ch)
    }
}

/// A sender playing a message, its frames rendered one pixel a cell, kept as they are made.
pub struct Display {
    sender: Sender,
    renderer: Renderer,
    pub fps: f64,
    /// Time from the code's top row taking a new frame to its bottom row: a laptop's panel
    /// draws its rows over a refresh (16.7 ms at 60 Hz), and the code spans most of them.
    pub scanout_ms: f64,
    /// How long a pixel takes to change from one frame's colour to the next.
    pub response_ms: f64,
    frames: Vec<Vec<u32>>,
}

impl Display {
    pub fn new(payload: &[u8], (gx, gy): (usize, usize), fps: f64) -> Display {
        let prepared = prepare(payload, "airkeys-sign.json", true);
        let sender = Sender::new(&prepared, MODE, ECC, gx, gy, 0x5157, 0).expect("a grid Lumen allows");
        let renderer = Renderer::new(&sender.layout, sender.mode, 1, QUIET);
        Display { sender, renderer, fps, scanout_ms: 14.0, response_ms: 4.0, frames: Vec::new() }
    }

    fn size(&self) -> (usize, usize) {
        (self.renderer.width, self.renderer.height)
    }

    fn frame(&mut self, k: usize) -> &[u32] {
        while self.frames.len() <= k {
            let cells = self.sender.next_frame().cells;
            let mut px = vec![self.renderer.ink; self.renderer.width * self.renderer.height];
            self.renderer.cell_pixels(&cells, &mut px);
            self.frames.push(px);
        }
        &self.frames[k]
    }
}

/// A small deterministic random source.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// About normal (the sum of four uniforms), sigma 1.
    pub fn normal(&mut self) -> f64 {
        ((self.unit() + self.unit() + self.unit() + self.unit()) - 2.0) * 1.732
    }
}

fn gauss(sigma: f64) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as i64;
    let k: Vec<f64> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f64 = k.iter().sum();
    k.iter().map(|v| (v / sum) as f32).collect()
}

/// Separable Gaussian blur of a `w` × `h` plane, in place.
fn blur(p: &mut [f32], w: usize, h: usize, sigma: f64) {
    if sigma <= 0.0 {
        return;
    }
    let k = gauss(sigma);
    let r = k.len() / 2;
    let mut row = vec![0f32; w.max(h)];
    for y in 0..h {
        let line = &mut p[y * w..(y + 1) * w];
        for (x, out) in row.iter_mut().enumerate().take(w) {
            let mut s = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let xx = (x + i).saturating_sub(r).min(w - 1);
                s += kv * line[xx];
            }
            *out = s;
        }
        line.copy_from_slice(&row[..w]);
    }
    let mut col = vec![0f32; h];
    for x in 0..w {
        for (y, out) in col.iter_mut().enumerate() {
            let mut s = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let yy = (y + i).saturating_sub(r).min(h - 1);
                s += kv * p[yy * w + x];
            }
            *out = s;
        }
        for y in 0..h {
            p[y * w + x] = col[y];
        }
    }
}

/// The camera: films `screen` with `lens` from a slightly tilted position.
pub struct Camera {
    pub lens: Lens,
    /// Sensor frame pixels → the code's pixels (cells, quiet zone included).
    to_code: [f64; 9],
    rng: Rng,
    /// Captures taken.
    pub n: usize,
    /// The camera's clock at its first capture (ms), against the sender's start.
    pub phase_ms: f64,
    /// Exposure (ns) and gain asked for, and the capture from which each applies.
    asked: Vec<(usize, u64, u32)>,
    /// What the last capture was taken with (ns, ISO).
    pub taken: (u64, u32),
}

impl Camera {
    pub fn new(lens: Lens, screen: &Display, seed: u64) -> Camera {
        let (cw, ch) = screen.size();
        let (pw, ph) = lens.picture();
        let s = (lens.fill * pw / cw as f64).min(lens.fill * ph / ch as f64);
        let (w, h) = (cw as f64 * s, ch as f64 * s);
        let (cx, cy) = (pw / 2.0, ph / 2.0);
        // held a little off square: the top edge 3 % narrower, turned 2°
        let k = 0.015 * w;
        let a = 2f64.to_radians();
        let turn = |x: f64, y: f64| {
            let (dx, dy) = (x - cx, y - cy);
            [cx + dx * a.cos() - dy * a.sin(), cy + dx * a.sin() + dy * a.cos()]
        };
        let quad = [
            turn(cx - w / 2.0 + k, cy - h / 2.0),
            turn(cx + w / 2.0 - k, cy - h / 2.0),
            turn(cx + w / 2.0, cy + h / 2.0),
            turn(cx - w / 2.0, cy + h / 2.0),
        ];
        // upright (x, y) is the frame's (h − y, x) when the frame is turned a quarter: the
        // frame's point is (y, h − x)
        let fh = lens.height as f64;
        let sensor = quad.map(|[x, y]| if lens.upright { [y, fh - x] } else { [x, y] });
        let code = [[0.0, 0.0], [cw as f64, 0.0], [cw as f64, ch as f64], [0.0, ch as f64]];
        let to_code = homography(&sensor, &code).expect("a homography");
        let mut rng = Rng::new(seed);
        let phase_ms = rng.unit() * 1000.0 / lens.fps;
        let own = (lens.exposure_ms * 1e6) as u64;
        let taken = (own, (AUTO_PRODUCT / own.max(1) as f64) as u32);
        Camera { lens, to_code, rng, n: 0, phase_ms, asked: Vec::new(), taken }
    }

    /// What the core asks of the camera now (a steered camera takes it some captures later).
    pub fn ask(&mut self, control: &CameraControl) {
        let own = (self.lens.exposure_ms * 1e6) as u64;
        let (e, i) = match control.exposure {
            CameraExposure::Manual { exposure_ns, iso, .. } => (exposure_ns, iso),
            CameraExposure::Auto { .. } => (own, (AUTO_PRODUCT / own.max(1) as f64) as u32),
        };
        if self.asked.last().is_none_or(|&(_, le, li)| (le, li) != (e, i)) {
            self.asked.push((self.n + self.lens.latency, e, i));
        }
    }

    /// The next capture, and when it was taken (ms).
    pub fn capture(&mut self, screen: &mut Display) -> CameraFrame {
        let l = self.lens;
        let (w, h) = (l.width, l.height);
        // the screen's clock: the camera's captures come 1 + drift times as often as its rate
        let t0 = self.phase_ms + self.n as f64 * 1000.0 / (l.fps * (1.0 + l.drift));
        if let Some(&(_, e, i)) = self.asked.iter().rev().find(|&&(from, _, _)| from <= self.n) {
            self.taken = (e, i);
        }
        self.n += 1;
        // a steered camera: exposed as set, as bright as exposure × gain, noisier with gain
        let (exposure_ms, gain, noise) = if l.steered {
            let (e, i) = self.taken;
            let product = e as f64 * i as f64;
            (e as f64 / 1e6, (product / RIGHT_PRODUCT) as f32, l.noise * (i as f64 / 1400.0).sqrt())
        } else {
            (l.exposure_ms, 1.0, l.noise)
        };
        let period = 1000.0 / screen.fps;
        let (cw, ch) = screen.size();
        let mut luma = vec![0f32; w * h];
        let (hw, hh) = (w / 2, h / 2);
        let (mut cb, mut cr) = (vec![0f32; hw * hh], vec![0f32; hw * hh]);
        // for each of the code's rows, the share of this sensor row's exposure each sender
        // frame is on screen there
        let mut weights: Vec<Vec<(usize, f32)>> = vec![Vec::new(); ch];
        let steps = 12;
        for y in 0..h {
            let start = t0 + y as f64 / h as f64 * l.readout_ms;
            for (row, wts) in weights.iter_mut().enumerate() {
                wts.clear();
                // the panel reaches this row of the code this long after its top row
                let late = row as f64 / ch as f64 * screen.scanout_ms;
                for i in 0..steps {
                    let tau = start + (i as f64 + 0.5) / steps as f64 * exposure_ms - late;
                    let k = (tau / period).floor().max(0.0) as usize;
                    let into = tau - k as f64 * period;
                    let fresh = (into / screen.response_ms.max(0.01)).clamp(0.0, 1.0);
                    for (f, wgt) in [(k, fresh), (k.saturating_sub(1), 1.0 - fresh)] {
                        if wgt <= 0.0 {
                            continue;
                        }
                        let wgt = (wgt / steps as f64) as f32;
                        match wts.iter_mut().find(|(g, _)| *g == f) {
                            Some((_, v)) => *v += wgt,
                            None => wts.push((f, wgt)),
                        }
                    }
                }
                for &(f, _) in wts.iter() {
                    screen.frame(f);
                }
            }
            for x in 0..w {
                let (u, v) = apply_h(&self.to_code, x as f64 + 0.5, y as f64 + 0.5);
                let (r, g, b) = if u >= 0.0 && v >= 0.0 && (u as usize) < cw && (v as usize) < ch {
                    let i = v as usize * cw + u as usize;
                    let (mut r, mut g, mut b) = (0f32, 0f32, 0f32);
                    for &(f, wgt) in &weights[v as usize] {
                        let p = screen.frames[f][i];
                        r += wgt * (p & 255) as f32;
                        g += wgt * (p >> 8 & 255) as f32;
                        b += wgt * (p >> 16 & 255) as f32;
                    }
                    (r, g, b)
                } else if u > -0.3 * cw as f64
                    && v > -0.3 * ch as f64
                    && u < 1.3 * cw as f64
                    && v < 1.3 * ch as f64
                {
                    (20.0, 20.0, 22.0) // the screen around the code
                } else {
                    (120.0, 112.0, 100.0) // the room
                };
                // a screen's black is not black, nor its white white, to a camera; the sensor
                // clips what is brighter than it holds
                let lit = |c: f32| ((20.0 + 0.82 * c) * gain).min(255.0);
                let (r, g, b) = (lit(r), lit(g), lit(b));
                luma[y * w + x] = 0.299 * r + 0.587 * g + 0.114 * b;
                if x / 2 < hw && y / 2 < hh {
                    let c = (y / 2) * hw + x / 2;
                    cb[c] += 0.25 * (-0.168736 * r - 0.331264 * g + 0.5 * b);
                    cr[c] += 0.25 * (0.5 * r - 0.418688 * g - 0.081312 * b);
                }
            }
        }
        blur(&mut luma, w, h, l.blur);
        blur(&mut cb, hw, hh, l.blur);
        blur(&mut cr, hw, hh, l.blur);
        let rng = &mut self.rng;
        let mut q = |v: f32, n: f64| (v as f64 + n * rng.normal()).round().clamp(0.0, 255.0) as u8;
        if l.cover > 0.0 {
            let (g0, g1) =
                (((0.5 - l.cover / 2.0) * w as f64) as usize, ((0.5 + l.cover / 2.0) * w as f64) as usize);
            for y in 0..h {
                luma[y * w + g0..y * w + g1].iter_mut().for_each(|v| *v = 24.0);
                if y / 2 < hh {
                    cb[(y / 2) * hw + g0 / 2..(y / 2) * hw + g1 / 2].iter_mut().for_each(|v| *v = 0.0);
                    cr[(y / 2) * hw + g0 / 2..(y / 2) * hw + g1 / 2].iter_mut().for_each(|v| *v = 0.0);
                }
            }
        }
        let y: Vec<u8> = luma.iter().map(|&v| q(v, noise)).collect();
        let u: Vec<u8> = cb.iter().map(|&v| q(128.0 + l.chroma as f32 * v, noise * 0.7)).collect();
        let v: Vec<u8> = cr.iter().map(|&v| q(128.0 + l.chroma as f32 * v, noise * 0.7)).collect();
        CameraFrame {
            width: w as u32,
            height: h as u32,
            y: Plane { data: y, row_stride: w as u32, pixel_stride: 1 },
            u: Plane { data: u, row_stride: hw as u32, pixel_stride: 1 },
            v: Plane { data: v, row_stride: hw as u32, pixel_stride: 1 },
            rotation: if l.upright { 90 } else { 0 },
            time_ms: t0.round() as u64,
        }
    }
}

/// A core with a wallet open, on the request scan screen.
pub fn scanning_core() -> Arc<AirkeysCore> {
    let core = AirkeysCore::new();
    let off = RadioState::Off;
    core.dispatch(Action::Radios { wifi: off, bluetooth: off, cellular: off, network: off });
    core.dispatch(Action::Begin);
    core.dispatch(Action::PhraseInput {
        text: "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
            .into(),
    });
    core.dispatch(Action::PhraseDone);
    core.dispatch(Action::PassphraseInput { passphrase: String::new() });
    core.dispatch(Action::Open);
    let u = core.dispatch(Action::Scan);
    assert!(matches!(u.view.screen, Screen::Scan { .. }), "{:?}", u.view.screen);
    core
}

/// What filming a code gave.
#[derive(Debug, Default)]
pub struct Filmed {
    pub captures: usize,
    /// The capture with which the message was complete.
    pub complete_at: Option<usize>,
    /// Codewords decoded of those in the frames seen (the core's own count, a second at a time),
    /// and each second's count on its own.
    pub ok: u32,
    pub total: u32,
    pub seconds: Vec<(u32, u32)>,
    /// The time each scan took on this machine, in ms.
    pub scan_ms: Vec<f64>,
    /// Camera pixels a cell as the scanner measured it, and scans that located the code.
    pub cell_px: f32,
    pub located: u32,
    /// The scan screen's tip, the last one shown.
    pub tip: Option<String>,
    /// Times the core had the focus run on the code (the first when the code appears).
    pub focus_runs: u32,
    /// Symbols the receiver had when filming stopped.
    pub received: u32,
    /// The gain asked for after each capture while the exposure was held (steered cameras).
    pub gains: Vec<u32>,
}

impl Filmed {
    pub fn share(&self) -> f64 {
        if self.total == 0 { 0.0 } else { self.ok as f64 / self.total as f64 }
    }

    /// The lowest and highest share of a second, as a debug log line a second shows them.
    pub fn range(&self) -> Option<(f64, f64)> {
        let shares = self.seconds.iter().map(|&(ok, all)| ok as f64 / all as f64);
        let lo = shares.clone().fold(f64::INFINITY, f64::min);
        let hi = shares.fold(f64::NEG_INFINITY, f64::max);
        (lo <= hi).then_some((lo, hi))
    }
}

/// Films `screen` with `camera` for up to `captures` frames through the phone's scan path,
/// stopping when the message is complete if `stop`.
pub fn film(
    core: &AirkeysCore,
    camera: &mut Camera,
    screen: &mut Display,
    captures: usize,
    stop: bool,
) -> Filmed {
    let mut out = Filmed::default();
    let mut cells = (0.0f32, 0u32);
    // the core's report covers the last second; the last one before the message completed
    // (when reading stops and reports end) is booked too
    let mut last: Option<airkeys::reading::ScanReport> = None;
    let book = |r: Option<airkeys::reading::ScanReport>, out: &mut Filmed, cells: &mut (f32, u32)| {
        if let Some(r) = r {
            out.ok += r.codewords_ok;
            out.total += r.codewords_total;
            if r.codewords_total > 0 {
                out.seconds.push((r.codewords_ok, r.codewords_total));
            }
            out.located += r.located;
            if r.located > 0 {
                cells.0 += r.cell_px * r.located as f32;
                cells.1 += r.located;
            }
        }
    };
    if camera.lens.steered {
        core.camera_opened(K40_ABILITIES);
    }
    let mut focus_turn = 0;
    for i in 0..captures {
        let frame = camera.capture(screen);
        let t = Instant::now();
        let u: Option<Update> = if camera.lens.steered {
            // as the Android shell: read in place, with what the capture was taken with, then
            // what the core wants of the camera
            let at = |p: &Plane| PlaneAt {
                address: p.data.as_ptr() as u64,
                len: p.data.len() as u64,
                row_stride: p.row_stride,
                pixel_stride: p.pixel_stride,
            };
            let u = core.scan_planes(CameraPlanes {
                width: frame.width,
                height: frame.height,
                y: at(&frame.y),
                u: at(&frame.u),
                v: at(&frame.v),
                rotation: frame.rotation,
                time_ms: frame.time_ms,
                exposure_ns: camera.taken.0,
                iso: camera.taken.1,
            });
            camera.ask(&core.camera_control());
            u
        } else {
            core.scan(frame)
        };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        out.captures = i + 1;
        if let Some(u) = u {
            match &u.view.screen {
                Screen::Scan { state: ScanState::Done, .. } => {
                    out.complete_at.get_or_insert(i + 1);
                }
                Screen::Scan { tip, .. } => {
                    if tip.is_some() {
                        out.tip = tip.clone();
                    }
                }
                _ => {
                    out.complete_at.get_or_insert(i + 1);
                }
            }
        }
        let control = core.camera_control();
        if let CameraExposure::Manual { iso, .. } = control.exposure {
            out.gains.push(iso);
        }
        if control.focus_turn != focus_turn {
            focus_turn = control.focus_turn;
            out.focus_runs += control.focus.is_some() as u32;
        }
        match core.scan_report() {
            Some(r) => {
                // only scans of a reading count (none once the message is complete)
                out.scan_ms.push(ms);
                out.received = r.received;
                last = Some(r);
                if (i + 1) % 30 == 0 {
                    book(last.take(), &mut out, &mut cells);
                }
            }
            None => book(last.take(), &mut out, &mut cells),
        }
        if stop && out.complete_at.is_some() {
            break;
        }
    }
    book(last.take(), &mut out, &mut cells);
    out.cell_px = if cells.1 > 0 { cells.0 / cells.1 as f32 } else { 0.0 };
    out
}
