//! A simulated phone camera filming a laptop's code through the phone's own scan path: for
//! each camera size, the phone upright and on its side, and the web app's three speeds on a
//! 1440 × 800 window, the camera pixels a cell, the share of codewords decoded, and the frames
//! a small request takes. Then a Redmi K40 held upright at each speed with every capture torn
//! (its 32 ms readout, its clock drifting from the screen's, the camera taking the exposure
//! the core asks for six captures late), from eight phases between the two clocks. A
//! simulation of the scanner's input (tests/support/camera.rs), not of a real lens.
//!
//!     cargo run --release -p airkeys-app --example camera_sim [quick] [torn]

#[path = "../tests/support/camera.rs"]
mod camera;

use camera::{Camera, Display, Lens, film, scanning_core};

/// The web app's grid on a 1440 × 800 window (the same at every speed), and the speeds' frame
/// rates on a 60 Hz screen.
const SPEEDS: [(&str, (usize, usize), f64); 3] =
    [("Slow", (234, 112), 12.0), ("Fast", (234, 112), 20.0), ("Ultra", (234, 112), 30.0)];

/// Camera sizes: the old analysis size, the K40's 4:3 and 16:9 sizes at 30 frames a second,
/// and its full sensor (15 a second).
const SIZES: [(usize, usize, f64, &str); 4] = [
    (1280, 960, 30.0, "1280×960 (old)"),
    (1920, 1440, 30.0, "1920×1440"),
    (4000, 2250, 30.0, "4000×2250 (new, K40)"),
    (4000, 3000, 15.0, "4000×3000 (15 fps)"),
];

/// A sign request's size, and a message too large to finish in the time filmed.
fn small() -> Vec<u8> {
    let mut s =
        String::from(r#"{"airkeys":1,"type":"sign","id":"sim","network":"evm","chainId":8453,"txs":["#);
    for i in 0..6 {
        s.push_str(&format!(
            r#"{{"to":{{"address":"0x{:040x}"}},"amount":"{}","nonce":{i},"gas":90000,"maxFeePerGas":"2000000000"}},"#,
            0xdead_0000u64 + i as u64 * 7919,
            25_000_000 + i * 31
        ));
    }
    s.pop();
    s.push_str("]}");
    s.into_bytes()
}

fn large() -> Vec<u8> {
    let mut rng = camera::Rng::new(7);
    (0..200_000).map(|_| b"0123456789abcdef"[(rng.next() % 16) as usize]).collect()
}

struct Row {
    size: &'static str,
    upright: bool,
    speed: &'static str,
    px: f64,
    held: (f64, f32),
    frames: Option<usize>,
    large: Option<usize>,
    auto: f64,
    ms: (f64, f64),
}

fn run(
    size: (usize, usize, f64, &'static str),
    upright: bool,
    speed: (&'static str, (usize, usize), f64),
    quick: bool,
) -> Row {
    let (w, h, fps, name) = size;
    let (label, grid, sender_fps) = speed;
    let held_ms = 1000.0 / sender_fps / 16.0; // what the phone now holds (about)
    let mut lens = Lens::k40(w, h, upright, held_ms.clamp(1.0, 4.0));
    lens.fps = fps;
    let px = lens.cell_px(grid, 1.0);
    let n = if quick { 20 } else { 45 };
    // the share decoded, exposure held short, on a message that does not finish
    let mut screen = Display::new(&large(), grid, sender_fps);
    let mut cam = Camera::new(lens, &screen, 1);
    let held = film(&scanning_core(), &mut cam, &mut screen, n, false);
    // with the camera's own exposure (a whole frame)
    let mut auto_lens = lens;
    auto_lens.exposure_ms = 30.0_f64.min(1000.0 / fps * 0.9);
    let mut screen = Display::new(&large(), grid, sender_fps);
    let mut cam = Camera::new(auto_lens, &screen, 2);
    let auto = film(&scanning_core(), &mut cam, &mut screen, n, false);
    // a small request, from the first capture
    let mut screen = Display::new(&small(), grid, sender_fps);
    let mut cam = Camera::new(lens, &screen, 3);
    let req = film(&scanning_core(), &mut cam, &mut screen, if quick { 30 } else { 60 }, true);
    let mut ms = held.scan_ms.clone();
    ms.sort_by(f64::total_cmp);
    let median = ms.get(ms.len() / 2).copied().unwrap_or(0.0);
    let max = ms.last().copied().unwrap_or(0.0);
    Row {
        size: name,
        upright,
        speed: label,
        px,
        held: (held.share(), held.cell_px),
        frames: req.complete_at,
        large: held.complete_at,
        auto: auto.share(),
        ms: (median, max),
    }
}

/// One reading of the 200 kB message by a K40 held upright whose exposure the core steers,
/// from `phase` ms between the camera's clock and the sender's.
fn torn(sender_fps: f64, phase: f64, seed: u64) -> camera::Filmed {
    let mut lens = Lens::k40(4000, 2250, true, 20.0);
    lens.steered = true;
    let mut screen = Display::new(&large(), (234, 112), sender_fps);
    let mut cam = Camera::new(lens, &screen, seed);
    cam.phase_ms = phase;
    film(&scanning_core(), &mut cam, &mut screen, 120, true)
}

fn torn_table(quick: bool) {
    let phases = if quick { 4 } else { 8 };
    let mut jobs = Vec::new();
    for fps in [12.0, 20.0, 30.0] {
        for p in 0..phases {
            jobs.push((fps, p as f64 * 1000.0 / 30.0 / phases as f64));
        }
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let rows = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(fps, phase)) = jobs.get(i) else { break };
                    rows.lock().unwrap().push((i, fps, phase, torn(fps, phase, 20 + i as u64)));
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by_key(|r| r.0);
    println!(
        "\nSIMULATION, torn captures: a K40 upright at 4000×2250, 30 a second, readout 32 ms, its clock 0.3 % off the"
    );
    println!(
        "screen's (which draws its rows over 14 ms), the exposure the core's, taken 6 captures late; the 200 kB message."
    );
    println!("Not a real lens.\n");
    println!(
        "| Speed | phase ms | decoded | each second | captures to finish 200 kB | focus runs | gain asked after 1 s, least–most |"
    );
    println!("|---|---|---|---|---|---|---|");
    for (_, fps, phase, f) in rows {
        let gains = f.gains.get(30..).unwrap_or(&[]);
        println!(
            "| {fps:.0} | {phase:.1} | {:.0} % | {} | {} | {} | {} |",
            f.share() * 100.0,
            f.range().map_or("–".into(), |(a, b)| format!("{:.0}–{:.0} %", a * 100.0, b * 100.0)),
            f.complete_at.map_or("not within 120".into(), |n| format!("{n} ({:.1} s)", n as f64 / 30.0)),
            f.focus_runs,
            match (gains.iter().min(), gains.iter().max()) {
                (Some(a), Some(b)) => format!("{a}–{b}"),
                _ => "–".into(),
            }
        );
    }
}

fn main() {
    let quick = std::env::args().any(|a| a == "quick");
    if std::env::args().any(|a| a == "torn") {
        return torn_table(quick);
    }
    let mut jobs = Vec::new();
    for size in SIZES {
        for upright in [true, false] {
            for speed in SPEEDS {
                jobs.push((size, upright, speed));
            }
        }
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let rows = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(size, upright, speed)) = jobs.get(i) else { break };
                    let row = run(size, upright, speed, quick);
                    rows.lock().unwrap().push((i, row));
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by_key(|r| r.0);
    println!(
        "SIMULATION (tests/support/camera.rs): K40-like camera, code 95 % of the picture, blur, noise, weak colour,"
    );
    println!(
        "rolling shutter 20 ms; exposure held at 1/16 of the sender's frame unless 'auto' (30 ms). Not a real lens."
    );
    println!(
        "scan ms: this machine, threads running side by side (see the scan-time bench for clean numbers).\n"
    );
    println!(
        "| Camera frame | Phone | Speed | px/cell (fills) | ≥ 6 | px/cell measured | decoded, held | decoded, auto 30 ms | captures to finish a request | captures to finish 200 kB | scan ms median / max |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for (_, r) in rows {
        println!(
            "| {} | {} | {} | {:.1} | {} | {:.1} | {:.0} % | {:.0} % | {} | {} | {:.1} / {:.1} |",
            r.size,
            if r.upright { "upright" } else { "on its side" },
            r.speed,
            r.px,
            if r.px >= 6.0 { "yes" } else { "no" },
            r.held.1,
            r.held.0 * 100.0,
            r.auto * 100.0,
            r.frames.map_or("not within the run".into(), |f| f.to_string()),
            r.large.map_or(format!("not within {}", if quick { 20 } else { 45 }), |f| f.to_string()),
            r.ms.0,
            r.ms.1
        );
    }
    torn_table(quick);
}
