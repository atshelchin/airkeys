//! The app driven through its real interface (`AirkeysCore`, the object the shells hold), by a
//! simulated shell: radios it can switch, and a camera that films Lumen Code frames and QR
//! codes rendered here. Codes the phone shows are read back with the reference scanner, so
//! each message makes the whole trip through Lumen Code.

use airkeys::app::ACCOUNTS;
use airkeys::ops::{Action, RadioState, Request};
use airkeys::plan::{Area, ECC, MODE, READ_FRAMES, frames_to_read, full, grid};
use airkeys::runtime::{
    AirkeysCore, CameraFrame, CameraPlanes, CodeArea, Plane, PlaneAt, Update, outline_in_view,
};
use airkeys::view::{
    CodeOutline, EvmSignView, Language, NetworkKind, PasskeyView, ScanState, Screen, Speed, ViewModel,
    WordState,
};
use airkeys_wallet::protocol::Message;
use airkeys_wallet::{Mnemonic, Network, Wallet, bitcoin, evm};
use lumen::Renderer;
use lumen::layout::{Header, MAX_DIM, MIN_DIM};
use lumen::scan::{Image, Scanner};
use lumen::transfer::{Finish, Receiver, Sender, prepare};
use std::sync::Arc;

#[path = "support/camera.rs"]
mod camera_sim;

/// A phone's code area: 1080 × 1800 pixels of a 400 dpi screen (2.75 a dp) refreshing 60 times
/// a second.
const AREA: CodeArea =
    CodeArea { width: 1080, height: 1800, scale: 2.75, mm_per_px: 25.4 / 400.0, refresh_hz: 60.0 };
const SPEEDS: [Speed; 3] = [Speed::Slow, Speed::Fast, Speed::Ultra];

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

struct Shell {
    core: Arc<AirkeysCore>,
    camera: bool,
    private: bool,
    awake: bool,
    view: ViewModel,
    /// The camera's clock, in ms: each frame filmed is a 30th of a second after the last.
    clock: u64,
}

const OFF: RadioState = RadioState::Off;

impl Shell {
    /// A phone with every radio off.
    fn new() -> Shell {
        let core = AirkeysCore::new();
        let view = core.view();
        let mut s = Shell { core, camera: false, private: false, awake: false, view, clock: 0 };
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF });
        s
    }

    fn act(&mut self, a: Action) -> &Screen {
        let u = self.core.dispatch(a);
        self.perform(u);
        &self.view.screen
    }

    fn perform(&mut self, u: Update) {
        if u.view.rev >= self.view.rev {
            self.view = u.view;
        }
        for r in u.requests {
            match r {
                Request::Camera { on } => self.camera = on,
                Request::Private { on } => self.private = on,
                Request::KeepScreenOn { on } => self.awake = on,
                Request::Haptic { .. } => {}
            }
        }
    }

    /// Types `text` one character at a time, as a keyboard sends it, starting from the
    /// field's current text (which the core may have completed).
    fn type_in(&mut self, text: &str) {
        for c in text.chars() {
            let Screen::Import { phrase } = &self.view.screen else { panic!("{:?}", self.view.screen) };
            let next = format!("{}{c}", phrase.text);
            self.act(Action::PhraseInput { text: next });
        }
    }

    fn open(&mut self, phrase: &str, passphrase: &str) {
        self.act(Action::Begin);
        self.act(Action::PhraseInput { text: phrase.into() });
        assert!(matches!(self.act(Action::PhraseDone), Screen::Passphrase { .. }), "{:?}", self.view.screen);
        self.act(Action::PassphraseInput { passphrase: passphrase.into() });
        assert!(matches!(self.act(Action::Open), Screen::Home { .. }), "{:?}", self.view.screen);
    }

    /// Films a Lumen Code message shown by the web app until the phone has it.
    fn film(&mut self, json: &str) {
        let prepared = prepare(json.as_bytes(), "airkeys-sign.json", true);
        // as the web app shows it: 4 colours, 16 % parity
        let mut tx = Sender::new(&prepared, MODE, ECC, 60, 60, 0x5157, 0).unwrap();
        for _ in 0..60 {
            if !self.camera {
                return;
            }
            let frame = tx.next_frame();
            let r = Renderer::new(&tx.layout, tx.mode, 5, 3);
            let mut px = vec![0u32; r.width * r.height];
            r.draw(&frame.cells, &mut px);
            self.shoot(camera_frame(&px, r.width, r.height));
        }
        panic!("the phone did not finish receiving");
    }

    /// One camera frame, a 30th of a second after the last.
    fn shoot(&mut self, mut frame: CameraFrame) {
        self.clock += 33;
        frame.time_ms = self.clock;
        if let Some(u) = self.core.scan(frame) {
            self.perform(u);
        }
    }

    /// Films a QR code holding `payload`.
    fn film_qr(&mut self, payload: &[u8]) {
        let code = qrcode::QrCode::new(payload).unwrap();
        let n = code.width();
        let (scale, quiet) = (8, 4);
        let side = (n + 2 * quiet) * scale;
        let colors = code.to_colors();
        let px: Vec<u32> = (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) / scale, (i / side) / scale);
                let inside = x >= quiet && y >= quiet && x < n + quiet && y < n + quiet;
                let dark = inside && colors[(y - quiet) * n + x - quiet] == qrcode::Color::Dark;
                if dark { 0xff10_1010 } else { 0xffff_ffff }
            })
            .collect();
        // filmed until the phone has it, and shows it read
        for _ in 0..30 {
            if !self.camera {
                return;
            }
            self.shoot(camera_frame(&px, side, side));
        }
        panic!("the phone did not finish reading");
    }

    /// Reads the code on the phone's screen with the reference scanner.
    fn read_code(&self) -> String {
        self.read_code_in(AREA).0
    }

    /// Reads the code drawn in `area`: the message, the header of its frames (4 colours or not,
    /// its parity, its grid), and its frame rate.
    fn read_code_in(&self, area: CodeArea) -> (String, Header, f32) {
        let mut scanner = Scanner::new();
        let mut rx = Receiver::new();
        let mut header = None;
        for _ in 0..40 {
            let f = self.core.code_frame(area).expect("a code is shown");
            // scale one pixel per cell up 6×, as a screen would show it
            let s = 6;
            let (w, h) = (f.width as usize * s, f.height as usize * s);
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y / s) * f.width as usize + x / s) * 4;
                    rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&f.rgba[i..i + 4]);
                }
            }
            let res = scanner.scan(&Image { width: w, height: h, rgba: &rgba }, None);
            header = header.or(res.header);
            for cw in res.codewords.iter().filter(|c| c.ok) {
                rx.push(cw.bytes.as_ref().unwrap());
            }
            if let Some(Finish::File { bytes, .. }) = rx.try_finish() {
                return (String::from_utf8(bytes).unwrap(), header.expect("a header was read"), f.fps);
            }
        }
        panic!("the phone's code could not be read");
    }
}

/// RGBA pixels centred in a 1280×720 grey camera frame, converted to Y′CbCr 4:2:0
/// (full-range BT.601) with separate U and V planes.
fn camera_frame(px: &[u32], pw: usize, ph: usize) -> CameraFrame {
    let (w, h) = (1280usize, 720usize);
    camera_frame_at(px, pw, ph, (w - pw.min(w)) / 2, (h - ph.min(h)) / 2)
}

/// The same with the pixels' top-left corner at (`ox`, `oy`) of the frame.
fn camera_frame_at(px: &[u32], pw: usize, ph: usize, ox: usize, oy: usize) -> CameraFrame {
    let (w, h) = (1280usize, 720usize);
    let rgb = |x: usize, y: usize| -> (f32, f32, f32) {
        if x >= ox && y >= oy && x - ox < pw && y - oy < ph {
            let p = px[(y - oy) * pw + (x - ox)];
            ((p & 255) as f32, (p >> 8 & 255) as f32, (p >> 16 & 255) as f32)
        } else {
            (128.0, 128.0, 128.0)
        }
    };
    let mut yp = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = rgb(x, y);
            yp[y * w + x] = (0.299 * r + 0.587 * g + 0.114 * b).round() as u8;
        }
    }
    let (cw, ch) = (w / 2, h / 2);
    let (mut u, mut v) = (vec![0u8; cw * ch], vec![0u8; cw * ch]);
    for y in 0..ch {
        for x in 0..cw {
            let (r, g, b) = rgb(x * 2, y * 2);
            u[y * cw + x] = (128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b).round().clamp(0.0, 255.0) as u8;
            v[y * cw + x] = (128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b).round().clamp(0.0, 255.0) as u8;
        }
    }
    CameraFrame {
        width: w as u32,
        height: h as u32,
        y: Plane { data: yp, row_stride: w as u32, pixel_stride: 1 },
        u: Plane { data: u, row_stride: cw as u32, pixel_stride: 1 },
        v: Plane { data: v, row_stride: cw as u32, pixel_stride: 1 },
        rotation: 0,
        time_ms: 0,
    }
}

fn wallet(phrase: &str, passphrase: &str) -> Wallet {
    Wallet::new(&Mnemonic::parse(phrase).unwrap().seed(passphrase).unwrap()).unwrap()
}

#[test]
fn nothing_works_until_every_radio_is_off() {
    let core = AirkeysCore::new();
    assert!(matches!(core.view().screen, Screen::Offline { .. }), "radios not yet reported count as on");
    let mut s = Shell::new();
    assert_eq!(s.view.screen, Screen::Welcome);
    let Screen::Offline { radios, wallet_open: false } =
        s.act(Action::Radios { wifi: OFF, bluetooth: RadioState::On, cellular: OFF, network: OFF }).clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    assert_eq!(radios[1].name, "Bluetooth");
    assert_eq!(radios[1].state, RadioState::On);
    s.act(Action::Begin);
    assert!(matches!(s.view.screen, Screen::Offline { .. }), "actions wait for the phone to be offline");
    assert_eq!(
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF }),
        &Screen::Welcome
    );
    s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: RadioState::Unknown, network: OFF });
    assert!(matches!(s.view.screen, Screen::Offline { .. }), "a radio that cannot be checked counts as on");
    // switched off, but observed working: a Wi-Fi scan, a cellular signal
    let Screen::Offline { radios, .. } = s
        .act(Action::Radios { wifi: RadioState::Active, bluetooth: OFF, cellular: OFF, network: OFF })
        .clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    assert!(radios[0].detail.as_deref().unwrap().contains("scanning"), "{:?}", radios[0]);
    assert!(radios[1].detail.is_none(), "an off radio needs nothing done");
    // every radio off, but a network is still there (USB tethering, Ethernet, VPN)
    let Screen::Offline { radios, .. } =
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: RadioState::On }).clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    assert_eq!(radios[3].name, "Network connection");
    assert_eq!(
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF }),
        &Screen::Welcome
    );
}

#[test]
fn typing_completes_words_and_opens_the_wallet() {
    let mut s = Shell::new();
    s.act(Action::Begin);
    assert!(s.private, "the phrase screen blocks screenshots");
    // four letters and a space per word, the last left open: the core completes the rest
    let words: Vec<&str> = PHRASE.split(' ').collect();
    for (i, w) in words.iter().enumerate() {
        s.type_in(&w[..w.len().min(4)]);
        if i + 1 < words.len() {
            s.type_in(" ");
        }
    }
    let Screen::Import { phrase } = s.view.screen.clone() else { panic!() };
    assert_eq!(phrase.words.last().unwrap().state, WordState::Typing, "the last word is still open");
    assert_eq!(phrase.text, format!("{} abou", PHRASE.rsplit_once(' ').unwrap().0));
    // Continue expands the last word too
    assert!(matches!(s.act(Action::PhraseDone), Screen::Passphrase { .. }), "{:?}", s.view.screen);
    s.act(Action::PassphraseInput { passphrase: "".into() });
    let Screen::Home { index: 0, accounts, .. } = s.act(Action::Open).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(!s.private);
    let w = wallet(PHRASE, "");
    for row in &accounts {
        assert_eq!(row.address, w.address(row.network.into(), 0).unwrap());
    }
}

#[test]
fn a_word_fixed_in_the_middle_is_completed_too() {
    let mut s = Shell::new();
    s.act(Action::Begin);
    let typo = "abandon abandon abandon abandon abandon abandon abandon xyzw abandon abandon abandon about";
    s.act(Action::PhraseInput { text: typo.into() });
    // the word tapped in the grid is selected; typing replaces it, one keystroke at a time
    let before = typo.replace("xyzw", "");
    let mut text = before.clone();
    let at = before.find("  ").unwrap() + 1;
    for (k, c) in "aban ".chars().enumerate() {
        text.insert(at + k, c);
        let Screen::Import { phrase } = s.act(Action::PhraseInput { text: text.clone() }).clone() else {
            panic!()
        };
        text = phrase.text;
    }
    let Screen::Import { phrase } = s.view.screen.clone() else { panic!() };
    assert_eq!(phrase.text, PHRASE, "completed, one space between words");
    assert!(phrase.valid);
}

#[test]
fn a_seedqr_fills_the_phrase_for_checking() {
    let mut s = Shell::new();
    assert!(matches!(s.act(Action::Scan), Screen::Scan { .. }));
    assert!(s.camera && s.private);
    // something else first: refused, camera off until "try again"
    s.film_qr(b"https://example.com");
    let Screen::Scan { problem: Some(p), .. } = &s.view.screen else { panic!("{:?}", s.view.screen) };
    assert!(p.contains("does not hold a recovery phrase"));
    assert!(!s.camera);
    s.act(Action::Scan);
    assert!(s.camera);
    // a SeedQR: each word as its four-digit index
    s.film_qr(format!("{}0003", "0000".repeat(11)).as_bytes());
    let Screen::Import { phrase } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(phrase.text.trim_end(), PHRASE);
    assert!(phrase.valid && !s.camera && s.private);
    // a CompactSeedQR (binary entropy) works the same way
    s.act(Action::Back);
    s.act(Action::Scan);
    s.film_qr(&[0xff; 32]);
    let Screen::Import { phrase } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(phrase.words.len(), 24);
}

#[test]
fn a_passphrase_opens_another_wallet() {
    let mut s = Shell::new();
    s.act(Action::Begin);
    s.act(Action::PhraseInput { text: PHRASE.into() });
    s.act(Action::PhraseDone);
    let Screen::Passphrase { problem: Some(p), .. } =
        s.act(Action::PassphraseInput { passphrase: "pässword".into() }).clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    assert!(p.contains("English keyboard"));
    s.act(Action::Open);
    assert!(matches!(s.view.screen, Screen::Passphrase { .. }), "a refused passphrase opens nothing");
    s.act(Action::PassphraseInput { passphrase: "TREZOR".into() });
    let Screen::Home { accounts, .. } = s.act(Action::Open).clone() else { panic!() };
    assert_eq!(accounts[1].address, "0x1930d009d71be5d487211a83E51b5973b90ee69b");
    // back from the passphrase keeps what was typed
    s.act(Action::Close);
    s.act(Action::Begin);
    s.act(Action::PhraseInput { text: PHRASE.into() });
    s.act(Action::PhraseDone);
    let Screen::Import { phrase } = s.act(Action::Back).clone() else { panic!() };
    assert_eq!(phrase.text.trim_end(), PHRASE);
    assert!(phrase.valid && phrase.words.iter().all(|w| w.state == WordState::Known));
}

#[test]
fn close_forgets_everything() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    assert_eq!(s.act(Action::Close), &Screen::Welcome);
    s.act(Action::Connect);
    assert_eq!(s.view.screen, Screen::Welcome, "nothing of the wallet is left");
    s.act(Action::Begin);
    let Screen::Import { phrase } = &s.view.screen else { panic!() };
    assert!(phrase.text.is_empty());
}

#[test]
fn a_radio_coming_on_pauses_everything() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    assert!(s.camera && s.awake);
    let Screen::Offline { wallet_open: true, .. } =
        s.act(Action::Radios { wifi: RadioState::On, bluetooth: OFF, cellular: OFF, network: OFF }).clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    assert!(!s.camera && !s.awake, "the camera stops while the phone is online");
    assert!(s.core.scan(camera_frame(&[0], 1, 1)).is_none(), "and nothing is read");
    assert!(matches!(
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF }),
        Screen::Scan { .. }
    ));
    assert!(s.camera, "offline again: the scan resumes");
}

#[test]
fn connect_shows_addresses_only() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Account { index: 1 });
    s.act(Action::Connect);
    s.act(Action::ConnectScope { all: false });
    s.act(Action::ToggleNetwork { network: NetworkKind::Bitcoin });
    let Screen::Code { json, .. } = s.act(Action::ShowAccounts).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(s.awake);
    let read = s.read_code();
    assert_eq!(read, json, "the code carries exactly the JSON the screen shows");
    let Message::Accounts(accounts) = Message::parse(read.as_bytes()).unwrap() else { panic!() };
    let networks: Vec<Network> = accounts.iter().map(|a| a.network).collect();
    assert_eq!(networks, vec![Network::Evm], "Bitcoin was deselected");
    assert!(accounts.iter().all(|a| a.index == 1));
    assert_eq!(accounts[0].address, "0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8");
    assert!(matches!(s.act(Action::Done), Screen::Home { index: 1, .. }));
    assert!(s.core.code_frame(AREA).is_none(), "leaving the code screen stops the code");
    assert!(!s.awake);
}

#[test]
fn connect_shows_the_page_of_100_accounts_the_wheel_is_on() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    let Screen::Connect { scopes, .. } = s.act(Action::Connect).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(scopes.iter().any(|c| c.all && c.selected), "all accounts is the default");
    let Screen::Code { json, caption, .. } = s.act(Action::ShowAccounts).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(caption.starts_with("Accounts #0 to #99"), "{caption}");
    let started = std::time::Instant::now();
    let read = s.read_code();
    assert_eq!(read, json, "the camera reads back exactly the JSON on screen");
    let Message::Accounts(accounts) = Message::parse(read.as_bytes()).unwrap() else { panic!() };
    assert_eq!(accounts.len(), 200);
    let w = wallet(PHRASE, "");
    for (k, a) in accounts.iter().enumerate() {
        assert_eq!(a.index as usize, k / 2);
        assert_eq!(a.address, w.address(a.network, a.index).unwrap());
    }
    eprintln!("200 addresses read back from the code in {:?}", started.elapsed());

    // the wheel at #150: the page is #100 to #199
    s.act(Action::Done);
    s.act(Action::Account { index: 150 });
    let Screen::Connect { scopes, .. } = s.act(Action::Connect).clone() else {
        panic!("{:?}", s.view.screen)
    };
    let page = scopes.iter().find(|c| c.all).unwrap();
    assert_eq!(page.title, "Accounts #100 to #199");
    let Screen::Code { json, caption, .. } = s.act(Action::ShowAccounts).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(caption.starts_with("Accounts #100 to #199"), "{caption}");
    let Message::Accounts(accounts) = Message::parse(json.as_bytes()).unwrap() else { panic!() };
    assert_eq!(accounts.len(), 200);
    assert!(accounts.iter().all(|a| (100..200).contains(&a.index)));
    for a in &accounts {
        assert_eq!(a.address, w.address(a.network, a.index).unwrap());
    }
    // the last account the wheel offers, and its page
    s.act(Action::Done);
    s.act(Action::Account { index: ACCOUNTS - 1 });
    s.act(Action::Connect);
    let Screen::Code { caption, .. } = s.act(Action::ShowAccounts).clone() else { panic!() };
    assert!(caption.starts_with("Accounts #9900 to #9999"), "{caption}");
    // past it, the wheel does not move
    s.act(Action::Done);
    assert!(matches!(s.act(Action::Account { index: ACCOUNTS }), Screen::Home { index: 9999, .. }));
}

#[test]
fn the_code_fills_its_area() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Connect);
    s.act(Action::ConnectScope { all: false });
    s.act(Action::ShowAccounts);
    // one account: the largest cells, 44 across (a 2-cell quiet zone each side), and as tall
    // as a phone's code area allows
    let f = s.core.code_frame(AREA).unwrap();
    assert_eq!((f.width, f.height, f.cell_px), (48, 81, 21));
    // a wide area: a wide code, the same cells
    let f = s.core.code_frame(CodeArea { width: 1800, height: 1080, ..AREA }).unwrap();
    assert_eq!((f.width, f.height), (81, 48));
    // never longer than 2.4 to 1
    let f = s.core.code_frame(CodeArea { width: 1000, height: 9000, ..AREA }).unwrap();
    assert_eq!((f.width, f.height), (48, 109));
    s.act(Action::Back);
    s.act(Action::Back);
    s.act(Action::Connect);
    s.act(Action::ConnectScope { all: true });
    s.act(Action::ShowAccounts);
    // all 100 accounts (about 9 KB) are too many for 4 frames of those: the full density (the
    // reference sender's low, the same at every speed)
    let f = s.core.code_frame(AREA).unwrap();
    assert_eq!((f.width, f.height, f.cell_px), (69, 117, 15));
}

/// Shows the page of 100 accounts, or a signed reply (two transactions, about 0.6 KB).
fn show(s: &mut Shell, large: bool) -> String {
    let screen = if large {
        s.act(Action::Connect);
        s.act(Action::ConnectScope { all: true });
        s.act(Action::ShowAccounts).clone()
    } else {
        s.act(Action::Scan);
        s.film(&evm_request());
        s.act(Action::Sign).clone()
    };
    let Screen::Code { json, .. } = screen else { panic!("{:?}", s.view.screen) };
    json
}

#[test]
fn each_speed_plays_four_colours_with_16_percent_parity_at_its_rate() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    let json = show(&mut s, true);
    // the same cells at every speed (the full density: 65 across)
    for (speed, fps, across) in [(Speed::Slow, 12.0, 65), (Speed::Fast, 20.0, 65), (Speed::Ultra, 30.0, 65)] {
        s.act(Action::Speed { speed });
        let (read, header, rate) = s.read_code_in(AREA);
        assert_eq!(read, json, "{speed:?}: the camera reads the message");
        assert_eq!(header.mode as usize, MODE, "{speed:?}: four colours");
        let share = header.nsym as f32 / header.n as f32;
        assert!((share - 0.16).abs() < 0.01, "{speed:?}: parity {share}");
        assert_eq!(rate, fps, "{speed:?}");
        assert_eq!(header.x, across, "{speed:?}: the full density");
    }
}

#[test]
fn a_speed_plays_at_the_refresh_rate_or_a_whole_fraction_of_it() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    show(&mut s, false);
    for (speed, rates) in [
        (Speed::Slow, [12.0, 11.25, 12.0, 12.0]),
        (Speed::Fast, [20.0, 18.0, 20.0, 18.0]),
        (Speed::Ultra, [30.0, 30.0, 30.0, 28.8]),
    ] {
        s.act(Action::Speed { speed });
        for (hz, fps) in [60.0, 90.0, 120.0, 144.0].into_iter().zip(rates) {
            let f = s.core.code_frame(CodeArea { refresh_hz: hz, ..AREA }).unwrap();
            assert!((f.fps - fps).abs() < 1e-3, "{speed:?} at {hz} Hz: {}", f.fps);
        }
    }
    // a screen that does not say counts as 60 Hz (Ultra: 30)
    assert_eq!(s.core.code_frame(CodeArea { refresh_hz: 0.0, ..AREA }).unwrap().fps, 30.0);
}

#[test]
fn a_short_reply_keeps_its_large_cells_at_every_speed() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    let json = show(&mut s, false);
    for speed in SPEEDS {
        s.act(Action::Speed { speed });
        // 44 across, as many down as the area's shape gives: 21 px (1.3 mm) a cell
        let f = s.core.code_frame(AREA).unwrap();
        assert_eq!((f.width, f.height, f.cell_px), (48, 81, 21), "{speed:?}");
        let (read, header, _) = s.read_code_in(AREA);
        assert_eq!(read, json, "{speed:?}");
        assert_eq!((header.x, header.y), (44, 77), "{speed:?}");
    }
}

#[test]
fn the_speed_is_chosen_on_the_code_screen_and_kept() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    show(&mut s, false);
    let speeds = |s: &Shell| {
        let Screen::Code { speeds, .. } = &s.view.screen else { panic!("{:?}", s.view.screen) };
        let labels: Vec<_> = speeds.iter().map(|c| format!("{} · {}", c.label, c.detail)).collect();
        let chosen: Vec<_> = speeds.iter().filter(|c| c.selected).map(|c| c.speed).collect();
        (labels, chosen)
    };
    let (labels, chosen) = speeds(&s);
    assert_eq!(labels, ["Slow · Easiest to read", "Fast · For most cameras", "Ultra · Needs a fast camera"]);
    assert_eq!(chosen, [Speed::Fast], "Fast until another is chosen");
    s.act(Action::Speed { speed: Speed::Ultra });
    assert_eq!(speeds(&s).1, [Speed::Ultra]);
    // a new transfer at once: its rate follows the speed, its cells stay
    s.act(Action::Done);
    show(&mut s, true);
    assert_eq!(speeds(&s).1, [Speed::Ultra], "kept for the next code");
    let f = s.core.code_frame(AREA).unwrap();
    assert_eq!((f.width, f.fps), (69, 30.0));
    s.act(Action::Speed { speed: Speed::Slow });
    let f = s.core.code_frame(AREA).unwrap();
    assert_eq!((f.width, f.fps), (69, 12.0));
    s.act(Action::Language { language: Language::Zh });
    let (labels, _) = speeds(&s);
    assert_eq!(labels, ["慢 · 最容易读取", "快 · 适合大多数摄像头", "超快 · 需要高速摄像头"]);
    // closing the wallet keeps it too: it is how the screen draws, not a secret
    s.act(Action::Close);
    s.open(PHRASE, "");
    show(&mut s, false);
    assert_eq!(speeds(&s).1, [Speed::Slow]);
}

/// A message of about 1 MiB (PROTOCOL §2.6), as hex that compresses to about half.
fn large_message() -> Vec<u8> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = String::from("{\"airkeys\":1,\"data\":\"");
    while out.len() < (1 << 20) - 8 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        out.push_str(&format!("{:02x}", seed as u8));
    }
    out.push_str("\"}");
    out.into_bytes()
}

/// A phone's code area, a laptop's window under a line of text and a row of buttons (1440 ×
/// 710 CSS px at 2×, 0.125 mm a device pixel), a 27-inch 4K monitor's whole screen.
const AREAS: [Area; 3] = [
    Area { width: 1080.0, height: 1800.0, scale: 2.75, mm_per_px: 25.4 / 400.0 },
    Area { width: 2880.0, height: 1420.0, scale: 2.0, mm_per_px: 0.125 },
    Area { width: 3840.0, height: 2000.0, scale: 1.5, mm_per_px: 0.16 },
];

#[test]
fn a_large_message_takes_the_full_density() {
    let message = large_message();
    let prepared = prepare(&message, "airkeys-sign.json", true);
    for area in AREAS {
        let g = grid(&prepared, area);
        assert_eq!(g, full(area), "{area:?}");
        assert!(frames_to_read(&prepared, g.x, g.y) > READ_FRAMES);
        // whole pixels a cell, inside the area, within Lumen's limits
        assert!((g.x + 4) * g.s <= area.width as usize && (g.y + 4) * g.s <= area.height as usize);
        assert!((MIN_DIM..=MAX_DIM).contains(&g.x) && (MIN_DIM..=MAX_DIM).contains(&g.y));
        assert!(g.x.max(g.y) as f64 <= 2.4 * g.x.min(g.y) as f64);
    }
    // the laptop: 108 across the short side (150 × 0.72, the reference's "low")
    let g = grid(&prepared, AREAS[1]);
    assert_eq!((g.x, g.y), (234, 112));
}

#[test]
fn every_planned_stream_decodes() {
    let small = evm_request().into_bytes();
    let accounts = {
        let mut s = Shell::new();
        s.open(PHRASE, "");
        show(&mut s, true).into_bytes()
    };
    let large = large_message();
    for message in [&small, &accounts, &large] {
        let prepared = prepare(message, "airkeys-sign.json", true);
        for area in AREAS {
            let g = grid(&prepared, area);
            let mut tx = Sender::new(&prepared, MODE, ECC, g.x, g.y, 0x2a2a, 0).unwrap();
            let mut rx = Receiver::new();
            let mut frames = 0;
            let bytes = loop {
                frames += 1;
                assert!(frames < 2000, "{g:?}: not read");
                for packet in tx.next_packets() {
                    rx.push(&packet);
                }
                if let Some(Finish::File { bytes, .. }) = rx.try_finish() {
                    break bytes;
                }
            };
            assert_eq!(&bytes, message, "{g:?}");
            if message.len() < 1000 {
                assert!(frames <= READ_FRAMES, "a reply in {frames} frames");
            }
        }
    }
}

#[test]
fn the_wheel_offers_accounts_0_to_9999() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    assert_eq!(airkeys::runtime::account_count(), 10_000);
    let Screen::Home { index: 150, accounts, page } = s.act(Action::Account { index: 150 }).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(accounts.iter().all(|a| a.index == 150 && a.path.ends_with("/150'")));
    // the wheel shows the page that holds it, a hundred numbers
    assert_eq!((page.first, page.last, page.label.as_str()), (100, 199, "#100 – #199"));
    assert!(page.previous && page.next);
    // turning the page: its first account
    let Screen::Home { index: 200, .. } = s.act(Action::Page { next: true }).clone() else {
        panic!("{:?}", s.view.screen)
    };
    let Screen::Home { index: 100, .. } = s.act(Action::Page { next: false }).clone() else {
        panic!("{:?}", s.view.screen)
    };
    s.act(Action::Page { next: false });
    let Screen::Home { index: 0, page, .. } = s.act(Action::Page { next: false }).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert!(!page.previous, "no page before the first");
    let Screen::Home { page, .. } = s.act(Action::Account { index: 9999 }).clone() else { panic!() };
    assert_eq!((page.first, page.next), (9900, false));
    let Screen::Home { index: 9900, .. } = s.act(Action::Page { next: true }).clone() else {
        panic!("{:?}", s.view.screen)
    };
    s.act(Action::Account { index: 150 });
    assert!(
        matches!(s.act(Action::Account { index: 10_000 }), Screen::Home { index: 150, .. }),
        "past the wheel: ignored"
    );
}

fn evm_request() -> String {
    r#"{"airkeys":1,"type":"sign","id":"flow-1","network":"evm","chainId":8453,"from":{"index":0,"address":"0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158"},"txs":[{"to":{"address":"0x000000000000000000000000000000000000dEaD"},"amount":"25000000","token":{"address":"0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913","symbol":"USDC","decimals":6},"nonce":4,"gas":90000,"maxFeePerGas":"2000000000","maxPriorityFeePerGas":"1000000"},{"to":{"index":1},"amount":"300000000000000000","nonce":5,"gas":21000,"maxFeePerGas":"2000000000","maxPriorityFeePerGas":"2000000000"}]}"#.to_string()
}

#[test]
fn scan_review_sign_show() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    let Screen::Scan { title, .. } = s.act(Action::Scan).clone() else { panic!() };
    assert_eq!(title, "Scan request");
    assert!(s.camera && !s.private);
    let request = evm_request();
    s.film(&request);
    assert!(!s.camera, "the camera turns off once the request is in");
    let Screen::Review { review } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(review.chain, "Base");
    assert_eq!(review.transfers.len(), 2);
    let t = &review.transfers;
    assert_eq!((t[0].amount.as_str(), t[0].asset.as_str(), t[0].verified), ("25", "USDC", true));
    assert_eq!((t[1].amount.as_str(), t[1].own_index), ("0.3", Some(1)));
    assert_eq!(review.fee, "≤ 0.000222 ETH");
    assert_eq!(review.hold_label, "Hold to sign 2 transactions");
    assert_eq!(review.transfers[1].label.as_deref(), Some("2 of 2"));
    assert!(review.warnings.is_empty());
    assert!(review.notices[0].contains("reveals the public key of EVM account #0"));

    let Screen::Code { json, .. } = s.act(Action::Sign).clone() else { panic!("{:?}", s.view.screen) };
    let read = s.read_code();
    assert_eq!(read, json);
    // the same request signed by the wallet library directly
    let Message::Sign(r) = Message::parse(request.as_bytes()).unwrap() else { panic!() };
    let w = wallet(PHRASE, "");
    let direct = airkeys_wallet::review(&r, &w).unwrap().sign(&w).unwrap();
    assert_eq!(Message::parse(read.as_bytes()).unwrap(), Message::Signed(direct));
    assert!(matches!(s.act(Action::Done), Screen::Home { .. }));
}

#[test]
fn refuses_a_request_for_another_wallet() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    s.film(
        &evm_request().replace(
            "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158",
            "0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8",
        ),
    );
    let Screen::Refused { title, message } = &s.view.screen else { panic!("{:?}", s.view.screen) };
    assert_eq!(title, "Airkeys will not sign this");
    assert!(message.contains("another wallet"));
    // an accounts message is not a request
    s.act(Action::Done);
    s.act(Action::Scan);
    s.film(r#"{"airkeys":1,"type":"accounts","accounts":[{"network":"evm","index":0,"address":"0x00"}]}"#);
    assert!(matches!(&s.view.screen, Screen::Refused { title, .. } if title == "This is not a request"));
}

// ---------------------------------------------------------------- passkeys (PROTOCOL §9)

/// The passkey test vectors (PROTOCOL §9, see `core/wallet/src/passkey_vectors.rs`): whole
/// exchanges with a SignThis signing page, every byte of each.
fn exchange(name: &str) -> serde_json::Value {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("../../wallet/tests/data/signthis-airkeys-vectors.json")).unwrap();
    all["exchanges"][name].clone()
}

fn json_of(x: &serde_json::Value, key: &str) -> String {
    x[key].as_str().unwrap().to_string()
}

/// Films the page's `airkeys-passkey.json` of an exchange, after opening the test wallet.
fn passkey_request(s: &mut Shell, x: &serde_json::Value) -> PasskeyView {
    s.open(PHRASE, "");
    s.act(Action::Scan);
    s.film(&json_of(x, "airkeys-passkey.json"));
    assert!(!s.camera, "the camera turns off once the request is in");
    let Screen::Passkey { passkey } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    passkey
}

fn type_nickname(s: &mut Shell, again: bool, text: &str) -> PasskeyView {
    let Screen::Passkey { passkey } = s.act(Action::NicknameInput { again, text: text.into() }).clone()
    else {
        panic!("{:?}", s.view.screen)
    };
    passkey
}

/// Signs and reads the reply off the phone's screen with the reference scanner.
fn sign_and_read(s: &mut Shell) -> (String, String) {
    let Screen::Code { title, caption, json, .. } = s.act(Action::Sign).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert_eq!(title, "Signed");
    assert_eq!(s.read_code(), json, "the camera reads exactly the JSON on screen");
    (json, caption)
}

#[test]
fn passkey_one_credential_named_is_confirmed() {
    let x = exchange("getOneCredential");
    let mut s = Shell::new();
    let p = passkey_request(&mut s, &x);
    assert_eq!(p.title, "Sign with a passkey");
    assert_eq!(p.compare, json_of(&x, "phoneShows"), "site · mark · hash digits");
    assert_eq!(p.compare, "localhost · 2bd806c9 · f86398f8");
    assert!(p.statement.contains("cannot read") && p.statement.contains("SignThis page"), "{}", p.statement);
    assert!(p.statement.contains("like a security key"));
    assert!(p.fields.is_empty() && p.can_sign && p.problem.is_none() && p.notices.is_empty());
    assert!(p.hint.contains("nothing to type"), "{}", p.hint);
    assert!(
        p.details
            .iter()
            .any(|d| d.value == "m/65738275'/8075'/7'/735577801'/2131624111'/438289202'/262628265'"),
        "{:?}",
        p.details
    );
    assert!(!s.private && !s.awake, "a nickname is not a secret");
    let (json, caption) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "airkeys-passkey-signed.json"), "byte for byte the reply SignThis expects");
    assert!(caption.contains("no key"), "{caption}");
    assert!(s.awake, "the screen stays on while the code shows");
    assert!(matches!(s.act(Action::Done), Screen::Home { .. }));
}

#[test]
fn passkey_sign_in_types_the_nickname() {
    let x = exchange("getNoCredential");
    let mut s = Shell::new();
    let p = passkey_request(&mut s, &x);
    assert_eq!(p.fields.len(), 1);
    assert_eq!(p.fields[0].label, "Nickname");
    assert!(!p.can_sign && p.problem.is_none(), "nothing typed yet: nothing wrong yet");
    assert_eq!(p.compare, "localhost · ········ · 7a2549c4");
    assert!(
        p.hint.contains("1 to 32 letters a–z and digits 0–9") && p.hint.contains("check the mark"),
        "{}",
        p.hint
    );
    // capitals become small letters as they are typed, and the field shows it
    let p = type_nickname(&mut s, false, "ALICE2");
    assert_eq!(p.fields[0].text, "alice2", "folded, shown in clear");
    assert_eq!(p.compare, json_of(&x, "phoneShows"));
    assert!(p.can_sign);
    let (json, _) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "airkeys-passkey-signed.json"));
}

/// The field folds A–Z and nothing else; anything else stays on screen and is refused, never
/// stripped or mapped (the passkey vectors' folding examples and rejected texts).
#[test]
fn a_nickname_field_folds_capitals_and_refuses_the_rest() {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("../../wallet/tests/data/signthis-airkeys-vectors.json")).unwrap();
    let mut s = Shell::new();
    passkey_request(&mut s, &exchange("getNoCredential"));
    for x in all["inputFieldFolding"].as_array().unwrap() {
        let p = type_nickname(&mut s, false, x["typed"].as_str().unwrap());
        assert_eq!(p.fields[0].text, x["fieldShows"].as_str().unwrap());
        assert_eq!(p.can_sign, x["isNickname"].as_bool().unwrap(), "{x}");
        assert_eq!(p.problem.is_some(), !p.can_sign, "{x}");
    }
    for x in all["notNicknames"].as_array().unwrap() {
        let text = x["text"].as_str().unwrap();
        let p = type_nickname(&mut s, false, text);
        // capitals alone fold into a nickname ("Alice", "ALICE2"): that is the field's one rule
        let folded_ok = text.chars().all(|c| c.is_ascii_alphanumeric()) && (1..=32).contains(&text.len());
        assert_eq!(p.can_sign, folded_ok, "{x}");
        if !folded_ok && !text.is_empty() {
            assert!(p.problem.is_some(), "{x}");
            assert_eq!(p.fields[0].text.chars().count(), text.chars().count(), "nothing stripped: {x}");
        }
    }
    let p = type_nickname(&mut s, false, "ali ce");
    assert_eq!(
        p.problem.as_deref(),
        Some("“ ” cannot be in a nickname: use only letters a–z and digits 0–9.")
    );
    let p = type_nickname(&mut s, false, &"a".repeat(33));
    assert_eq!(p.problem.as_deref(), Some("A nickname has at most 32 characters; this one has 33."));
}

#[test]
fn passkey_create_takes_the_nickname_twice() {
    let x = exchange("create");
    let mut s = Shell::new();
    let p = passkey_request(&mut s, &x);
    assert_eq!(p.title, "Create a passkey");
    assert_eq!(p.fields.iter().map(|f| f.again).collect::<Vec<_>>(), [false, true]);
    assert!(p.fields.iter().all(|f| f.text.is_empty()), "nothing prefilled");
    assert!(p.notices.iter().any(|n| n == "The site suggests the nickname “alice”."), "{:?}", p.notices);
    assert!(
        p.notices.iter().any(|n| n.contains("public key") && n.contains("reveals nothing")),
        "{:?}",
        p.notices
    );
    assert_eq!(p.hold_label, "Hold to create passkey");
    // once: the mark shows, but it cannot be signed yet
    let p = type_nickname(&mut s, false, "Alice");
    assert_eq!(p.compare, json_of(&x, "phoneShows"));
    assert!(!p.can_sign && p.problem.is_none() && p.warnings.is_empty(), "the same as suggested: {p:?}");
    // a typo the second time
    let p = type_nickname(&mut s, true, "alise");
    assert_eq!(p.problem.as_deref(), Some("The two nicknames are not the same."));
    assert!(!p.can_sign);
    assert!(matches!(s.act(Action::Sign), Screen::Passkey { .. }), "nothing signed");
    assert!(s.view.toast.is_some());
    s.act(Action::DismissToast);
    // another valid nickname than the site suggests: said, and the person may go on
    type_nickname(&mut s, false, "alice2");
    let p = type_nickname(&mut s, true, "alice2");
    assert!(p.can_sign && p.problem.is_none());
    assert_eq!(
        p.warnings,
        [
            "The site suggests “alice”, also a valid nickname. “alice” and “alice2” are two different passkeys: keep the one you mean."
        ]
    );
    type_nickname(&mut s, false, "alice");
    let p = type_nickname(&mut s, true, "ALICE");
    assert!(p.can_sign && p.warnings.is_empty(), "{p:?}");
    let (json, caption) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "airkeys-passkey-signed.json"));
    assert!(caption.contains("public key"), "{caption}");
}

#[test]
fn passkey_create_with_a_suggestion_that_is_no_nickname() {
    let x = exchange("createWithUnusableSuggestion");
    let mut s = Shell::new();
    let p = passkey_request(&mut s, &x);
    let unusable = "The site suggested the name “Dev Alice”, which cannot be used as typed: a nickname is 1 to 32 letters a–z and digits 0–9. Choose one yourself.";
    assert_eq!(p.warnings, [unusable], "said before anything is typed");
    assert!(p.fields.iter().all(|f| f.text.is_empty()), "nothing prefilled");
    type_nickname(&mut s, false, "alice2");
    let p = type_nickname(&mut s, true, "alice2");
    assert_eq!(p.warnings, [unusable]);
    assert_eq!(p.compare, json_of(&x, "phoneShows"));
    assert!(p.can_sign);
    let (json, _) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "airkeys-passkey-signed.json"));
}

#[test]
fn passkey_several_named_refuses_another_nickname() {
    let x = exchange("getOneCredential");
    let alice2 = "0007f52f81525409ea9dccc8b3f9bc3b1470";
    let request = json_of(&x, "airkeys-passkey.json").replace(
        r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#,
        &format!(r#"["00072bd806c97f0e00af1a1fc3328fa763a9","{alice2}"]"#),
    );
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    s.film(&request);
    let Screen::Passkey { passkey: p } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert!(p.hint.contains("names 2 passkeys"), "{}", p.hint);
    let p = type_nickname(&mut s, false, "alice3");
    assert!(p.problem.unwrap().contains("none of the passkeys"));
    assert!(!p.can_sign);
    assert!(matches!(s.act(Action::Sign), Screen::Passkey { .. }), "nothing signed");
    let p = type_nickname(&mut s, false, "Alice2");
    assert_eq!(p.compare, "localhost · f52f8152 · f86398f8");
    let Screen::Code { json, .. } = s.act(Action::Sign).clone() else { panic!("{:?}", s.view.screen) };
    assert!(json.contains(&format!(r#""credentialId":"{alice2}""#)), "{json}");
}

#[test]
fn passkey_requests_are_refused_or_rejected() {
    let x = exchange("getOneCredential");
    let mut s = Shell::new();
    passkey_request(&mut s, &x);
    assert!(matches!(s.act(Action::Reject), Screen::Home { .. }));
    s.act(Action::Scan);
    s.film(&json_of(&x, "airkeys-passkey.json"));
    assert!(matches!(s.act(Action::Back), Screen::Home { .. }));
    for (bad, why) in [
        (
            json_of(&x, "airkeys-passkey.json").replace(r#""localhost""#, r#""LocalHost""#),
            "not a domain name",
        ),
        (json_of(&x, "airkeys-passkey.json").replace("00072bd806c9", "00092bd806c9"), "algorithm"),
        (json_of(&exchange("create"), "airkeys-passkey.json").replace("[-7]", "[-257]"), "algorithm"),
    ] {
        s.act(Action::Scan);
        s.film(&bad);
        let Screen::Refused { title, message } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
        assert_eq!(title, "Airkeys will not sign this");
        assert!(message.contains(why), "{message}");
        s.act(Action::Done);
    }
    // a malformed one is not an Airkeys request
    s.act(Action::Scan);
    s.film(&json_of(&x, "airkeys-passkey.json").replace("}", r#","extra":1}"#));
    assert!(matches!(&s.view.screen, Screen::Refused { title, .. } if title == "Not an Airkeys request"));
    s.act(Action::Done);
    // the phone's own reply is not a request
    s.act(Action::Scan);
    s.film(&json_of(&x, "airkeys-passkey-signed.json"));
    let Screen::Refused { title, message } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(title, "This is not a request");
    assert!(message.contains("“passkey-signed”"), "{message}");
}

#[test]
fn a_passkey_request_speaks_chinese() {
    let x = exchange("createWithUnusableSuggestion");
    let mut s = Shell::new();
    passkey_request(&mut s, &x);
    type_nickname(&mut s, false, "alice2");
    type_nickname(&mut s, true, "alise2");
    let Screen::Passkey { passkey: zh } = in_chinese(&mut s).screen else { panic!() };
    assert_eq!(zh.title, "创建通行密钥");
    assert!(zh.statement.contains("读不懂") && zh.statement.contains("SignThis"), "{}", zh.statement);
    assert_eq!(zh.problem.as_deref(), Some("两次输入的昵称不一样。"));
    assert_eq!(zh.compare, json_of(&x, "phoneShows"), "the line to compare is the same in every language");
    assert_eq!(zh.fields[1].text, "alise2");
    assert!(
        zh.warnings[0].contains("“Dev Alice”") && zh.warnings[0].contains("不能照原样使用"),
        "{:?}",
        zh.warnings
    );
    for t in
        [&zh.compare_hint, &zh.hint, &zh.hold_label, &zh.reject_label, &zh.notices[0], &zh.fields[0].label]
    {
        assert!(chinese(t), "{t}");
    }
    // the other notes, in Chinese
    type_nickname(&mut s, true, "ali ce");
    let Screen::Passkey { passkey: zh } = s.view.screen.clone() else { panic!() };
    assert_eq!(zh.problem.as_deref(), Some("两次输入的昵称不一样。"));
    type_nickname(&mut s, false, "ali ce");
    let Screen::Passkey { passkey: zh } = s.view.screen.clone() else { panic!() };
    assert_eq!(zh.problem.as_deref(), Some("昵称里不能有“ ”：只能用字母 a–z 和数字 0–9。"));
    s.act(Action::Language { language: Language::En });
    type_nickname(&mut s, false, "alice2");
    type_nickname(&mut s, true, "alice2");
    s.act(Action::Language { language: Language::Zh });
    let Screen::Code { title, caption, json, .. } = s.act(Action::Sign).clone() else { panic!() };
    assert_eq!(title, "已签名");
    assert!(caption.contains("公钥"), "{caption}");
    assert_eq!(
        json,
        json_of(&x, "airkeys-passkey-signed.json"),
        "what is signed does not depend on the language"
    );
    // a suggestion that differs, in Chinese
    let mut s = Shell::new();
    passkey_request(&mut s, &exchange("create"));
    type_nickname(&mut s, false, "alice2");
    s.act(Action::Language { language: Language::Zh });
    let Screen::Passkey { passkey: zh } = s.view.screen.clone() else { panic!() };
    assert_eq!(
        zh.warnings,
        ["网站建议“alice”，它也是有效的昵称。“alice”和“alice2”是两个不同的通行密钥：请用你想要的那个。"]
    );
}

/// The air gap holds on the passkey screen too: nothing is typed or signed while a radio is on.
#[test]
fn a_passkey_request_waits_for_the_phone_to_be_offline() {
    let x = exchange("getNoCredential");
    for radios in radios_not_off() {
        let mut s = Shell::new();
        passkey_request(&mut s, &x);
        type_nickname(&mut s, false, "alice2");
        s.act(radios.clone());
        for a in [Action::Sign, Action::NicknameInput { again: false, text: "x".into() }, Action::Reject] {
            assert!(matches!(s.act(a), Screen::Offline { wallet_open: true, .. }), "{radios:?}");
        }
        assert!(s.core.code_frame(AREA).is_none(), "{radios:?}: no code drawn");
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF });
        let Screen::Passkey { passkey } = s.view.screen.clone() else {
            panic!("{radios:?}: {:?}", s.view.screen)
        };
        assert_eq!(passkey.fields[0].text, "alice2", "{radios:?}: as it was, unsigned");
    }
}

// ---------------------------------------------------------------- typed data and messages (PROTOCOL §10)

/// A case of the evm-sign test vectors (PROTOCOL §10, see `core/wallet/src/evm_sign_vectors.rs`).
fn evm_vector(list: &str, name: &str) -> serde_json::Value {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("../../wallet/tests/data/evm-sign-vectors.json")).unwrap();
    all[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == name)
        .unwrap_or_else(|| panic!("{name}"))
        .clone()
}

/// Films the request of a valid vector, after opening the test wallet.
fn evm_sign_request(s: &mut Shell, name: &str) -> (EvmSignView, serde_json::Value) {
    let x = evm_vector("valid", name);
    s.open(PHRASE, "");
    s.act(Action::Scan);
    s.film(&json_of(&x, "request"));
    assert!(!s.camera, "the camera turns off once the request is in");
    let Screen::EvmSign { sign } = s.view.screen.clone() else { panic!("{name}: {:?}", s.view.screen) };
    (sign, x)
}

fn field<'a>(v: &'a EvmSignView, label: &str) -> &'a airkeys::view::SignField {
    v.fields.iter().find(|f| f.label == label).unwrap_or_else(|| panic!("no {label}: {:?}", v.fields))
}

#[test]
fn evm_sign_a_safe_transaction() {
    let mut s = Shell::new();
    let (v, x) = evm_sign_request(&mut s, "safeTokenTransfer");
    assert_eq!(v.title, "Safe transaction");
    assert_eq!(v.digits, json_of(&x, "digits"), "the digits the wallet and Elume show");
    assert_eq!(v.digits, "795ac3d2");
    assert!(
        v.statement.contains("cannot read") && v.statement.contains("Elume (elume.dev)"),
        "{}",
        v.statement
    );
    assert!(v.statement.contains("does not decode its data"), "{}", v.statement);
    assert!(v.digits_hint.contains("same"), "{}", v.digits_hint);
    assert_eq!((v.account.as_str(), v.from_index), ("Signs with account #0", 0));
    assert_eq!(v.from_address, "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158");
    let labels: Vec<&str> = v.fields.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, ["Safe", "Network", "To", "Value", "Operation", "Data"]);
    let safe = field(&v, "Safe");
    assert_eq!(
        (safe.value.as_str(), safe.address),
        ("0x4F2083f5fBede34C2714aFfb3105539775f7FE64", true),
        "whole"
    );
    assert_eq!(field(&v, "Network").value, "Ethereum · chain 1");
    assert_eq!(field(&v, "To").value, "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48");
    assert_eq!(field(&v, "Value").value, "0 ETH");
    assert_eq!((field(&v, "Operation").value.as_str(), field(&v, "Operation").danger), ("Call", false));
    assert_eq!(field(&v, "Data").value, "68 bytes, not decoded by the phone");
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    assert!(
        v.notices.iter().any(|n| n.contains("reveals the public key of EVM account #0")),
        "{:?}",
        v.notices
    );
    assert_eq!(v.details[0].value, json_of(&x, "digest"), "the whole digest, first");
    assert!(v.message.is_none() && !v.testnet);
    assert!(!s.private, "nothing secret on screen");
    assert!(s.core.code_frame(AREA).is_none(), "nothing leaves the phone while reviewing");

    let Screen::Code { title, caption, json, .. } = s.act(Action::Sign).clone() else {
        panic!("{:?}", s.view.screen)
    };
    assert_eq!(title, "Signed");
    assert_eq!(caption, "Show this to the wallet that asked. It holds the signature and no key.");
    assert_eq!(s.read_code(), json, "the camera reads exactly the JSON on screen");
    assert_eq!(json, json_of(&x, "reply"), "byte for byte the vectors' reply");
    assert!(matches!(s.act(Action::Done), Screen::Home { .. }));
}

#[test]
fn evm_sign_a_delegatecall_is_marked() {
    let mut s = Shell::new();
    let (v, x) = evm_sign_request(&mut s, "safeMultiSend");
    let op = field(&v, "Operation");
    assert_eq!((op.value.as_str(), op.danger), ("Delegatecall", true));
    assert_eq!(field(&v, "Network").value, "Base · chain 8453");
    assert_eq!(field(&v, "To").value, "0x38869bf66a61cF6bDB996A6aE40D5853Fd43B526");
    assert!(
        v.warnings[0].starts_with(
            "Delegatecall: the code at 0x38869bf66a61cF6bDB996A6aE40D5853Fd43B526 runs as the Safe itself"
        ),
        "{:?}",
        v.warnings
    );
    let (json, _) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "reply"));
    // a refund, and a call to the Safe itself
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "safeEthWithRefund");
    assert_eq!(field(&v, "Value").value, "1.5 ETH");
    assert_eq!(field(&v, "Data").value, "None");
    assert!(
        v.warnings
            .iter()
            .any(|w| w.contains("pays back the gas")
                && w.contains("0x2222222222222222222222222222222222222222")),
        "{:?}",
        v.warnings
    );
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "safeAddOwner");
    assert!(v.notices.iter().any(|n| n.contains("calls the Safe itself")), "{:?}", v.notices);
}

#[test]
fn evm_sign_typed_data_that_is_not_a_safe_transaction() {
    let mut s = Shell::new();
    let (v, x) = evm_sign_request(&mut s, "mail");
    assert_eq!(v.title, "Typed data");
    assert_eq!(v.digits, "be609aee", "EIP-712's own example");
    let labels: Vec<&str> = v.fields.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, ["Type", "Domain", "Network", "Contract"]);
    assert_eq!(field(&v, "Type").value, "Mail");
    assert_eq!(field(&v, "Domain").value, "Ether Mail");
    assert_eq!(field(&v, "Contract").value, "0xCcCCccccCCCCcCCCCCCcCcCccCcCCCcCcccccccC");
    assert!(!v.statement.contains("Safe"), "{}", v.statement);
    let (json, _) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "reply"));
    // a SafeTx by name only, and a Safe 1.1 domain: typed data, not a Safe transaction
    for name in ["safeTxLookalike", "safeTxOldDomain"] {
        let mut s = Shell::new();
        let (v, _) = evm_sign_request(&mut s, name);
        assert_eq!((v.title.as_str(), field(&v, "Type").value.as_str()), ("Typed data", "SafeTx"), "{name}");
        assert!(v.fields.iter().all(|f| f.label != "Operation"), "{name}");
    }
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "safeTxOldDomain");
    assert!(v.warnings.iter().any(|w| w.contains("names no chain")), "{:?}", v.warnings);
    // a test network
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "integers");
    assert!(v.testnet);
    assert_eq!(field(&v, "Network").value, "Sepolia · chain 11155111");
    assert!(
        v.details.iter().any(|d| d.label == "Domain salt" && d.value == format!("0x{}", "ab".repeat(32)))
    );
}

#[test]
fn evm_sign_a_message() {
    let mut s = Shell::new();
    let (v, x) = evm_sign_request(&mut s, "messageSiwe");
    assert_eq!(v.title, "Message");
    assert!(v.fields.is_empty());
    let m = v.message.clone().unwrap();
    assert!(!m.hex && m.note.is_none());
    assert!(
        m.text.starts_with("example.com wants you to sign in with your Ethereum account:\n0xF235"),
        "{}",
        m.text
    );
    let (json, _) = sign_and_read(&mut s);
    assert_eq!(json, json_of(&x, "reply"));
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "messageInvisible");
    let m = v.message.unwrap();
    assert_eq!(m.text, "Send⟨U+200B⟩ to⟨U+202E⟩ em", "invisible characters written out");
    assert_eq!(m.note.as_deref(), Some("Invisible characters are written out, as ⟨U+200B⟩."));
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "messageBinary");
    let m = v.message.unwrap();
    assert!(m.hex && m.text == format!("0x{}", (0..32u8).map(|b| format!("{b:02x}")).collect::<String>()));
    assert_eq!(m.note.as_deref(), Some("Not text: shown as hex."));
}

#[test]
fn evm_sign_requests_are_refused_or_rejected() {
    let mut s = Shell::new();
    evm_sign_request(&mut s, "messageText");
    assert!(matches!(s.act(Action::Reject), Screen::Home { .. }));
    s.act(Action::Scan);
    s.film(&json_of(&evm_vector("valid", "messageText"), "request"));
    assert!(matches!(s.act(Action::Back), Screen::Home { .. }), "back rejects too");
    s.act(Action::Scan);
    s.film(&json_of(&evm_vector("refused", "otherWallet"), "request"));
    let Screen::Refused { title, message } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(title, "Airkeys will not sign this");
    assert!(message.contains("another wallet"), "{message}");
    s.act(Action::Done);
    for name in ["memberTwiceInJson", "bareHash", "recursiveType", "badChecksum", "uint8Over"] {
        s.act(Action::Scan);
        s.film(&json_of(&evm_vector("refused", name), "request"));
        assert!(
            matches!(&s.view.screen, Screen::Refused { title, .. } if title == "Not an Airkeys request"),
            "{name}: {:?}",
            s.view.screen
        );
        s.act(Action::Done);
    }
    // the phone's own reply is not a request
    s.act(Action::Scan);
    s.film(&json_of(&evm_vector("valid", "messageText"), "reply"));
    let Screen::Refused { title, message } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert_eq!(title, "This is not a request");
    assert!(message.contains("“evm-signed”"), "{message}");
}

#[test]
fn evm_sign_speaks_chinese() {
    let mut s = Shell::new();
    let (en, x) = evm_sign_request(&mut s, "safeMultiSend");
    let Screen::EvmSign { sign: zh } = in_chinese(&mut s).screen else { panic!() };
    assert_eq!(zh.title, "Safe 交易");
    assert!(
        zh.statement.contains("读不懂") && zh.statement.contains("Elume（elume.dev）"),
        "{}",
        zh.statement
    );
    assert_eq!(zh.digits, en.digits, "the digits are the same in every language");
    assert_eq!(zh.account, "用账户 #0 签名");
    assert_eq!(field(&zh, "操作").value, "委托调用（delegatecall）");
    assert_eq!(field(&zh, "网络").value, "Base · 链 8453");
    assert!(zh.warnings[0].starts_with("委托调用："), "{:?}", zh.warnings);
    assert!(zh.notices[0].contains("EVM 账户 #0 的公钥"), "{:?}", zh.notices);
    for t in [&zh.digits_label, &zh.digits_hint, &zh.hold_label, &zh.reject_label] {
        assert!(chinese(t), "{t}");
    }
    let Screen::Code { title, caption, json, .. } = s.act(Action::Sign).clone() else { panic!() };
    assert_eq!(
        (title.as_str(), caption.as_str()),
        ("已签名", "给发起请求的钱包扫描。里面是签名，没有密钥。")
    );
    assert_eq!(json, json_of(&x, "reply"), "what is signed does not depend on the language");
    // a message's notes, and typed data, in Chinese
    let mut s = Shell::new();
    evm_sign_request(&mut s, "messageBinary");
    let Screen::EvmSign { sign: zh } = in_chinese(&mut s).screen else { panic!() };
    assert_eq!(
        (zh.title.as_str(), zh.message.unwrap().note.as_deref()),
        ("消息", Some("不是文字：以十六进制显示。"))
    );
    let mut s = Shell::new();
    evm_sign_request(&mut s, "emptyDomain");
    let Screen::EvmSign { sign: zh } = in_chinese(&mut s).screen else { panic!() };
    assert_eq!(zh.title, "类型化数据");
    assert_eq!(zh.warnings, ["数据没有指明链：这个签名可能在所有链上都被接受。"]);
}

/// The air gap holds on this screen too: nothing is signed or shown while a radio is on.
#[test]
fn an_evm_sign_request_waits_for_the_phone_to_be_offline() {
    for radios in radios_not_off() {
        let mut s = Shell::new();
        evm_sign_request(&mut s, "safeTokenTransfer");
        s.act(radios.clone());
        for a in [Action::Sign, Action::Reject] {
            assert!(matches!(s.act(a), Screen::Offline { wallet_open: true, .. }), "{radios:?}");
        }
        assert!(s.core.code_frame(AREA).is_none(), "{radios:?}: no code drawn");
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF });
        assert!(matches!(s.view.screen, Screen::EvmSign { .. }), "{radios:?}: as it was, unsigned");
    }
}

// ---------------------------------------------------------------- languages

/// Whether `s` has a Chinese character in it.
fn chinese(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// Switches to Chinese and back, checking that each screen is the same screen in the other
/// language, and that English comes back exactly. Returns the Chinese view.
fn in_chinese(s: &mut Shell) -> ViewModel {
    let english = s.view.clone();
    assert_eq!(english.language, Language::En);
    s.act(Action::Language { language: Language::Zh });
    let zh = s.view.clone();
    assert_eq!(zh.language, Language::Zh);
    assert_eq!(
        std::mem::discriminant(&zh.screen),
        std::mem::discriminant(&english.screen),
        "the same screen"
    );
    s.act(Action::Language { language: Language::En });
    assert_eq!(
        (&s.view.screen, &s.view.toast),
        (&english.screen, &english.toast),
        "English again, unchanged"
    );
    s.act(Action::Language { language: Language::Zh });
    assert_eq!(s.view.screen, zh.screen, "Chinese again, unchanged");
    zh
}

#[test]
fn the_offline_check_and_the_start_speak_chinese() {
    let mut s = Shell::new();
    assert_eq!(s.view.language, Language::En, "English until the shell says otherwise");
    assert_eq!(in_chinese(&mut s).screen, Screen::Welcome, "the welcome screen's words are the shell's");
    // heard while the phone is online, too: the offline check is drawn again
    s.act(Action::Language { language: Language::En });
    s.act(Action::Radios {
        wifi: RadioState::Active,
        bluetooth: RadioState::On,
        cellular: OFF,
        network: OFF,
    });
    let Screen::Offline { radios, .. } = in_chinese(&mut s).screen else { panic!("{:?}", s.view.screen) };
    assert_eq!(radios[1].name, "蓝牙");
    assert_eq!(radios[1].detail.as_deref(), Some("关闭蓝牙。"));
    assert!(radios[0].detail.as_deref().unwrap().contains("Wi-Fi 扫描"), "{:?}", radios[0]);
    assert_eq!(radios[3].name, "网络连接");
    s.act(Action::Language { language: Language::En });
    let Screen::Offline { radios, .. } = &s.view.screen else { panic!() };
    assert_eq!(radios[1].name, "Bluetooth");
    // nothing but the words changed: the phone is still online, and offline it is the start
    s.act(Action::Language { language: Language::Zh });
    assert_eq!(
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF }),
        &Screen::Welcome
    );
}

#[test]
fn the_phrase_and_the_passphrase_speak_chinese() {
    let mut s = Shell::new();
    s.act(Action::Language { language: Language::Zh });
    s.act(Action::Begin);
    s.act(Action::PhraseInput { text: "abandon xyzw abandon ".into() });
    let Screen::Import { phrase } = &s.view.screen else { panic!() };
    assert_eq!(phrase.problem.as_deref(), Some("第 2 个词不在 BIP-39 词表中。"));
    // a refusal kept as a toast follows the language too
    s.act(Action::PhraseDone);
    assert!(chinese(s.view.toast.as_deref().unwrap()), "{:?}", s.view.toast);
    s.act(Action::Language { language: Language::En });
    assert!(s.view.toast.as_deref().unwrap().starts_with("Word 2 is not"), "{:?}", s.view.toast);
    s.act(Action::DismissToast);
    s.act(Action::PhraseInput { text: PHRASE.into() });
    s.act(Action::PhraseDone);
    s.act(Action::PassphraseInput { passphrase: "pässword".into() });
    let Screen::Passphrase { problem: Some(p), .. } = in_chinese(&mut s).screen else { panic!() };
    assert!(p.contains("密码短语") && p.contains("英文键盘"), "{p}");
}

#[test]
fn a_review_speaks_chinese() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    let Screen::Scan { title, hint, .. } = in_chinese(&mut s).screen else { panic!() };
    assert_eq!(title, "扫描请求");
    assert!(hint.contains("网页助手"), "{hint}");
    s.act(Action::Language { language: Language::En });
    assert!(s.camera, "the scan goes on in either language");
    // an unlisted token: a warning; two transactions: a count on the button
    s.film(
        &evm_request().replace(
            "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
            "0x1111111111111111111111111111111111111111",
        ),
    );
    let Screen::Review { review: en } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    assert!(en.warnings[0].contains("is not in Airkeys' token list"), "{:?}", en.warnings);
    let Screen::Review { review: zh } = in_chinese(&mut s).screen else { panic!() };
    assert!(zh.warnings[0].contains("不在 Airkeys 的代币列表中"), "{:?}", zh.warnings);
    assert!(zh.notices[0].contains("EVM 账户 #0 的公钥"), "{:?}", zh.notices);
    assert_eq!(zh.hold_label, "按住签名 2 笔交易");
    assert_eq!(zh.transfers[1].label.as_deref(), Some("第 2 笔，共 2 笔"));
    assert!(zh.details.iter().any(|d| d.label == "每 gas 最高费用"), "{:?}", zh.details);
    // the request itself is untouched: what is signed does not depend on the language
    assert_eq!(
        (zh.fee, zh.transfers[0].to.clone(), zh.transfers[0].amount.clone()),
        (en.fee, en.transfers[0].to.clone(), en.transfers[0].amount.clone())
    );
    let Screen::Code { title, caption, json, .. } = s.act(Action::Sign).clone() else { panic!() };
    assert_eq!(title, "已签名");
    assert!(caption.contains("全部 2 笔交易"), "{caption}");
    s.act(Action::Language { language: Language::En });
    let Screen::Code { title, json: en_json, .. } = s.view.screen.clone() else { panic!() };
    assert_eq!((title.as_str(), en_json), ("Signed", json), "the same code, in either language");
}

#[test]
fn a_refusal_speaks_chinese() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    s.film(
        &evm_request().replace(
            "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158",
            "0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8",
        ),
    );
    let Screen::Refused { title, message } = in_chinese(&mut s).screen else { panic!("{:?}", s.view.screen) };
    assert_eq!(title, "Airkeys 拒绝签名");
    assert!(message.contains("另一个钱包") && message.contains("助记词和密码短语"), "{message}");
    s.act(Action::Language { language: Language::En });
    let Screen::Refused { title, message } = &s.view.screen else { panic!() };
    assert_eq!(title, "Airkeys will not sign this");
    assert!(message.contains("another wallet"));
    // a message the phone sent itself
    s.act(Action::Language { language: Language::Zh });
    s.act(Action::Done);
    s.act(Action::Scan);
    s.film(r#"{"airkeys":1,"type":"accounts","accounts":[{"network":"evm","index":0,"address":"0x00"}]}"#);
    let Screen::Refused { title, message } = &s.view.screen else { panic!() };
    assert_eq!(title, "这不是请求");
    assert!(message.contains("“accounts”"), "{message}");
}

/// What a hostile or broken web app can send, and what a person can type or scan: every
/// refusal comes with its Chinese sentence.
#[test]
fn every_wallet_refusal_has_a_chinese_sentence() {
    let w = wallet(PHRASE, "");
    let btc0 = w.address(Network::Bitcoin, 0).unwrap();
    let evm0 = w.address(Network::Evm, 0).unwrap();
    let (mut errors, mut taken) = (Vec::new(), Vec::new());
    let mut refuse = |json: String| match Message::parse(json.as_bytes()) {
        Err(e) => errors.push(e),
        Ok(Message::Sign(r)) => match airkeys_wallet::review(&r, &w) {
            Err(e) => errors.push(e),
            Ok(_) => taken.push(json),
        },
        Ok(_) => taken.push(json),
    };

    // the message
    for json in [
        "not json".to_string(),
        r#"{"airkeys":2,"type":"sign"}"#.into(),
        r#"{"airkeys":1}"#.into(),
        r#"{"airkeys":1,"type":"hello"}"#.into(),
        r#"{"airkeys":1,"type":"accounts","accounts":[]}"#.into(),
        r#"{"airkeys":1,"type":"accounts","accounts":[{"network":"evm","index":0,"address":"0x0"}],"x":1}"#
            .into(),
        r#"{"airkeys":1,"type":"sign","id":"no spaces allowed","network":"evm"}"#.into(),
        r#"{"airkeys":1,"type":"sign","id":"x","network":"solana"}"#.into(),
        r#"{"airkeys":1,"type":"sign","id":"x","network":"evm","from":{"index":0,"address":"0x0"}}"#.into(),
        format!(r#"{{"airkeys":1,"type":"accounts","pad":"{}"}}"#, "x".repeat(1 << 20)),
    ] {
        refuse(json);
    }

    // EVM requests: one transaction, one field changed
    let evm = |tx: &str, chain: u64, from: &str| {
        format!(
            r#"{{"airkeys":1,"type":"sign","id":"x","network":"evm","chainId":{chain},"from":{{"index":0,"address":"{from}"}},"txs":[{tx}]}}"#
        )
    };
    let tx = |fields: &str| {
        let base = r#""to":{"address":"0x000000000000000000000000000000000000dEaD"},"amount":"1","nonce":0,"gas":21000,"maxFeePerGas":"2000000000","maxPriorityFeePerGas":"1000000""#;
        let mut v: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&format!("{{{base}}}")).unwrap();
        let change: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&format!("{{{fields}}}")).unwrap();
        for (k, x) in change {
            if x.is_null() {
                v.remove(&k);
            } else {
                v.insert(k, x);
            }
        }
        serde_json::Value::Object(v).to_string()
    };
    let foreign = "0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8";
    for (fields, from) in [
        ("", foreign),
        (r#""amount":"0""#, &*evm0),
        (r#""to":{}"#, &evm0),
        (r#""to":{"index":0}"#, &evm0),
        (&format!(r#""to":{{"address":"{}"}}"#, evm0.to_lowercase()), &evm0),
        (r#""to":{"index":2147483648}"#, &evm0),
        (r#""to":{"index":1,"address":"0x000000000000000000000000000000000000dEaD"}"#, &evm0),
        (r#""to":{"address":"0x12"}"#, &evm0),
        (r#""to":{"address":"0x000000000000000000000000000000000000DeAd"}"#, &evm0),
        (r#""gas":20999"#, &evm0),
        (r#""maxPriorityFeePerGas":"3000000000""#, &evm0),
        (r#""maxPriorityFeePerGas":null"#, &evm0),
        (
            r#""maxFeePerGas":null,"maxPriorityFeePerGas":null,"gasPrice":"340282366920938463463374607431768211456""#,
            &evm0,
        ),
        (r#""maxFeePerGas":"340282366920938463463374607431768211456""#, &evm0),
        (r#""amount":"340282366920938463463374607431768211456""#, &evm0),
        (
            r#""maxFeePerGas":"340282366920938463463374607431768211455","maxPriorityFeePerGas":"1","gas":21000"#,
            &evm0,
        ),
        (r#""amount":"01""#, &evm0),
        (r#""amount":"1e18""#, &evm0),
        (&format!(r#""amount":"{}""#, "9".repeat(80)), &evm0),
        (
            r#""token":{"address":"0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913","symbol":"USD C","decimals":6}"#,
            &evm0,
        ),
        (
            r#""token":{"address":"0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913","symbol":"USDC","decimals":37}"#,
            &evm0,
        ),
        (
            r#""token":{"address":"0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913","symbol":"USDT","decimals":6}"#,
            &evm0,
        ),
        (r#""token":{"address":"0x12","symbol":"USDC","decimals":6}"#, &evm0),
    ] {
        refuse(evm(&tx(fields), 8453, from));
    }
    let from = &evm0;
    refuse(evm(&format!("{},{}", tx(""), tx(r#""nonce":2"#)), 8453, from));
    refuse(evm(&vec![tx(""); 17].join(","), 8453, from));
    refuse(evm(
        &format!(
            "{},{}",
            tx(
                r#""maxFeePerGas":"340282366920938463463374607431768211455","maxPriorityFeePerGas":"1","gas":1"#
            ),
            tx(r#""nonce":1"#)
        ),
        1,
        from,
    ));
    refuse(format!(
        r#"{{"airkeys":1,"type":"sign","id":"x","network":"evm","chainId":1,"from":{{"index":2147483648,"address":"{from}"}},"txs":[{}]}}"#,
        tx("")
    ));

    // Bitcoin requests: one coin of account #0, its outputs changed
    let script = bitcoin::parse_address(&btc0).unwrap().script;
    let prev = |value: u64, script: &[u8]| {
        let mut t = vec![2, 0, 0, 0, 1];
        t.extend_from_slice(&[7; 32]);
        t.extend_from_slice(&[0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 1]);
        t.extend_from_slice(&value.to_le_bytes());
        t.push(script.len() as u8);
        t.extend_from_slice(script);
        t.extend_from_slice(&[0; 4]);
        let id = bitcoin::txid_hex(&bitcoin::parse_tx(&t).unwrap().txid);
        (t.iter().map(|b| format!("{b:02x}")).collect::<String>(), id)
    };
    let (raw, txid) = prev(100_000, &script);
    let btc = |inputs: String, outputs: &str| {
        format!(
            r#"{{"airkeys":1,"type":"sign","id":"x","network":"bitcoin","from":{{"index":0,"address":"{btc0}"}},"inputs":[{inputs}],"outputs":[{outputs}]}}"#
        )
    };
    let input = |txid: &str, vout: u32, amount: u64, raw: &str| {
        format!(r#"{{"txid":"{txid}","vout":{vout},"amount":"{amount}","prevTx":"{raw}"}}"#)
    };
    let one = input(&txid, 0, 100_000, &raw);
    let pay =
        |address: &str, amount: u64| format!(r#"{{"to":{{"address":"{address}"}},"amount":"{amount}"}}"#);
    let foreign_btc = "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4";
    let (other_raw, other_txid) = prev(100_000, &bitcoin::parse_address(foreign_btc).unwrap().script);
    for (inputs, outputs) in [
        (String::new(), pay(foreign_btc, 1000)),
        (one.clone(), String::new()),
        (input("zz", 0, 100_000, &raw), pay(foreign_btc, 1000)),
        (input(&txid, 0, 100_000, "zz"), pay(foreign_btc, 1000)),
        (input(&txid, 0, 100_000, "0200"), pay(foreign_btc, 1000)),
        (input(&txid, 0, 100_000, &format!("{raw}00")), pay(foreign_btc, 1000)),
        (input(&txid, 0, 100_000, "0200000000"), pay(foreign_btc, 1000)),
        (input(&txid, 0, 100_000, "02000000ff"), pay(foreign_btc, 1000)),
        (input(&"ab".repeat(32), 0, 100_000, &raw), pay(foreign_btc, 1000)),
        (input(&txid, 1, 100_000, &raw), pay(foreign_btc, 1000)),
        (input(&txid, 0, 99_999, &raw), pay(foreign_btc, 1000)),
        (input(&other_txid, 0, 100_000, &other_raw), pay(foreign_btc, 1000)),
        (format!("{one},{one}"), pay(foreign_btc, 1000)),
        (one.clone(), pay(foreign_btc, 100)),
        (one.clone(), pay(foreign_btc, 100_000)),
        // the payer in another spelling (written as §3 writes it, it is change coming back)
        (one.clone(), pay(&btc0.to_uppercase(), 1000)),
        (one.clone(), pay("bc1qnotanaddress", 1000)),
        (one.clone(), pay("tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx", 1000)),
        (one.clone(), pay("bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs", 1000)),
        (one.clone(), pay("1BvBMSEYstWetqTFn5Au4m4GFg7xJaNVN3", 1000)),
        (one.clone(), pay("bc1\u{202e}q", 1000)),
        (one.clone(), pay(foreign_btc, u64::MAX).replace(&u64::MAX.to_string(), "18446744073709551616")),
        (one.clone(), format!("{},{}", pay(foreign_btc, u64::MAX), pay(foreign_btc, u64::MAX))),
    ] {
        refuse(btc(inputs, &outputs));
    }

    assert!(taken.is_empty(), "not refused: {taken:#?}");

    // what a person types or scans
    let mut more: Vec<airkeys_wallet::Error> = vec![
        Mnemonic::parse("abandon abandon xyzw").unwrap_err(),
        Mnemonic::parse("abandon abandon abandon").unwrap_err(),
        Mnemonic::parse(&"abandon ".repeat(12)).unwrap_err(),
        Mnemonic::from_qr(b"https://example.com").unwrap_err(),
        Mnemonic::from_qr(format!("{}2048", "0000".repeat(11)).as_bytes()).unwrap_err(),
        Mnemonic::from_entropy(&[0; 15]).unwrap_err(),
        airkeys_wallet::keys::check_passphrase(&"x".repeat(257)).unwrap_err(),
        airkeys_wallet::keys::check_passphrase("pässword").unwrap_err(),
        w.address(Network::Evm, airkeys_wallet::MAX_INDEX + 1).unwrap_err(),
        evm::parse_address("0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeD").unwrap_err(),
        airkeys_wallet::amount::Amount::parse("-1").unwrap_err(),
    ];
    errors.append(&mut more);

    for e in &errors {
        assert!(!e.en.is_empty() && !chinese(&e.en), "{e:?}");
        assert!(chinese(&e.zh), "no Chinese for: {}", e.en);
        assert_ne!(e.zh, e.en);
        eprintln!("{}\n  {}", e.en, e.zh);
    }
    assert!(errors.len() >= 70, "{} refusals", errors.len());
}

// ---------------------------------------------------------------- the protections airkeys.app names
//
// One test per protection on the landing page (app-web/airkeys.app/src/lib/site/content.ts,
// "Protections"), named after it (content.test.ts checks that each exists). What a code may carry and what may be signed are checked in
// the wallet library too (core/wallet/src/protections.rs); what only a phone can show, by the
// apps' own checks (app-android/scripts/check-protections.sh, the iOS ProtectionTests).

/// Every radio state that is not plainly off, on each of the four radios in turn.
fn radios_not_off() -> Vec<Action> {
    let states = [RadioState::On, RadioState::Active, RadioState::Unknown];
    (0..4)
        .flat_map(|i| {
            states.map(move |state| {
                let r = |k| if k == i { state } else { OFF };
                Action::Radios { wifi: r(0), bluetooth: r(1), cellular: r(2), network: r(3) }
            })
        })
        .collect()
}

/// "Enforced air gap": while a network, Wi-Fi, mobile data or Bluetooth is seen on, nothing is
/// shown, scanned or signed, wherever the person was.
#[test]
fn protection_enforced_air_gap() {
    for radios in radios_not_off() {
        // before a wallet is open: no phrase can be typed or scanned
        let mut s = Shell::new();
        s.act(radios.clone());
        for a in [Action::Begin, Action::Scan] {
            assert!(matches!(s.act(a), Screen::Offline { wallet_open: false, .. }), "{radios:?}");
        }
        assert!(!s.camera);

        // a wallet open, a request on screen: it can be neither signed nor shown
        let mut s = Shell::new();
        s.open(PHRASE, "");
        s.act(Action::Scan);
        s.film(&evm_request());
        assert!(matches!(s.view.screen, Screen::Review { .. }));
        s.act(radios.clone());
        for a in
            [Action::Sign, Action::Connect, Action::ShowAccounts, Action::Scan, Action::Account { index: 3 }]
        {
            assert!(matches!(s.act(a), Screen::Offline { wallet_open: true, .. }), "{radios:?}");
        }
        assert!(!s.camera && !s.awake, "{radios:?}: camera and screen released");
        assert!(s.core.code_frame(AREA).is_none(), "{radios:?}: no code drawn");
        assert!(s.core.scan(camera_frame(&[0], 1, 1)).is_none(), "{radios:?}: no frame read");
        // offline again: the same request, still unsigned
        s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF });
        assert!(matches!(s.view.screen, Screen::Review { .. }), "{radios:?}: {:?}", s.view.screen);
    }
}

/// "Nothing stored": the phrase is in memory only. Closing forgets it, and a core started
/// again (the app relaunched) knows no wallet.
#[test]
fn protection_nothing_stored() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    assert_eq!(s.act(Action::Close), &Screen::Welcome);
    for a in [Action::Connect, Action::ShowAccounts, Action::Sign, Action::Account { index: 1 }] {
        assert_eq!(s.act(a), &Screen::Welcome, "nothing of the wallet is left");
    }
    let Screen::Import { phrase } = s.act(Action::Begin).clone() else { panic!() };
    assert!(phrase.text.is_empty(), "the phrase field starts empty");
    // a new core, as after the app is relaunched
    assert_eq!(Shell::new().view.screen, Screen::Welcome);
}

/// "Clear signing": nothing is signed before the review, and what is signed is what the
/// review shows, built by the phone from the request's fields.
#[test]
fn protection_clear_signing() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    assert!(matches!(s.act(Action::Sign), Screen::Home { .. }), "no review, no signature");
    s.act(Action::Scan);
    s.film(&evm_request());
    let Screen::Review { review } = s.view.screen.clone() else { panic!("{:?}", s.view.screen) };
    // every transfer of the request, its recipient and amount, and the most it can cost
    let t = &review.transfers;
    assert_eq!(t.len(), 2);
    assert_eq!(
        (t[0].to.as_str(), t[0].amount.as_str(), t[0].asset.as_str()),
        ("0x000000000000000000000000000000000000dEaD", "25", "USDC")
    );
    assert_eq!((t[1].amount.as_str(), t[1].own_index), ("0.3", Some(1)));
    assert_eq!(review.fee, "≤ 0.000222 ETH");
    assert!(s.core.code_frame(AREA).is_none(), "nothing leaves the phone while reviewing");
    // signing it gives what the wallet library signs for that same request, and nothing else
    let Screen::Code { json, .. } = s.act(Action::Sign).clone() else { panic!("{:?}", s.view.screen) };
    let Message::Sign(r) = Message::parse(evm_request().as_bytes()).unwrap() else { panic!() };
    let w = wallet(PHRASE, "");
    let direct = airkeys_wallet::review(&r, &w).unwrap().sign(&w).unwrap();
    assert_eq!(Message::parse(json.as_bytes()).unwrap(), Message::Signed(direct));
}

/// "Transactions built by the phone": a transaction request with anything but transfers in it is
/// refused, and nothing is signed as given (a hash, a transaction). Typed data and messages are
/// apart: their own screen, which says that the phone cannot read them.
#[test]
fn protection_transactions_built_by_the_phone() {
    let from = r#""from":{"index":0,"address":"0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158"}"#;
    for request in [
        evm_request().replace(r#""nonce":4,"#, r#""data":"0x095ea7b3","nonce":4,"#),
        r#"{"airkeys":1,"type":"signMessage","id":"x","message":"hello"}"#.to_string(),
        r#"{"airkeys":1,"type":"signTypedData","id":"x"}"#.to_string(),
        r#"{"airkeys":1,"type":"eth_sign","id":"x"}"#.to_string(),
        format!(r#"{{"airkeys":1,"type":"evm-sign","id":"x",{from},"hash":"0x{}"}}"#, "11".repeat(32)),
        format!(r#"{{"airkeys":1,"type":"evm-sign","id":"x",{from},"transaction":"0x02f8"}}"#),
    ] {
        let mut s = Shell::new();
        s.open(PHRASE, "");
        s.act(Action::Scan);
        s.film(&request);
        assert!(matches!(s.view.screen, Screen::Refused { .. }), "{request}: {:?}", s.view.screen);
    }
    // typed data: blind, and said so, on a screen of its own (not the transfer review)
    let mut s = Shell::new();
    let (v, _) = evm_sign_request(&mut s, "safeTokenTransfer");
    assert!(v.statement.starts_with("This phone cannot read"), "{}", v.statement);
}

/// "Readable codes": a code carries exactly the JSON the phone shows beside it; an accounts
/// code holds network, number and address, and nothing else.
#[test]
fn protection_readable_codes() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Connect);
    let Screen::Code { json, message, .. } = s.act(Action::ShowAccounts).clone() else { panic!() };
    assert_eq!(s.read_code(), json, "the camera reads exactly the JSON on screen");
    let shown: String = message.iter().flat_map(|l| l.pieces.iter().map(|p| p.text.as_str())).collect();
    let compact = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    assert_eq!(compact(&shown), compact(&json), "the laid-out message is that JSON");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    for a in v["accounts"].as_array().unwrap() {
        let mut keys: Vec<_> = a.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["address", "index", "network"], "{a}");
    }
}

/// "Private screens": the phrase screens ask the platform to hide them (screenshots,
/// recordings, the app switcher), and no other screen does.
#[test]
fn protection_private_screens() {
    let mut s = Shell::new();
    assert!(!s.private, "the welcome screen");
    s.act(Action::Begin);
    assert!(s.private, "typing the phrase");
    s.act(Action::Back);
    assert!(!s.private);
    s.act(Action::Scan);
    assert!(s.private, "scanning a SeedQR");
    s.act(Action::Back);
    s.open(PHRASE, "");
    assert!(!s.private, "the home screen shows addresses only");
    let mut s = Shell::new();
    s.act(Action::Begin);
    s.act(Action::PhraseInput { text: PHRASE.into() });
    s.act(Action::PhraseDone);
    assert!(s.private, "the passphrase");
    // the phone going online does not uncover the phrase
    s.act(Action::Radios { wifi: RadioState::On, bluetooth: OFF, cellular: OFF, network: OFF });
    assert!(s.private, "still hidden while the offline screen is up");
    s.act(Action::Radios { wifi: OFF, bluetooth: OFF, cellular: OFF, network: OFF });
    s.act(Action::Open);
    assert!(!s.private, "the wallet open: nothing to hide");
    for a in [Action::Connect, Action::ShowAccounts] {
        s.act(a);
        assert!(!s.private, "{:?}", s.view.screen);
    }
}

// ------------------------------------------------------------------ the scan screen's overlay

/// What the scan screen shows over and under the camera picture.
fn scan_overlay(s: &Shell) -> (ScanState, String, Option<CodeOutline>, Option<(f32, String)>) {
    let Screen::Scan { state, status, outline, progress, .. } = &s.view.screen else {
        panic!("{:?}", s.view.screen)
    };
    (*state, status.clone(), outline.clone(), progress.as_ref().map(|p| (p.fraction, p.label.clone())))
}

/// A Lumen Code frame of `tx` (5 px a cell, a 3-cell quiet zone) with the code's top-left at
/// (`ox`, `oy`) of a 1280×720 frame, filmed by a phone held upright: the sensor's frame is turned
/// a quarter clockwise on the preview.
fn lumen_frame(tx: &mut Sender, ox: usize, oy: usize) -> CameraFrame {
    let frame = tx.next_frame();
    let r = Renderer::new(&tx.layout, tx.mode, 5, 3);
    let mut px = vec![0u32; r.width * r.height];
    r.draw(&frame.cells, &mut px);
    let mut f = camera_frame_at(&px, r.width, r.height, ox - 15, oy - 15);
    f.rotation = 90;
    f
}

fn near(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn the_scan_screen_locks_onto_the_code_and_fills_its_bar() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    let (state, status, outline, progress) = scan_overlay(&s);
    assert_eq!((state, status.as_str(), outline), (ScanState::Searching, "Looking for the code", None));
    assert_eq!(progress, Some((0.0, "0%".to_string())), "the bar is there from the start");
    // a picture without a code changes nothing
    assert!(s.core.scan(camera_frame(&[], 0, 0)).is_none());

    // the request as the web app shows it; the code 300 px across, its top-left at (300, 200)
    // of the sensor's frame
    let request = evm_request();
    let prepared = prepare(request.as_bytes(), "airkeys-sign.json", true);
    let mut tx = Sender::new(&prepared, 1, 2, 60, 60, 0x5157, 0).unwrap();
    s.shoot(lumen_frame(&mut tx, 300, 200));
    let (state, status, outline, _) = scan_overlay(&s);
    assert!(matches!(state, ScanState::Seen | ScanState::Receiving), "{state:?}");
    assert!(status == "Code found. Hold steady." || status == "Receiving", "{status}");
    // upright, the 720×1280 picture: the frame's (x, y) is at (720 − y, x), its top-left corner
    // (300, 200) at (520, 300), its bottom-right (600, 500) at (220, 600)
    let o = outline.expect("an outline");
    assert_eq!(o.aspect, 720.0 / 1280.0);
    let px: Vec<(f32, f32)> = o.corners.iter().map(|c| (c.x * 720.0, c.y * 1280.0)).collect();
    let want = [(520.0, 300.0), (520.0, 600.0), (220.0, 600.0), (220.0, 300.0)];
    for (got, want) in px.iter().zip(want) {
        assert!(near(got.0, want.0, 2.0) && near(got.1, want.1, 2.0), "{px:?}");
    }
    // on a 4:5 preview 800 × 1000 that the picture fills (as wide as the view, 1422 high,
    // centred: 211 cropped above)
    let on = outline_in_view(o.clone(), 800.0, 1000.0);
    let k = 800.0 / 720.0;
    for (c, want) in on.iter().zip(want) {
        assert!(
            near(c.x, want.0 * k, 2.5) && near(c.y, want.1 * k - (1280.0 * k - 1000.0) / 2.0, 2.5),
            "{on:?}"
        );
    }

    // filmed to the end: the bar only grows, and is full only when the request is complete
    let (mut bars, mut done_at) = (vec![], None);
    for _ in 0..60 {
        if !matches!(s.view.screen, Screen::Scan { .. }) {
            break;
        }
        let (state, status, outline, progress) = scan_overlay(&s);
        let (fraction, label) = progress.unwrap();
        assert_eq!(label, format!("{}%", (fraction * 100.0).floor() as u32));
        bars.push(fraction);
        if state == ScanState::Done {
            assert_eq!((status.as_str(), label.as_str()), ("Received", "100%"));
            assert!(outline.is_some(), "the outline stays on the code");
            done_at.get_or_insert(s.clock);
        } else {
            assert!(fraction < 1.0);
        }
        s.shoot(lumen_frame(&mut tx, 300, 200));
    }
    assert!(bars.windows(2).all(|w| w[0] <= w[1]), "{bars:?}");
    assert_eq!(bars.last(), Some(&1.0));
    // the complete state shows for a moment, then the review
    let done_at = done_at.expect("the complete state");
    assert!(matches!(s.view.screen, Screen::Review { .. }), "{:?}", s.view.screen);
    assert!(s.clock - done_at >= 350 - 33 && s.clock - done_at < 350 + 66, "{}", s.clock - done_at);
    assert!(!s.camera);
}

#[test]
fn a_code_out_of_view_for_a_moment_is_held() {
    let mut s = Shell::new();
    s.open(PHRASE, "");
    s.act(Action::Scan);
    // a message of many frames (bytes that do not compress): it does not complete here
    let mut seed = 7u32;
    let data: Vec<u8> = (0..8000)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as u8
        })
        .collect();
    let prepared = prepare(&data, "airkeys-sign.json", false);
    let mut tx = Sender::new(&prepared, 1, 2, 60, 60, 0x5157, 0).unwrap();
    let mut bars = vec![];
    for _ in 0..3 {
        s.shoot(lumen_frame(&mut tx, 300, 200));
        bars.push(scan_overlay(&s).3.unwrap().0);
    }
    let (state, status, held, progress) = scan_overlay(&s);
    assert_eq!((state, status.as_str()), (ScanState::Receiving, "Receiving"));
    let (bar, label) = progress.unwrap();
    assert!(bars.windows(2).all(|w| w[0] < w[1]) && bar < 0.9, "{bars:?}");
    assert_eq!(label, format!("{}%", (bar * 100.0).floor() as u32));
    let seen = s.clock;
    // frames that miss it: the outline stays where it was for 700 ms
    let empty = camera_frame(&[], 0, 0);
    while s.clock + 33 < seen + 700 {
        s.shoot(empty.clone());
        assert_eq!(scan_overlay(&s).2, held, "held at {} ms", s.clock - seen);
    }
    s.shoot(empty.clone());
    let (state, status, outline, progress) = scan_overlay(&s);
    assert_eq!((state, status.as_str(), outline), (ScanState::Searching, "Looking for the code", None));
    assert_eq!(progress.unwrap().0, bar, "the bar keeps what has arrived");
    // back in view: drawn where it is now, and the reading goes on
    s.shoot(lumen_frame(&mut tx, 600, 300));
    let (state, _, outline, progress) = scan_overlay(&s);
    assert_eq!(state, ScanState::Receiving);
    assert!(near(outline.unwrap().corners[0].x * 720.0, 720.0 - 300.0, 2.0));
    assert!(progress.unwrap().0 > bar);
}

#[test]
fn a_seedqr_is_outlined_then_read() {
    let mut s = Shell::new();
    s.act(Action::Language { language: Language::Zh });
    s.act(Action::Scan);
    let (state, status, _, progress) = scan_overlay(&s);
    assert_eq!(
        (state, status.as_str(), progress),
        (ScanState::Searching, "正在寻找二维码", None),
        "no bar for a QR code"
    );
    s.act(Action::Language { language: Language::En });
    assert_eq!(scan_overlay(&s).1, "Looking for the QR code");

    let seedqr = format!("{}0003", "0000".repeat(11));
    let code = qrcode::QrCode::new(seedqr.as_bytes()).unwrap();
    let (n, scale, quiet) = (code.width(), 8, 4);
    let side = (n + 2 * quiet) * scale;
    let colors = code.to_colors();
    let draw = |spoil: bool| -> Vec<u32> {
        (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) / scale, (i / side) / scale);
                let inside = x >= quiet && y >= quiet && x < n + quiet && y < n + quiet;
                // spoilt: the middle of the code (not its finders) painted over
                let middle = (n / 2 - 4..n / 2 + 4).contains(&(x.wrapping_sub(quiet)))
                    && (n / 2 - 4..n / 2 + 4).contains(&(y.wrapping_sub(quiet)));
                let dark = inside && colors[(y - quiet) * n + x - quiet] == qrcode::Color::Dark;
                if (spoil && middle) || dark { 0xff10_1010 } else { 0xffff_ffff }
            })
            .collect()
    };
    let (ox, oy) = (200, 100);
    // a QR code it finds and cannot read yet: outlined, "hold steady"
    s.shoot(camera_frame_at(&draw(true), side, side, ox, oy));
    let (state, status, outline, _) = scan_overlay(&s);
    assert_eq!((state, status.as_str()), (ScanState::Seen, "QR code found. Hold steady."));
    // not turned (rotation 0): the code's corners as fractions of the 1280×720 frame
    let o = outline.unwrap();
    let (x0, y0) = ((ox + quiet * scale) as f32, (oy + quiet * scale) as f32);
    let x1 = x0 + (n * scale) as f32;
    assert!(near(o.corners[0].x * 1280.0, x0, 4.0) && near(o.corners[0].y * 720.0, y0, 4.0), "{o:?}");
    let y1 = y0 + (n * scale) as f32;
    assert!(near(o.corners[1].x * 1280.0, x1, 4.0) && near(o.corners[1].y * 720.0, y0, 4.0), "{o:?}");
    assert!(near(o.corners[2].x * 1280.0, x1, 4.0) && near(o.corners[2].y * 720.0, y1, 4.0), "{o:?}");
    assert!(near(o.corners[3].x * 1280.0, x0, 4.0) && near(o.corners[3].y * 720.0, y1, 4.0), "{o:?}");
    // read: shown read for a moment, the phrase then filled in
    s.shoot(camera_frame_at(&draw(false), side, side, ox, oy));
    let (state, status, outline, _) = scan_overlay(&s);
    assert_eq!((state, status.as_str()), (ScanState::Done, "Read"));
    assert!(outline.is_some());
    assert!(s.camera, "still filming while it shows");
    s.film_qr(seedqr.as_bytes());
    let Screen::Import { phrase } = &s.view.screen else { panic!("{:?}", s.view.screen) };
    assert_eq!(phrase.text.trim_end(), PHRASE);
}

#[test]
fn back_while_a_code_shows_read_drops_it() {
    let mut s = Shell::new();
    s.act(Action::Scan);
    let seedqr = format!("{}0003", "0000".repeat(11));
    let code = qrcode::QrCode::new(seedqr.as_bytes()).unwrap();
    let n = code.width();
    let px: Vec<u32> = code
        .to_colors()
        .iter()
        .map(|c| if *c == qrcode::Color::Dark { 0xff10_1010 } else { 0xffff_ffff })
        .collect();
    // one cell a pixel is too small to read: scaled up 8×, with a white border
    let side = (n + 8) * 8;
    let big: Vec<u32> = (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) / 8, (i / side) / 8);
            if x >= 4 && y >= 4 && x < n + 4 && y < n + 4 { px[(y - 4) * n + x - 4] } else { 0xffff_ffff }
        })
        .collect();
    s.shoot(camera_frame(&big, side, side));
    assert_eq!(scan_overlay(&s).0, ScanState::Done);
    assert!(matches!(s.act(Action::Back), Screen::Welcome));
    for _ in 0..20 {
        s.shoot(camera_frame(&big, side, side));
    }
    assert!(matches!(s.view.screen, Screen::Welcome), "{:?}", s.view.screen);
    assert!(!s.camera);
}

/// A sign request's size of message, as the simulated laptop plays it.
fn sim_request() -> Vec<u8> {
    evm_request().into_bytes()
}

/// A laptop's code (234 × 112 cells on a 1440 × 800 window, the same at every speed) at the
/// web app's default speed (Fast, 20 frames a second), the phone upright. The camera is
/// simulated (tests/support/camera.rs): this checks the scan path, not a lens.
#[test]
fn a_laptops_code_reads_upright_at_the_new_camera_size() {
    use camera_sim::{Camera, Display, Lens, film, scanning_core};
    let mut lens = Lens::k40(4000, 2250, true, 2.0);
    assert!(lens.cell_px((234, 112), 1.0) > 9.0, "9.5 camera pixels a cell when the code fills the width");
    // across two thirds of the picture: still over 6 pixels a cell
    lens.fill = 0.66;
    assert!(lens.cell_px((234, 112), lens.fill) > 6.0);
    let mut display = Display::new(&sim_request(), (234, 112), 20.0);
    let mut cam = Camera::new(lens, &display, 11);
    let got = film(&scanning_core(), &mut cam, &mut display, 12, true);
    assert!(got.complete_at.is_some_and(|n| n <= 4), "{got:?}");
    assert_eq!(got.tip, None, "no tip while it reads");
}

/// The old analysis size, the code across 60 % of an upright picture: under 3 pixels a cell.
/// It is located, nothing decodes, and the scan screen says to move closer or turn the phone;
/// on its side, to move closer. (Not a slower speed: every speed has the same cells.)
#[test]
fn cells_too_small_to_read_bring_a_tip() {
    use camera_sim::{Camera, Display, Lens, film, scanning_core};
    for (upright, fill, tip) in [
        (true, 0.6, "The code's squares are too small to read. Move closer, or turn the phone on its side."),
        (false, 0.55, "The code's squares are too small to read. Move closer."),
    ] {
        let mut lens = Lens::k40(1280, 960, upright, 2.0);
        lens.fill = fill;
        assert!(lens.cell_px((234, 112), fill) < 3.0);
        let mut display = Display::new(&sim_request(), (234, 112), 20.0);
        let mut cam = Camera::new(lens, &display, 12);
        let got = film(&scanning_core(), &mut cam, &mut display, 60, true);
        assert_eq!(got.complete_at, None, "{got:?}");
        assert!(got.located > 30, "{got:?}");
        assert_eq!(got.tip.as_deref(), Some(tip), "upright {upright}");
    }
}

/// Large cells, but the camera's own exposure (a whole frame, 30 ms) blends a code faster than
/// the camera (60 a second, as another Lumen Code sender may play) so that next to nothing
/// decodes: the scan screen asks for a slower speed.
#[test]
fn frames_lost_bring_a_slower_speed_tip() {
    use camera_sim::{Camera, Display, Lens, film, scanning_core};
    let lens = Lens::k40(1920, 1440, false, 30.0);
    assert!(lens.cell_px((234, 112), lens.fill) > 7.0);
    // a message that does not finish in the time filmed (a request may, from what does decode)
    let mut rng = camera_sim::Rng::new(3);
    let big: Vec<u8> = (0..200_000).map(|_| b"0123456789abcdef"[(rng.next() % 16) as usize]).collect();
    let mut display = Display::new(&big, (234, 112), 60.0);
    let mut cam = Camera::new(lens, &display, 14);
    let got = film(&scanning_core(), &mut cam, &mut display, 90, true);
    assert_eq!(got.complete_at, None, "{got:?}");
    assert!(got.share() < 0.3, "{got:?}");
    assert_eq!(
        got.tip.as_deref(),
        Some("The camera is missing many of the code's frames. Choose Fast beside the code.")
    );
}

/// A laptop's code at Ultra (30 frames a second) on a Redmi K40 held upright: the camera films
/// 30 a second too, reads its rows out over 32 ms and its clock drifts from the screen's, so
/// every capture holds two sender frames, torn where the change crossed it, and the camera
/// takes the exposure the core asks for six captures late. A 200 kB message (100 kB
/// compressed) still arrives within two seconds, most of each capture read. Simulated
/// (tests/support/camera.rs).
#[test]
fn a_code_as_fast_as_the_camera_reads_from_torn_captures() {
    use camera_sim::{Camera, Display, Lens, film, scanning_core};
    let mut lens = Lens::k40(4000, 2250, true, 20.0);
    lens.steered = true;
    assert!(lens.readout_ms > 0.9 * 1000.0 / 30.0, "the readout spans most of a sender frame");
    let mut rng = camera_sim::Rng::new(7);
    let big: Vec<u8> = (0..200_000).map(|_| b"0123456789abcdef"[(rng.next() % 16) as usize]).collect();
    let mut display = Display::new(&big, (234, 112), 30.0);
    let mut cam = Camera::new(lens, &display, 16);
    let got = film(&scanning_core(), &mut cam, &mut display, 60, true);
    assert!(got.complete_at.is_some(), "{got:?}");
    assert!(got.share() > 0.6, "{got:?}");
    assert_eq!(got.focus_runs, 1);
}

/// Something in front of the middle of a code: most of each frame's codewords fail, yet the
/// message arrives. The focus is set on the code once and held: running it again would sweep
/// the lens through a blur for nothing. (A code at Ultra on a 30-frame camera has each of its
/// frames in one torn capture, and a Redmi K40 read 27–71 % of them while the message arrived.)
#[test]
fn a_code_that_arrives_keeps_its_focus() {
    use camera_sim::{Camera, Display, Lens, film, scanning_core};
    let mut lens = Lens::k40(1920, 1440, false, 2.0);
    lens.cover = 0.34;
    let mut rng = camera_sim::Rng::new(5);
    let big: Vec<u8> = (0..900_000).map(|_| rng.next() as u8).collect();
    let mut display = Display::new(&big, (234, 112), 20.0);
    let mut cam = Camera::new(lens, &display, 15);
    let got = film(&scanning_core(), &mut cam, &mut display, 120, false);
    assert!(got.share() < 0.5, "{got:?}");
    assert!(got.received > 300, "it arrives: {got:?}");
    assert_eq!(got.focus_runs, 1, "{got:?}");
}

/// A frame read where the platform keeps it (`scan_planes`, by address) reads as the same
/// frame copied in (`scan`); a frame whose planes are smaller than it says is not read.
#[test]
fn frames_read_in_place_read_as_copied_ones() {
    let at = |p: &Plane| PlaneAt {
        address: p.data.as_ptr() as u64,
        len: p.data.len() as u64,
        row_stride: p.row_stride,
        pixel_stride: p.pixel_stride,
    };
    let request = evm_request();
    let prepared = prepare(request.as_bytes(), "airkeys-sign.json", true);
    let (mut copied, mut in_place) = (Shell::new(), Shell::new());
    for s in [&mut copied, &mut in_place] {
        s.open(PHRASE, "");
        s.act(Action::Scan);
    }
    let mut tx = Sender::new(&prepared, MODE, ECC, 60, 60, 0x5157, 0).unwrap();
    let mut updates = (0, 0);
    for i in 0..6 {
        let mut frame = lumen_frame(&mut tx, 300, 200);
        frame.time_ms = 33 * (i + 1);
        let planes = CameraPlanes {
            width: frame.width,
            height: frame.height,
            y: at(&frame.y),
            u: at(&frame.u),
            v: at(&frame.v),
            rotation: frame.rotation,
            time_ms: frame.time_ms,
            exposure_ns: 0,
            iso: 0,
        };
        let b = in_place.core.scan_planes(planes);
        let a = copied.core.scan(frame.clone());
        assert_eq!(a.as_ref().map(|u| &u.view.screen), b.as_ref().map(|u| &u.view.screen), "frame {i}");
        updates.0 += a.is_some() as u32;
        updates.1 += b.is_some() as u32;
        // a Y plane one row short of what the frame says: refused, not read past its end
        let short =
            CameraPlanes { y: PlaneAt { len: planes.y.len - frame.width as u64, ..planes.y }, ..planes };
        assert!(in_place.core.scan_planes(short).is_none());
        assert!(
            in_place
                .core
                .scan_planes(CameraPlanes { y: PlaneAt { address: 0, ..planes.y }, ..planes })
                .is_none()
        );
    }
    assert_eq!(updates.0, updates.1);
    assert!(updates.0 > 0);
}
