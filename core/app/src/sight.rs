//! Where the code is in the camera picture, as the scan screen draws it: the corners a reader
//! found, turned upright and made fractions of the picture, steadied from frame to frame, and
//! held for a moment when a frame misses the code. Time is the camera's own (each frame's
//! timestamp), so the same frames give the same outline on every phone and in the tests.
//!
//! As the Lumen Code app does it: not every capture is read (with sender and camera at about
//! the same rate, runs of them fall into a frame change and fail), so an outline drawn from
//! the last frame alone comes and goes with them. The place of the last frame that located the
//! code is kept for [`HOLD_MS`], and its corners are smoothed: a held phone moves them a pixel
//! or two from frame to frame, which shows as a tremble, while a real move (more than a
//! thirtieth of the picture) is followed almost at once.

use crate::view::{CodeOutline, Corner};

/// An outline stays this long after the last frame that located the code.
pub const HOLD_MS: u64 = 700;
/// How long the complete state shows (bar full, outline kept) before the next screen: long
/// enough to be seen, short enough not to be waited for.
pub const DONE_MS: u64 = 350;
/// Smoothing: the share of the way to the new corners taken each frame, for a small move and
/// for a real one (more than a thirtieth of the picture's long side).
const STEADY: f32 = 0.25;
const MOVE: f32 = 0.7;
/// A change smaller than this (a fraction of the picture; a pixel on a phone's preview) is not
/// sent to be drawn again.
const STILL: f32 = 0.001;

/// A camera frame's size, and the quarter turns clockwise that show it upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Picture {
    width: u32,
    height: u32,
    rotation: u32,
}

impl Picture {
    /// `rotation` in degrees clockwise, to the nearest quarter turn.
    pub(crate) fn new(width: u32, height: u32, rotation: u32) -> Picture {
        Picture { width, height, rotation: (rotation % 360 + 45) / 90 % 4 * 90 }
    }

    /// The upright picture's width and height, in pixels.
    fn upright_size(&self) -> (f32, f32) {
        let (w, h) = (self.width as f32, self.height as f32);
        if self.rotation % 180 == 90 { (h, w) } else { (w, h) }
    }

    /// A point of the frame (pixels) in the upright picture (pixels).
    fn upright(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (w, h) = (self.width as f32, self.height as f32);
        match self.rotation {
            90 => [h - y, x],
            180 => [w - x, h - y],
            270 => [y, w - x],
            _ => [x, y],
        }
    }
}

/// The code's place, upright, in pixels, as last steadied.
struct Place {
    points: [[f32; 2]; 4],
    picture: Picture,
    at: u64,
}

impl Place {
    fn outline(&self) -> CodeOutline {
        let (w, h) = self.picture.upright_size();
        CodeOutline {
            corners: self.points.iter().map(|&[x, y]| Corner { x: x / w, y: y / h }).collect(),
            aspect: w / h,
        }
    }
}

/// The outline over one reading (from `CodeOp::Listen` to the message).
#[derive(Default)]
pub(crate) struct Sight {
    place: Option<Place>,
    /// What was last sent to be drawn.
    shown: Option<CodeOutline>,
}

impl Sight {
    /// One camera frame taken at `now` (ms), with the code's corners in its pixels if a reader
    /// located it. Returns the outline to draw when that changed (`Some(None)`: none any more).
    pub(crate) fn frame(
        &mut self,
        picture: Picture,
        corners: Option<[[f32; 2]; 4]>,
        now: u64,
    ) -> Option<Option<CodeOutline>> {
        if let Some(corners) = corners {
            let new = corners.map(|p| picture.upright(p));
            let points = match &self.place {
                Some(p) if p.picture == picture => {
                    let (w, h) = picture.upright_size();
                    let far = (0..4)
                        .map(|i| (new[i][0] - p.points[i][0]).abs().max((new[i][1] - p.points[i][1]).abs()))
                        .fold(0.0, f32::max);
                    let k = if far > w.max(h) / 30.0 { MOVE } else { STEADY };
                    std::array::from_fn(|i| {
                        [
                            p.points[i][0] + k * (new[i][0] - p.points[i][0]),
                            p.points[i][1] + k * (new[i][1] - p.points[i][1]),
                        ]
                    })
                }
                _ => new,
            };
            self.place = Some(Place { points, picture, at: now });
        } else if self.place.as_ref().is_some_and(|p| now.saturating_sub(p.at) >= HOLD_MS) {
            self.place = None;
        }
        let outline = self.place.as_ref().map(Place::outline);
        let changed = match (&self.shown, &outline) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                a.aspect != b.aspect
                    || a.corners
                        .iter()
                        .zip(&b.corners)
                        .any(|(p, q)| (p.x - q.x).abs() > STILL || (p.y - q.y).abs() > STILL)
            }
            _ => true,
        };
        if !changed {
            return None;
        }
        self.shown = outline.clone();
        Some(outline)
    }

    /// The outline as last sent to be drawn.
    pub(crate) fn shown(&self) -> Option<CodeOutline> {
        self.shown.clone()
    }
}

/// `outline`'s corners in a view `width` × `height` that shows the whole camera picture scaled
/// to fill it, centred, the rest cropped (aspect fill).
pub(crate) fn in_view(outline: &CodeOutline, width: f32, height: f32) -> Vec<Corner> {
    let aspect = if outline.aspect > 0.0 { outline.aspect } else { 1.0 };
    // the picture's size on the view: as wide as the view, or as high, whichever covers it
    let (pw, ph) = if width / height.max(f32::MIN_POSITIVE) > aspect {
        (width, width / aspect)
    } else {
        (height * aspect, height)
    };
    let (ox, oy) = ((width - pw) / 2.0, (height - ph) / 2.0);
    outline.corners.iter().map(|c| Corner { x: ox + c.x * pw, y: oy + c.y * ph }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [[f32; 2]; 4] = [[100.0, 50.0], [300.0, 50.0], [300.0, 250.0], [100.0, 250.0]];

    fn corners(o: &CodeOutline) -> Vec<(f32, f32)> {
        o.corners.iter().map(|c| ((c.x * 1e4).round() / 1e4, (c.y * 1e4).round() / 1e4)).collect()
    }

    #[test]
    fn a_frame_is_turned_upright() {
        // a 1280×960 sensor frame; a point near its top-left corner
        let p = [128.0, 96.0];
        let at = |rotation| {
            let pic = Picture::new(1280, 960, rotation);
            let (w, h) = pic.upright_size();
            let [x, y] = pic.upright(p);
            (x / w, y / h, w / h)
        };
        assert_eq!(at(0), (0.1, 0.1, 4.0 / 3.0));
        // a quarter turn clockwise: the frame's top-left goes to the top right
        assert_eq!(at(90), (0.9, 0.1, 0.75));
        assert_eq!(at(180), (0.9, 0.9, 4.0 / 3.0));
        assert_eq!(at(270), (0.1, 0.9, 0.75));
        assert_eq!(Picture::new(1280, 960, 89), Picture::new(1280, 960, 90), "to the nearest quarter");
        assert_eq!(Picture::new(1280, 960, 360), Picture::new(1280, 960, 0));
    }

    #[test]
    fn an_outline_fills_a_view_as_the_preview_does() {
        // a 3:4 picture (upright 4:3 camera) in a 4:5 view: as wide as the view, cropped top and
        // bottom by (1000 / 0.75 − 1000) / 2 = 166.67 each
        let o = CodeOutline {
            corners: vec![Corner { x: 0.0, y: 0.0 }, Corner { x: 1.0, y: 0.5 }, Corner { x: 0.5, y: 1.0 }],
            aspect: 0.75,
        };
        let v = in_view(&o, 800.0, 1000.0);
        let r = |c: &Corner| ((c.x * 100.0).round() / 100.0, (c.y * 100.0).round() / 100.0);
        assert_eq!(v.iter().map(r).collect::<Vec<_>>(), [(0.0, -33.33), (800.0, 500.0), (400.0, 1033.33)]);
        // a wide view: as high as the view, cropped at the sides
        let v = in_view(&o, 1000.0, 600.0);
        assert_eq!(v.iter().map(r).collect::<Vec<_>>(), [(0.0, -366.67), (1000.0, 300.0), (500.0, 966.67)]);
        // the same shape as the picture: nothing cropped
        let v = in_view(&o, 300.0, 400.0);
        assert_eq!(v.iter().map(r).collect::<Vec<_>>(), [(0.0, 0.0), (300.0, 200.0), (150.0, 400.0)]);
    }

    #[test]
    fn the_outline_steadies_holds_and_goes() {
        let pic = Picture::new(400, 300, 0);
        let mut s = Sight::default();
        let first = s.frame(pic, Some(SQUARE), 0).expect("drawn").expect("an outline");
        assert_eq!(corners(&first), [(0.25, 0.1667), (0.75, 0.1667), (0.75, 0.8333), (0.25, 0.8333)]);
        // two pixels to the right: a quarter of the way, at once
        let moved = SQUARE.map(|[x, y]| [x + 2.0, y]);
        let o = s.frame(pic, Some(moved), 33).unwrap().unwrap();
        assert_eq!(o.corners[0].x, 100.5 / 400.0);
        // the same again: closer still, drawn again only when it has moved a pixel's worth
        let (mut draws, mut last) = (0, o);
        for n in 0..30 {
            if let Some(Some(o)) = s.frame(pic, Some(moved), 66 + n * 33) {
                draws += 1;
                last = o;
            }
        }
        assert!((1..10).contains(&draws), "{draws}");
        assert!((last.corners[0].x * 400.0 - 102.0).abs() < 0.5, "{:?}", last.corners[0]);
        // a real move (60 px, more than 400 / 30) is followed most of the way at once
        let far = SQUARE.map(|[x, y]| [x + 60.0, y]);
        let o = s.frame(pic, Some(far), 1100).unwrap().unwrap();
        assert!((o.corners[0].x * 400.0 - 160.0).abs() < 20.0, "{:?}", o.corners[0]);
        // frames that miss the code: held, unchanged, for 700 ms after the last that found it
        assert_eq!(s.frame(pic, None, 1133), None);
        assert_eq!(s.frame(pic, None, 1799), None);
        assert_eq!(s.frame(pic, None, 1800), Some(None), "gone");
        assert_eq!(s.frame(pic, None, 1833), None, "and stays gone");
        // back in view: where it is now, not smoothed from where it was
        let o = s.frame(pic, Some(SQUARE), 2600).unwrap().unwrap();
        assert_eq!(corners(&o), corners(&first));
        // the camera's clock going back changes nothing
        assert_eq!(s.frame(pic, None, 10), None);
    }

    #[test]
    fn another_picture_starts_the_outline_again() {
        let mut s = Sight::default();
        s.frame(Picture::new(400, 300, 0), Some(SQUARE), 0);
        // the same corners in a frame turned a quarter: not smoothed across
        let o = s.frame(Picture::new(400, 300, 90), Some(SQUARE), 33).unwrap().unwrap();
        assert_eq!(o.aspect, 0.75);
        // (100, 50) of the frame: 300 − 50 from the upright picture's left, 100 from its top
        assert_eq!(corners(&o)[0], (0.8333, 0.25));
    }
}
