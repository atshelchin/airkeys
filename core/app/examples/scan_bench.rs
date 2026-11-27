//! What a scan costs on this machine.
//!
//! 1. The scanner alone on a 1280×960 camera frame with no code in it — empty, busy (a
//!    checkerboard: finder-like everywhere) and noisy.
//! 2. The phone's whole scan path (`AirkeysCore::scan`: region, scale, scanner, booking) on
//!    simulated camera frames (tests/support/camera.rs) at the old and new analysis sizes: no
//!    code in view (searching), and a laptop's code (234 × 112, every speed) with the phone
//!    upright across 95 % and 70 % of the picture's width (locating, then tracking). Frames
//!    are made first; only the scans are timed, one thread.
//!
//!     cargo run --release -p airkeys-app --example scan_bench

#[path = "../tests/support/camera.rs"]
mod camera;

use airkeys::runtime::{CameraFrame, Plane};
use camera::{Camera, Display, Lens, scanning_core};
use lumen::scan::{Scanner, YuvImage};
use std::time::Instant;

type Scene = (&'static str, Box<dyn Fn(usize, usize) -> u8>);

fn plain(w: usize, h: usize, f: &dyn Fn(usize, usize) -> u8) -> CameraFrame {
    let y: Vec<u8> = (0..w * h).map(|i| f(i % w, i / w)).collect();
    let c = vec![128u8; (w / 2) * (h / 2)];
    CameraFrame {
        width: w as u32,
        height: h as u32,
        y: Plane { data: y, row_stride: w as u32, pixel_stride: 1 },
        u: Plane { data: c.clone(), row_stride: (w / 2) as u32, pixel_stride: 1 },
        v: Plane { data: c, row_stride: (w / 2) as u32, pixel_stride: 1 },
        rotation: 90,
        time_ms: 0,
    }
}

fn stats(ms: &mut [f64]) -> String {
    ms.sort_by(f64::total_cmp);
    let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
    format!("mean {mean:.1} ms, median {:.1}, max {:.1}", ms[ms.len() / 2], ms[ms.len() - 1])
}

fn main() {
    let (w, h) = (1280usize, 960usize);
    let cbcr = vec![128u8; w * h / 2];
    let scenes: [Scene; 3] = [
        ("grey", Box::new(|_, _| 128)),
        ("checkerboard", Box::new(|x, y| if (x / 24 + y / 24) % 2 == 0 { 20 } else { 230 })),
        ("noise", Box::new(|x, y| ((x * 7919 + y * 104729) % 251) as u8)),
    ];
    println!("The scanner alone, 1280×960, no code:");
    for (name, f) in &scenes {
        let y: Vec<u8> = (0..w * h).map(|i| f(i % w, i / w)).collect();
        let mut s = Scanner::new();
        let n = 20;
        let t = Instant::now();
        for _ in 0..n {
            s.scan_yuv(&YuvImage { width: w, height: h, y: &y, cbcr: &cbcr }, None, None);
        }
        println!("  {name}: {:.1} ms per scan", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }

    println!("\nThe phone's scan path (AirkeysCore::scan), one thread:");
    for (fw, fh) in [(1280usize, 960usize), (1920, 1440), (3840, 2160), (4000, 2250)] {
        // searching: nothing in view, every frame
        for (name, f) in &scenes[1..] {
            let core = scanning_core();
            let mut ms = Vec::new();
            for i in 0..12 {
                let mut frame = plain(fw, fh, f.as_ref());
                frame.time_ms = i * 33;
                let t = Instant::now();
                core.scan(frame);
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!("  {fw}×{fh}, no code ({name}): {}", stats(&mut ms));
        }
        for fill in [0.95, 0.7] {
            // a laptop's code, the phone upright, exposure held; a message that does not finish
            let mut lens = Lens::k40(fw, fh, true, 2.0);
            lens.fill = fill;
            let mut rng = camera::Rng::new(9);
            let big: Vec<u8> =
                (0..200_000).map(|_| b"0123456789abcdef"[(rng.next() % 16) as usize]).collect();
            let mut display = Display::new(&big, (234, 112), 20.0);
            let mut cam = Camera::new(lens, &display, 5);
            let frames: Vec<CameraFrame> = (0..30).map(|_| cam.capture(&mut display)).collect();
            let core = scanning_core();
            let mut ms = Vec::new();
            for frame in frames {
                let t = Instant::now();
                core.scan(frame);
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            let first = ms[0];
            let r = core.scan_report().unwrap_or_default();
            println!(
                "  {fw}×{fh}, code across {:.0} % upright ({:.1} px a cell): first {first:.1} ms, then {}; read {}×{} at ×{:.2}, {}/{} codewords",
                fill * 100.0,
                r.cell_px,
                stats(&mut ms[1..].to_vec()),
                r.scanned_width,
                r.scanned_height,
                r.scanned_scale,
                r.codewords_ok,
                r.codewords_total
            );
        }
    }
}
