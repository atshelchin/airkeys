//! The runtime: the Crux core plus the work it asks of Rust, behind the interface the iOS and
//! Android shells call (uniffi).
//!
//! ```text
//!  shell ── dispatch(action) ──► core ──► Update { view, requests }
//!  camera thread ── scan_planes(frame) ──► Lumen Code or QR reader ──► Update when something
//!                                          changed (the code's outline, progress, a tip, the message)
//!                 ── camera_control() ──► the exposure, focus and frame rate to set
//!  display link ── code_frame(area) ──► Lumen Code sender ──► the next frame's pixels, and
//!                                       when the one after is due (the speed's rate)
//! ```
//!
//! Every call answers synchronously: there are no callbacks into the shell and no threads
//! here. Requests are notifications — nothing is ever answered — so a shell performs the
//! requests of each update it gets, in order, and shows the view with the highest `rev`.

use crate::app::{Airkeys, Effect, Event};
use crate::camera::{CameraAbilities, CameraControl, Steer};
use crate::ops::{Action, CodeOp, Request};
use crate::picture::{Crop, FrameRef, PlaneRef, prepare_luma};
use crate::plan::{Area, ECC, MODE, QUIET};
use crate::reading::{LumenReader, ScanReport};
use crate::sight::{DONE_MS, Picture, Sight};
use crate::view::{CodeOutline, Corner, Speed, ViewModel};
use crux_core::Core;
use lumen::Renderer;
use lumen::transfer::{Prepared, Sender, prepare};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use zeroize::Zeroize;

/// Messages are at most 1 MiB (PROTOCOL §2.6).
const MAX_RECEIVE: u64 = airkeys_wallet::protocol::MAX_MESSAGE as u64;

/// What an event led to: the new view, and the requests to perform.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Update {
    pub view: ViewModel,
    /// To perform in order. None is answered.
    pub requests: Vec<Request>,
}

/// One plane of a camera image, copied: sample (x, y) is `data[y · row_stride + x · pixel_stride]`.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Plane {
    pub data: Vec<u8>,
    pub row_stride: u32,
    pub pixel_stride: u32,
}

/// A camera frame in Y′CbCr 4:2:0 (full range), copied into the call: for tests and tools.
/// A camera hands its frames over in place ([`CameraPlanes`]). iOS biplanar frames pass
/// their interleaved chroma plane as `u` and again, one byte on, as `v`.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CameraFrame {
    pub width: u32,
    pub height: u32,
    pub y: Plane,
    pub u: Plane,
    pub v: Plane,
    /// Degrees clockwise that turn the frame upright as the preview shows it (CameraX:
    /// `rotationDegrees`; a portrait phone's back camera: 90). The back camera only: never
    /// mirrored.
    pub rotation: u32,
    /// When the frame was captured, in milliseconds on a clock that only goes forward (the
    /// camera's own timestamps): only the time between frames counts.
    pub time_ms: u64,
}

/// One plane of a camera frame where the platform keeps it: `len` bytes from `address` (a
/// direct buffer's), sample (x, y) at `y · row_stride + x · pixel_stride`.
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct PlaneAt {
    pub address: u64,
    pub len: u64,
    pub row_stride: u32,
    pub pixel_stride: u32,
}

/// A camera frame read where it lies, without a copy: CameraX's `ImageProxy` planes (their
/// direct buffers' addresses). The memory must stay valid and unchanged until
/// [`AirkeysCore::scan_planes`] returns (CameraX: the image is closed after the call).
#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct CameraPlanes {
    pub width: u32,
    pub height: u32,
    pub y: PlaneAt,
    pub u: PlaneAt,
    pub v: PlaneAt,
    /// As [`CameraFrame::rotation`].
    pub rotation: u32,
    /// As [`CameraFrame::time_ms`].
    pub time_ms: u64,
    /// The exposure (ns) and sensitivity (ISO) the camera reports for its latest capture
    /// (Camera2's capture result); 0 when it does not say.
    pub exposure_ns: u64,
    pub iso: u32,
}

/// Where a code is drawn: the area it may fill, in the screen's pixels, how large a pixel is,
/// and how often the screen refreshes.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CodeArea {
    pub width: u32,
    pub height: u32,
    /// Pixels a dp (Android: `DisplayMetrics.density`).
    pub scale: f32,
    /// Millimetres a pixel (Android: 25.4 / `DisplayMetrics.xdpi`); 0 when unknown.
    pub mm_per_px: f32,
    /// The display's refresh rate (Android: `Display.refreshRate`); 0 when unknown.
    pub refresh_hz: f32,
}

/// A code frame: one pixel per cell (RGBA, quiet zone included). Draw it `cell_px` times as
/// large with nearest-neighbour filtering — never smoothed — centred on a dark background, and
/// show the next one `1 / fps` seconds after this one, on the refresh nearest that time.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CodeFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Screen pixels a cell.
    pub cell_px: u32,
    /// Frames a second at the current speed on this display.
    pub fps: f32,
}

/// The message on screen, its speed, and its code for the area last asked for.
struct CodeStream {
    prepared: Prepared,
    speed: Speed,
    area: (u32, u32, u32, u32),
    code: Option<(Sender, Renderer)>,
    /// Screen pixels a cell, for the area last asked for.
    cell_px: usize,
    /// One pixel per cell, kept between frames: the quiet zone stays ink.
    pixels: Vec<u32>,
}

enum Reader {
    Lumen(Box<LumenReader>),
    Qr,
}

/// QR codes are read in grey at no more than this many pixels on the long side: a SeedQR has
/// 21 to 29 modules, large in the picture, and the old camera's 1280 × 960 read them all.
const QR_SIDE: f64 = 1280.0;

/// A frame as the readers take it: its planes borrowed, and what the camera says of it.
struct Shot<'a> {
    frame: FrameRef<'a>,
    rotation: u32,
    time_ms: u64,
    exposure: (u64, u32),
}

struct Reception {
    reader: Reader,
    /// The image last scanned (a part of the frame, scaled): it may show a SeedQR.
    y: Vec<u8>,
    cbcr: Vec<u8>,
    sight: Sight,
    steer: Steer,
    /// The last frame's size and what the camera reported of it, and when it was taken.
    last: (u32, u32, u64, u32),
    last_time: u64,
    /// The complete message and when it completed: it goes to the app once the complete state
    /// has shown for [`DONE_MS`].
    finished: Option<(Event, u64)>,
}

/// The last camera image may show a SeedQR, and so may a QR code read and not yet handed on:
/// both are wiped when reading stops.
impl Drop for Reception {
    fn drop(&mut self) {
        self.y.zeroize();
        self.cbcr.zeroize();
        if let Some((Event::Received(b) | Event::QrScanned(b), _)) = &mut self.finished {
            b.zeroize();
        }
    }
}

/// The phone app's core, as the shells hold it: one per process, for as long as the app runs.
/// Every call is synchronous and may come from any thread.
#[derive(uniffi::Object)]
pub struct AirkeysCore {
    core: Mutex<Core<Airkeys>>,
    send: Mutex<Option<CodeStream>>,
    recv: Mutex<Option<Reception>>,
    camera: Mutex<CameraAbilities>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // a panic on another thread leaves plain data behind; carry on with it
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[uniffi::export]
impl AirkeysCore {
    /// A core with no wallet open, on the offline check.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(AirkeysCore {
            core: Mutex::new(Core::new()),
            send: Mutex::new(None),
            recv: Mutex::new(None),
            camera: Mutex::new(CameraAbilities::default()),
        })
    }

    /// Something the person did or that happened to the app.
    pub fn dispatch(&self, action: Action) -> Update {
        self.event(Event::Action(action))
    }

    /// The view to draw now.
    pub fn view(&self) -> ViewModel {
        lock(&self.core).view()
    }

    /// A camera frame, from any thread. Returns an update when it changed what the scan screen
    /// shows (the code's outline, progress) or moved the reading on (a complete message, a QR
    /// code); `None` otherwise. Frames that arrive while nothing is being read are ignored.
    pub fn scan(&self, frame: CameraFrame) -> Option<Update> {
        fn plane(p: &Plane) -> PlaneRef<'_> {
            PlaneRef {
                data: &p.data,
                row_stride: p.row_stride as usize,
                pixel_stride: p.pixel_stride as usize,
            }
        }
        let f = FrameRef {
            width: frame.width as usize,
            height: frame.height as usize,
            y: plane(&frame.y),
            u: plane(&frame.u),
            v: plane(&frame.v),
        };
        self.shoot(Shot { frame: f, rotation: frame.rotation, time_ms: frame.time_ms, exposure: (0, 0) })
    }

    /// A camera frame read where the platform keeps it (see [`CameraPlanes`]), from any
    /// thread: as [`scan`](Self::scan), without copying the frame. Only the part of it around
    /// the code is read, scaled to the size the scanner needs.
    pub fn scan_planes(&self, frame: CameraPlanes) -> Option<Update> {
        fn plane(p: &PlaneAt) -> Option<PlaneRef<'_>> {
            if p.address == 0 || p.len == 0 || p.len > isize::MAX as u64 {
                return None;
            }
            // SAFETY: the shell passes a direct buffer's address and capacity, valid and
            // unchanged for the duration of this call (CameraPlanes); every read below is
            // checked against `len` (FrameRef::is_valid) before it is made.
            let data = unsafe { std::slice::from_raw_parts(p.address as usize as *const u8, p.len as usize) };
            Some(PlaneRef { data, row_stride: p.row_stride as usize, pixel_stride: p.pixel_stride as usize })
        }
        let (Some(y), Some(u), Some(v)) = (plane(&frame.y), plane(&frame.u), plane(&frame.v)) else {
            return None;
        };
        let f = FrameRef { width: frame.width as usize, height: frame.height as usize, y, u, v };
        self.shoot(Shot {
            frame: f,
            rotation: frame.rotation,
            time_ms: frame.time_ms,
            exposure: (frame.exposure_ns, frame.iso),
        })
    }

    /// What the camera can do, once it is open (and again if that changes: a held exposure
    /// refused). Its steering starts from it.
    pub fn camera_opened(&self, abilities: CameraAbilities) {
        *lock(&self.camera) = abilities;
    }

    /// What the camera should do now: exposure, frame rate, focus. Ask after each frame; apply
    /// what changed. While nothing is read: the camera's own exposure at its steady rate.
    pub fn camera_control(&self) -> CameraControl {
        let a = *lock(&self.camera);
        match lock(&self.recv).as_ref() {
            Some(r) => r.steer.control(&a, r.last.0, r.last.1),
            None => Steer::new(&a).control(&a, 1, 1),
        }
    }

    /// What happened to the camera's exposure and focus since last asked (each hold, each
    /// release, each focus run and why), one line each, for a debug log; empty while nothing is
    /// read.
    pub fn camera_events(&self) -> Vec<String> {
        lock(&self.recv).as_mut().map(|r| r.steer.take_events()).unwrap_or_default()
    }

    /// Numbers about the last second of reading a code, for a debug log (no contents); `None`
    /// while no code is being read.
    pub fn scan_report(&self) -> Option<ScanReport> {
        let recv = lock(&self.recv);
        let r = recv.as_ref()?;
        let Reader::Lumen(reader) = &r.reader else { return None };
        let mut report = reader.report(r.last_time);
        report.exposure_ns = r.last.2;
        report.iso = r.last.3;
        report.exposure_held = r.steer.holding();
        if let Some((e, i)) = r.steer.requested() {
            report.exposure_req_ns = e;
            report.iso_req = i;
        }
        report.tip =
            reader.tip().map_or(String::new(), |t| crate::app::tip_text(&t, crate::view::Language::En));
        Some(report)
    }
}

impl AirkeysCore {
    fn shoot(&self, shot: Shot) -> Option<Update> {
        let events = {
            let abilities = *lock(&self.camera);
            let mut recv = lock(&self.recv);
            let r = recv.as_mut()?;
            let events = r.scan(&shot, &abilities);
            if events.iter().any(|e| matches!(e, Event::Received(_) | Event::QrScanned(_))) {
                *recv = None;
            }
            events
        };
        let mut update: Option<Update> = None;
        for event in events {
            let next = self.event(event);
            update = Some(match update {
                Some(mut u) => {
                    u.view = next.view;
                    u.requests.extend(next.requests);
                    u
                }
                None => next,
            });
        }
        update
    }
}

#[uniffi::export]
impl AirkeysCore {
    /// A complete message that arrived without the camera — automated device tests, where
    /// an emulator's camera cannot film a code. It takes the same path as a scanned one,
    /// review and confirmation included; the core takes it only on the request scan screen.
    pub fn deliver(&self, message: Vec<u8>) -> Update {
        *lock(&self.recv) = None;
        self.event(Event::Received(message))
    }

    /// The next frame of the code on screen, or `None` when none is shown. Call it at the
    /// frame's `fps` while the view shows a code, with the area the code may fill. The code
    /// takes the area's shape (on a phone, a tall code from the title to the buttons) and, for
    /// a large message, as many cells as the speed allows in it.
    pub fn code_frame(&self, area: CodeArea) -> Option<CodeFrame> {
        let mut send = lock(&self.send);
        send.as_mut()?.frame(area)
    }
}

/// Where to draw `outline` (`Screen::Scan`) in a view `width` × `height` (any unit) that shows
/// the camera picture scaled to fill it, centred, the rest cropped: Android's `PreviewView`
/// (`FILL_CENTER`), iOS's preview layer (`resizeAspectFill`). The corners in order, in the
/// view's units; some may lie outside it.
#[uniffi::export]
pub fn outline_in_view(outline: CodeOutline, width: f32, height: f32) -> Vec<Corner> {
    crate::sight::in_view(&outline, width, height)
}

/// How many account numbers the phone offers: #0 to `account_count() - 1`, a page of 100 at a
/// time on the home screen's wheel (`Screen::Home.page`).
#[uniffi::export]
pub fn account_count() -> u32 {
    crate::app::ACCOUNTS
}

impl AirkeysCore {
    fn event(&self, event: Event) -> Update {
        let core = lock(&self.core);
        let effects = core.process_event(event);
        let requests = self.process(effects);
        Update { view: core.view(), requests }
    }

    /// Runs the camera-code operations here and returns what the shell must perform.
    fn process(&self, effects: Vec<Effect>) -> Vec<Request> {
        let mut queue: VecDeque<Effect> = effects.into();
        let mut requests = Vec::new();
        while let Some(effect) = queue.pop_front() {
            match effect {
                Effect::Render(_) => {}
                Effect::Platform(request) => requests.push(request.operation),
                Effect::Code(request) => self.code(request.operation),
            }
        }
        requests
    }

    fn code(&self, op: CodeOp) {
        match op {
            CodeOp::Show { name, data, speed } => {
                *lock(&self.send) = Some(CodeStream::new(&name, &data, speed))
            }
            CodeOp::Hide => *lock(&self.send) = None,
            CodeOp::Listen => {
                let reader = Reader::Lumen(Box::new(LumenReader::new(MAX_RECEIVE)));
                *lock(&self.recv) = Some(Reception::new(reader, &lock(&self.camera)))
            }
            CodeOp::ListenQr => *lock(&self.recv) = Some(Reception::new(Reader::Qr, &lock(&self.camera))),
            CodeOp::Stop => *lock(&self.recv) = None,
        }
    }
}

/// A transfer id that differs between transfers (it need not be secret).
fn transfer_id() -> u16 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
    );
    h.finish() as u16
}

impl CodeStream {
    fn new(name: &str, data: &[u8], speed: Speed) -> CodeStream {
        CodeStream {
            prepared: prepare(data, name, true),
            speed,
            area: (0, 0, 0, 0),
            code: None,
            cell_px: 1,
            pixels: Vec::new(),
        }
    }

    /// The next frame for an area. The code is made again, as a new transfer, when the area
    /// changes its grid.
    fn frame(&mut self, area: CodeArea) -> Option<CodeFrame> {
        let key = (area.width, area.height, area.scale.to_bits(), area.mm_per_px.to_bits());
        if self.code.is_none() || self.area != key {
            self.area = key;
            let to = Area {
                width: area.width as f64,
                height: area.height as f64,
                scale: area.scale as f64,
                mm_per_px: area.mm_per_px as f64,
            };
            let g = crate::plan::grid(&self.prepared, to);
            self.cell_px = g.s;
            if self.code.as_ref().is_none_or(|(s, _)| (s.layout.x, s.layout.y) != (g.x, g.y)) {
                let sender = Sender::new(&self.prepared, MODE, ECC, g.x, g.y, transfer_id(), 0)?;
                let renderer = Renderer::new(&sender.layout, sender.mode, 1, QUIET);
                self.pixels = vec![renderer.ink; renderer.width * renderer.height];
                self.code = Some((sender, renderer));
            }
        }
        let (sender, r) = self.code.as_mut()?;
        r.cell_pixels(&sender.next_frame().cells, &mut self.pixels);
        let mut rgba = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            rgba.extend_from_slice(&p.to_le_bytes());
        }
        Some(CodeFrame {
            width: r.width as u32,
            height: r.height as u32,
            rgba,
            cell_px: self.cell_px as u32,
            fps: self.speed.fps(area.refresh_hz),
        })
    }
}

impl Reception {
    fn new(reader: Reader, abilities: &CameraAbilities) -> Reception {
        Reception {
            reader,
            y: Vec::new(),
            cbcr: Vec::new(),
            sight: Sight::default(),
            steer: Steer::new(abilities),
            last: (0, 0, 0, 0),
            last_time: 0,
            finished: None,
        }
    }

    /// What a frame changed: the code's outline, the progress, the tip, then the message once
    /// the complete state has shown (and nothing more is read after it).
    fn scan(&mut self, shot: &Shot, abilities: &CameraAbilities) -> Vec<Event> {
        let now = shot.time_ms;
        if let Some((_, at)) = &self.finished {
            if now.saturating_sub(*at) < DONE_MS {
                return Vec::new();
            }
            return self.finished.take().map(|(event, _)| event).into_iter().collect();
        }
        let f = &shot.frame;
        if !f.is_valid() {
            return Vec::new();
        }
        self.last = (f.width as u32, f.height as u32, shot.exposure.0, shot.exposure.1);
        self.last_time = now;
        let mut events = Vec::new();
        let (corners, complete) = match &mut self.reader {
            Reader::Qr => {
                let k = (QR_SIDE / f.width.max(f.height) as f64).min(1.0);
                let crop = Crop::full(f.width, f.height, k);
                let size = prepare_luma(f, &crop, &mut self.y);
                let (corners, payload) = read_qr(&self.y, size);
                let corners = corners
                    .map(|c| c.map(|[x, y]| crop.in_frame(size, [x as f64, y as f64]).map(|v| v as f32)));
                (corners, payload.map(Event::QrScanned))
            }
            Reader::Lumen(reader) => {
                let read = reader.read(f, shot.rotation, now, abilities.fps, &mut self.y, &mut self.cbcr);
                self.steer.frame(abilities, f, shot.exposure, now, read.sighting, reader.sender_fps());
                if let Some((received, needed)) = read.progress {
                    events.push(Event::Progress { received, needed });
                }
                if let Some(tip) = read.tip {
                    events.push(Event::Tip(tip));
                }
                (read.corners, read.message.map(Event::Received))
            }
        };
        let picture = Picture::new(f.width as u32, f.height as u32, shot.rotation);
        let seen = self.sight.frame(picture, corners, now);
        if let Some(message) = complete {
            events.push(Event::Seen { outline: self.sight.shown(), done: true });
            self.finished = Some((message, now));
        } else if let Some(outline) = seen {
            events.push(Event::Seen { outline, done: false });
        }
        events
    }
}

/// Reads a QR code from a grey image: where it is (the image's pixels, corners in order
/// around it) and its payload, when one decodes.
fn read_qr(y: &[u8], (w, h): (usize, usize)) -> (Option<[[f32; 2]; 4]>, Option<Vec<u8>>) {
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, yy| y[yy * w + x]);
    let mut corners = None;
    for grid in img.detect_grids() {
        let at = qr_corners(&grid.bounds, rqrr::BitGrid::size(&grid.grid));
        corners.get_or_insert(at);
        let mut payload = Vec::new();
        if grid.decode_to(&mut payload).is_ok() {
            return (Some(at), Some(payload));
        }
        payload.zeroize();
    }
    (corners, None)
}

/// The corners of a QR code `size` modules across. rqrr places the far ones a module past the
/// code (at `size + 1`, where quirc, which it ports, has `size`); they are brought back along
/// the quadrilateral it found.
fn qr_corners(bounds: &[rqrr::Point; 4], size: usize) -> [[f32; 2]; 4] {
    let [tl, tr, br, bl] = bounds.map(|p| [p.x as f32, p.y as f32]);
    let t = size as f32 / (size as f32 + 1.0);
    let at = |u: f32, v: f32| {
        std::array::from_fn(|i| {
            tl[i] * (1.0 - u) * (1.0 - v) + tr[i] * u * (1.0 - v) + br[i] * u * v + bl[i] * (1.0 - u) * v
        })
    };
    [tl, at(t, 0.0), at(t, t), at(0.0, t)]
}
