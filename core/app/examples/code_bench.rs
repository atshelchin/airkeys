//! What a code frame costs the core: `AirkeysCore::code_frame` (the Lumen Code sender's next
//! frame, its cells as one pixel each, and the RGBA copy that crosses to the shell) for the
//! page of 100 accounts, which takes the full density, on a phone's whole screen
//! (1080 × 2400 at 400 dpi: larger than any code area it has) and in a laptop's window.
//!
//!   cargo run --release -p airkeys-app --example code_bench
use airkeys::ops::{Action, RadioState};
use airkeys::runtime::{AirkeysCore, CodeArea};
use airkeys::view::{Screen, Speed};
use std::time::Instant;

fn main() {
    let core = AirkeysCore::new();
    let off = RadioState::Off;
    core.dispatch(Action::Radios { wifi: off, bluetooth: off, cellular: off, network: off });
    core.dispatch(Action::Begin);
    core.dispatch(Action::PhraseInput {
        text: "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"
            .into(),
    });
    core.dispatch(Action::PhraseDone);
    core.dispatch(Action::Open);
    core.dispatch(Action::Connect);
    core.dispatch(Action::ConnectScope { all: true });
    let screen = core.dispatch(Action::ShowAccounts).view.screen;
    assert!(matches!(screen, Screen::Code { .. }), "{screen:?}");
    for (what, width, height, scale, mm_per_px) in
        [("phone 1080x2400", 1080, 2400, 2.75, 25.4 / 400.0), ("laptop 2880x1420", 2880, 1420, 2.0, 0.125)]
    {
        for speed in [Speed::Slow, Speed::Fast, Speed::Ultra] {
            core.dispatch(Action::Speed { speed });
            let area = CodeArea { width, height, scale, mm_per_px, refresh_hz: 60.0 };
            let first = core.code_frame(area).expect("a code is shown");
            let n = 600;
            let t = Instant::now();
            for _ in 0..n {
                std::hint::black_box(core.code_frame(area));
            }
            let each = t.elapsed().as_secs_f64() * 1e3 / n as f64;
            println!(
                "{what:20} {speed:?}: {}x{} cells (quiet zone included), {each:.3} ms a frame, {:.1} % of a frame at {} fps",
                first.width,
                first.height,
                each * first.fps as f64 / 10.0,
                first.fps
            );
        }
    }
}
