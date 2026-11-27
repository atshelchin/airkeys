//! What each speed's code carries: bytes per frame at each grid size; the full density (the same
//! at every speed) on a phone's screen and in a laptop's window, with each speed's raw rate (file
//! bytes a frame × frames a second); then real messages — the accounts of one account number and
//! of a page of 100 (`PAGE`), signed replies of one transaction and of many — with the grid planned
//! for them on the phone and the frames a reader needs that catches every frame (the sender's
//! real schedule, into a real receiver).
use airkeys::app::PAGE;
use airkeys::plan::{Area, ECC, MODE, bytes_per_frame, full, grid};
use airkeys::view::Speed;
use airkeys_wallet::protocol::{Account, Message, Signed, SignedTx};
use airkeys_wallet::{Mnemonic, Network, Wallet};
use lumen::transfer::{Receiver, Sender, prepare};

const SIDES: [usize; 7] = [44, 52, 60, 72, 84, 100, 120];
const SPEEDS: [Speed; 3] = [Speed::Slow, Speed::Fast, Speed::Ultra];
/// A phone's code area: 1080 × 2400 at 400 dpi (2.75 px a dp), from the title to the button row.
const PHONE: Area = Area { width: 1080.0, height: 1700.0, scale: 2.75, mm_per_px: 25.4 / 400.0 };
/// A laptop's window, 1440 × 800 CSS px at 2×, under a line of text and a row of buttons (0.25 mm
/// a CSS pixel, as the web app estimates).
const LAPTOP: Area = Area { width: 2880.0, height: 1420.0, scale: 2.0, mm_per_px: 0.125 };

/// Frames until the message is read, catching every frame.
fn frames(json: &str, x: usize, y: usize) -> usize {
    let p = prepare(json.as_bytes(), "m.json", true);
    let mut tx = Sender::new(&p, MODE, ECC, x, y, 0x2a2a, 0).unwrap();
    let mut rx = Receiver::new();
    for n in 1..=500 {
        for packet in tx.next_packets() {
            rx.push(&packet);
        }
        if rx.try_finish().is_some() {
            return n;
        }
    }
    unreachable!("not read in 500 frames")
}

/// Hex that does not compress, as a signature's and a hash's do not.
fn hex(len: usize, seed: &mut u64) -> String {
    let mut s = String::from("0x");
    for _ in 0..len {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        s.push_str(&format!("{:02x}", *seed as u8));
    }
    s
}

fn main() {
    print!("{:28}", "B per frame (16% parity)");
    for side in SIDES {
        print!(" {:>7}", format!("{side}x{side}"));
    }
    println!();
    print!("{:28}", "");
    for side in SIDES {
        print!(" {:>7}", bytes_per_frame(side, side));
    }
    println!("\n");
    for (what, area) in [("phone 1080x1700 px", PHONE), ("laptop window 2880x1420 px", LAPTOP)] {
        let g = full(area);
        for speed in SPEEDS {
            let b = bytes_per_frame(g.x, g.y);
            let rate = |hz: f32| b as f32 * speed.fps(hz) / 1000.0;
            println!(
                "{what:28} {speed:?}: {}x{} ({} cells), {} px ({:.2} mm) a cell, {b} B a frame, {:.0} KB/s at 60 Hz, {:.0} KB/s at 144 Hz",
                g.x,
                g.y,
                g.x * g.y,
                g.s,
                g.s as f64 * area.mm_per_px,
                rate(60.0),
                rate(144.0)
            );
        }
    }
    let phrase =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    let w = Wallet::new(&Mnemonic::parse(phrase).unwrap().seed("").unwrap()).unwrap();
    let mut messages = Vec::new();
    for (what, indexes) in [("account #7", 7..8), ("accounts #0-#99", 0..PAGE)] {
        let accounts = indexes
            .flat_map(|i| {
                Network::ALL.map(|network| Account {
                    network,
                    index: i,
                    address: w.address(network, i).unwrap(),
                })
            })
            .collect();
        messages.push((format!("{what}, both networks"), Message::Accounts(accounts).to_json()));
    }
    // an ERC-20 transfer signed is about 110 bytes, an Ethereum transfer a little less
    let mut seed = 0x9e37_79b9_7f4a_7c15;
    for n in [1, 3, 16] {
        let txs = (0..n).map(|_| SignedTx { hash: hex(32, &mut seed), raw: hex(112, &mut seed) }).collect();
        let signed = Signed { id: "3f9a1c07d2e4b851".into(), network: Network::Evm, txs, accounts: vec![] };
        messages.push((format!("signed, {n} EVM transaction(s)"), Message::Signed(signed).to_json()));
    }
    println!("\n{:36} {:>6} {:>6}  on the phone: grid and frames to read", "", "JSON", "sent");
    for (what, json) in &messages {
        let p = prepare(json.as_bytes(), "m.json", true);
        let g = grid(&p, PHONE);
        println!(
            "{what:36} {:>6} {:>6}  {}x{} {:>3}",
            json.len(),
            p.payload.len(),
            g.x,
            g.y,
            frames(json, g.x, g.y)
        );
    }
}
