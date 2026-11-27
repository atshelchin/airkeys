//! The Airkeys phone app as one Crux state machine.
//!
//! Everything here **decides**; nothing here **does**. An [`Event`] updates the [`Model`] and
//! returns commands: render, a [`Request`] for the platform (camera, screen), or a [`CodeOp`]
//! for the Rust runtime (Lumen Code, QR codes). No clock, no I/O, no threads — so every flow
//! is tested in microseconds and behaves the same on iOS and Android.
//!
//! Airkeys keeps nothing. The person brings their recovery phrase each session — typed or
//! from a SeedQR — and it lives in memory until they close the wallet or the app is closed.
//! Nothing creates a phrase here, and nothing is written anywhere.
//!
//! What the platform does follows from the screen alone: `Model::reconcile` compares what
//! the current phase needs (camera, screen kept on, screenshots blocked, a code playing, a
//! receiver listening) with what was last asked for, and asks for the difference. No path
//! can leave the camera on or a phrase unprotected.
//!
//! Every word the person reads comes in English and Simplified Chinese, side by side where it
//! is written: `text!("English", "中文")` keeps both until the view picks the one of
//! [`Language`], so changing the language draws the same screen again in the other.

use crate::ops::{Action, CodeOp, Haptic, RadioState, Request};
use crate::view::*;
use airkeys_wallet::evm_sign::{self, EvmSignReview, Kind};
use airkeys_wallet::keys::{check_passphrase, completions, word_index};
use airkeys_wallet::passkey::{self, Ask, Passkey, PasskeyReview, Suggestion};
use airkeys_wallet::protocol::{Account, Message, Method};
use airkeys_wallet::{Mnemonic, Network, Review, Text, Wallet, review, text};
use crux_core::macros::effect;
use crux_core::render::{RenderOperation, render};
use crux_core::{App, Command};
use std::ops::Range;
use zeroize::{Zeroize, Zeroizing};

/// What the app asks of the world: a new view, something of the platform, camera-code work.
#[effect]
pub enum Effect {
    Render(RenderOperation),
    Platform(Request),
    Code(CodeOp),
}

/// What happens to the app: a person's action, or the runtime's news.
pub enum Event {
    /// Something the person did (or the shell observed).
    Action(Action),
    /// A complete Lumen Code transfer (from the runtime).
    Received(Vec<u8>),
    /// Reception progress, in fountain symbols (from the runtime).
    Progress { received: u32, needed: u32 },
    /// The payload of a QR code (from the runtime).
    QrScanned(Vec<u8>),
    /// Where the code is in the camera picture (from the runtime): `None` once it has been out
    /// of view for a moment. `done`: the message is complete, and arrives in a moment.
    Seen { outline: Option<CodeOutline>, done: bool },
    /// What the person can do about a code whose cells are too small in the picture (from the
    /// runtime); `None` once it reads well, or has gone.
    Tip(Option<crate::reading::Tip>),
}

/// Sizes, never contents: a QR code may hold a recovery phrase.
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Action(a) => f.debug_tuple("Action").field(a).finish(),
            Event::Received(b) => write!(f, "Received({} bytes)", b.len()),
            Event::Progress { received, needed } => write!(f, "Progress({received}/{needed})"),
            Event::QrScanned(b) => write!(f, "QrScanned({} bytes)", b.len()),
            Event::Seen { outline, done } => write!(f, "Seen({}, done: {done})", outline.is_some()),
            Event::Tip(tip) => write!(f, "Tip({tip:?})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    /// A recovery phrase QR code (SeedQR, CompactSeedQR, text).
    Phrase,
    /// A sign request from the web app, a passkey request from a SignThis page, or typed data or
    /// a message from a wallet (Lumen Code).
    Request,
}

enum Phase {
    Welcome,
    Import {
        text: Zeroizing<String>,
    },
    Passphrase {
        phrase: Mnemonic,
        typed: Zeroizing<String>,
        passphrase: Zeroizing<String>,
        problem: Option<Text>,
    },
    Home,
    Account {
        network: Network,
    },
    Connect {
        selected: [bool; 2],
        /// The page of `PAGE` accounts that holds the one on the home screen, or only that one.
        all: bool,
    },
    Code {
        title: Text,
        caption: Text,
        message: Message,
        json: String,
        back: Box<Phase>,
    },
    Scan {
        purpose: Purpose,
        /// Fountain symbols received and needed, as the runtime last reported them.
        progress: Option<(u32, u32)>,
        /// The bar: the most it has shown on this screen.
        bar: f32,
        outline: Option<CodeOutline>,
        done: bool,
        /// What to do about cells too small to read, while that holds.
        tip: Option<crate::reading::Tip>,
        problem: Option<Text>,
        typed: Option<Zeroizing<String>>,
    },
    Review {
        review: Box<Review>,
    },
    /// A passkey request: what the page asks, and the nickname as typed (once, or twice for
    /// `create`). The nickname is not a secret, and nothing of it is kept after this screen.
    Passkey {
        review: Box<PasskeyReview>,
        typed: String,
        again: String,
    },
    /// Typed data or a message for an EVM account to sign (PROTOCOL §10), checked.
    EvmSign {
        review: Box<EvmSignReview>,
    },
    Refused {
        title: Text,
        message: Text,
    },
}

/// What the platform has been asked to do, as the screen requires it.
#[derive(Clone, Default, PartialEq)]
struct Platform {
    camera: bool,
    awake: bool,
    private: bool,
    listening: Option<Purpose>,
    /// The JSON of the code on screen, and its speed.
    showing: Option<(String, Speed)>,
}

/// Everything the app knows, in memory only; the open wallet among it.
pub struct Model {
    rev: u64,
    /// Wi-Fi, Bluetooth, mobile data and any network connection, as the shell last reported
    /// them.
    radios: [RadioState; 4],
    toast: Option<Text>,
    /// The language the view is drawn in.
    language: Language,
    phase: Phase,
    /// The open wallet; `None` whenever none is open.
    wallet: Option<Wallet>,
    /// The account number on the home screen.
    index: u32,
    /// How fast codes play: a display preference, not a secret, kept until the app is closed
    /// (nothing is stored).
    speed: Speed,
    platform: Platform,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            rev: 0,
            radios: [RadioState::Unknown; 4],
            toast: None,
            language: Language::En,
            phase: Phase::Welcome,
            wallet: None,
            index: 0,
            speed: Speed::Fast,
            platform: Platform::default(),
        }
    }
}

/// The Airkeys app, for Crux.
#[derive(Default)]
pub struct Airkeys;

type Cmd = Command<Effect, Event>;

fn notify(r: Request) -> Cmd {
    Command::notify_shell(r).build()
}

fn code(op: CodeOp) -> Cmd {
    Command::notify_shell(op).build()
}

fn haptic(kind: Haptic) -> Cmd {
    notify(Request::Haptic { kind })
}

/// English and Chinese.
type Words = (&'static str, &'static str);

/// The scan screen's tip for a code it sees but reads badly: move closer or turn the phone when
/// its cells are too small, a slower speed when too few of its frames arrive. "Fast" and "Slow"
/// are the speeds' names beside the code on the web app and a SignThis page.
pub(crate) fn tip_text(tip: &crate::reading::Tip, lang: Language) -> String {
    use crate::reading::Tip;
    let (en, zh): Words = match *tip {
        Tip::Cells { closer: true, turn: true } => (
            "The code's squares are too small to read. Move closer, or turn the phone on its side.",
            "动态码的方格太小，读不出。请靠近一些，或把手机横过来。",
        ),
        Tip::Cells { closer: true, turn: false } => (
            "The code's squares are too small to read. Move closer.",
            "动态码的方格太小，读不出。请靠近一些。",
        ),
        Tip::Cells { .. } => (
            "The code's squares are too small to read. Turn the phone on its side.",
            "动态码的方格太小，读不出。请把手机横过来。",
        ),
        Tip::Slower { fast: true } => (
            "The camera is missing many of the code's frames. Choose Fast beside the code.",
            "摄像头漏掉了动态码的很多帧。请在动态码旁选择“快”。",
        ),
        Tip::Slower { fast: false } => (
            "The camera is missing many of the code's frames. Choose Slow beside the code.",
            "摄像头漏掉了动态码的很多帧。请在动态码旁选择“慢”。",
        ),
    };
    lang.pick(en, zh).to_string()
}

/// The speeds of a code screen: the name, and what it is for.
const SPEEDS: [(Speed, Words, Words); 3] = [
    (Speed::Slow, ("Slow", "慢"), ("Easiest to read", "最容易读取")),
    (Speed::Fast, ("Fast", "快"), ("For most cameras", "适合大多数摄像头")),
    (Speed::Ultra, ("Ultra", "超快"), ("Needs a fast camera", "需要高速摄像头")),
];

/// The rows of the offline check: its name, what to do while one is on, and what "still
/// active" means.
const RADIOS: [(RadioKind, Words, Words, Words); 4] = [
    (
        RadioKind::Wifi,
        ("Wi-Fi", "Wi-Fi"),
        ("Switch Wi-Fi off.", "关闭 Wi-Fi。"),
        (
            "Switched off, but still scanning for networks to locate the phone. Turn off Wi-Fi scanning in Location settings, or turn Location off.",
            "已关闭，但仍在扫描网络来给手机定位。请在定位设置中关闭 Wi-Fi 扫描，或关闭定位。",
        ),
    ),
    (
        RadioKind::Bluetooth,
        ("Bluetooth", "蓝牙"),
        ("Switch Bluetooth off.", "关闭蓝牙。"),
        (
            "Switched off, but still active, usually for Bluetooth scanning. Turn that off in Location settings, or turn Location off.",
            "已关闭，但仍在工作，通常是在做蓝牙扫描。请在定位设置中关闭它，或关闭定位。",
        ),
    ),
    (
        RadioKind::MobileData,
        ("Mobile data", "移动数据"),
        ("Turn on Airplane mode.", "打开飞行模式。"),
        (
            "Airplane mode is on, but the phone still has a cellular signal.",
            "飞行模式已打开，但手机仍有蜂窝信号。",
        ),
    ),
    (
        RadioKind::Network,
        ("Network connection", "网络连接"),
        (
            "Disconnect every network: Wi-Fi, a cable, tethering, a VPN.",
            "断开所有网络：Wi-Fi、网线、网络共享、VPN。",
        ),
        (
            "The phone still has a network: tethering, USB, Ethernet or VPN. Disconnect it.",
            "手机仍连着网络：网络共享、USB、以太网或 VPN。请断开它。",
        ),
    ),
];

/// The account numbers the phone offers to show and connect: #0 to #99, one turn of the
/// home screen's wheel. Signing is not limited: a request names its own account.
pub const ACCOUNTS: u32 = 10_000;
/// Accounts shown to the web app at once: a page, #0–#99, #100–#199 and so on. One code carries
/// one page of both networks (200 accounts, the most an `accounts` message holds, PROTOCOL §4);
/// the page is the one the home screen's wheel is on.
pub const PAGE: u32 = 100;
/// The most characters a nickname field takes: past the 32 of a nickname, so the core, not the
/// field, says that a nickname is too long.
const MAX_TYPED: usize = 64;

/// The page that holds account `index`.
pub fn page_of(index: u32) -> std::ops::Range<u32> {
    let start = index / PAGE * PAGE;
    start..(start + PAGE).min(ACCOUNTS)
}

fn network_name(n: Network) -> Words {
    match n {
        Network::Bitcoin => ("Bitcoin", "Bitcoin"),
        Network::Evm => ("Ethereum & EVM", "Ethereum 和 EVM"),
    }
}

fn network_assets(n: Network) -> Words {
    match n {
        Network::Bitcoin => ("BTC", "BTC"),
        Network::Evm => ("ETH, ERC-20 tokens", "ETH、ERC-20 代币"),
    }
}

impl Model {
    /// Airkeys works only on a phone with every radio off.
    fn offline(&self) -> bool {
        self.radios.iter().all(|r| *r == RadioState::Off)
    }

    /// Forgets the wallet and anything typed: the next session starts from nothing.
    fn forget(&mut self) {
        self.wallet = None;
        self.index = 0;
        self.phase = Phase::Welcome;
    }

    /// What the current phase needs from the platform: nothing while the phone is online —
    /// except keeping screenshots blocked, which follows the phase alone, so no frame with a
    /// phrase on it is ever unprotected.
    fn wanted(&self) -> Platform {
        let private = matches!(
            self.phase,
            Phase::Import { .. } | Phase::Passphrase { .. } | Phase::Scan { purpose: Purpose::Phrase, .. }
        );
        if !self.offline() {
            return Platform { private, ..Platform::default() };
        }
        let (camera, listening) = match &self.phase {
            Phase::Scan { purpose, problem: None, .. } => (true, Some(*purpose)),
            _ => (false, None),
        };
        Platform {
            camera,
            awake: matches!(self.phase, Phase::Code { .. } | Phase::Scan { .. }),
            private,
            listening,
            showing: match &self.phase {
                Phase::Code { json, .. } => Some((json.clone(), self.speed)),
                _ => None,
            },
        }
    }

    /// Asks the platform for the difference between what the phase needs and what it has.
    fn reconcile(&mut self) -> Cmd {
        let want = self.wanted();
        let had = std::mem::replace(&mut self.platform, want.clone());
        let mut cmds = Vec::new();
        if want.listening != had.listening {
            cmds.push(code(match want.listening {
                Some(Purpose::Request) => CodeOp::Listen,
                Some(Purpose::Phrase) => CodeOp::ListenQr,
                None => CodeOp::Stop,
            }));
        }
        if want.camera != had.camera {
            cmds.push(notify(Request::Camera { on: want.camera }));
        }
        if want.awake != had.awake {
            cmds.push(notify(Request::KeepScreenOn { on: want.awake }));
        }
        if want.private != had.private {
            cmds.push(notify(Request::Private { on: want.private }));
        }
        if want.showing != had.showing {
            cmds.push(match (&want.showing, &self.phase) {
                (Some((json, speed)), Phase::Code { message, .. }) => code(CodeOp::Show {
                    name: message.file_name(),
                    data: json.clone().into_bytes(),
                    speed: *speed,
                }),
                _ => code(CodeOp::Hide),
            });
        }
        Command::all(cmds)
    }
}

impl Airkeys {
    fn show_code(&self, model: &mut Model, title: Text, caption: Text, message: Message, back: Phase) {
        let json = message.to_json();
        model.phase = Phase::Code { title, caption, message, json, back: Box::new(back) };
    }

    /// Shows the accounts message for `networks` and account numbers `indexes`; Done returns
    /// to `back`.
    fn share(&self, model: &mut Model, networks: &[Network], indexes: Range<u32>, back: Phase) {
        let Some(wallet) = &model.wallet else { return };
        let mut accounts = Vec::new();
        for index in indexes.clone() {
            for &n in networks {
                match wallet.address(n, index) {
                    Ok(address) => accounts.push(Account { network: n, index, address }),
                    Err(e) => {
                        model.toast = Some(e.into());
                        return;
                    }
                }
            }
        }
        let (en, zh): (Vec<_>, Vec<_>) = networks.iter().map(|n| network_name(*n)).unzip();
        let which = match indexes.len() {
            1 => text!("Account #{}", "账户 #{}", indexes.start),
            _ => text!("Accounts #{} to #{}", "账户 #{} 到 #{}", indexes.start, indexes.end - 1),
        };
        let caption = Text {
            en: format!("{} · {} · addresses only", which.en, en.join(", ")),
            zh: format!("{} · {} · 仅地址", which.zh, zh.join("、")),
        };
        let title = text!("Show this to the web app", "给网页助手扫描");
        self.show_code(model, title, caption, Message::Accounts(accounts), back);
    }

    /// A Lumen Code transfer arrived while scanning for a request.
    fn received(&self, model: &mut Model, bytes: &[u8]) -> Cmd {
        let refuse = |model: &mut Model, title: Text, message: Text| {
            model.phase = Phase::Refused { title, message };
            haptic(Haptic::Error)
        };
        match Message::parse(bytes) {
            Err(e) => refuse(model, text!("Not an Airkeys request", "不是 Airkeys 请求"), e.into()),
            Ok(Message::Sign(request)) => match &model.wallet {
                None => Command::done(),
                Some(wallet) => match review(&request, wallet) {
                    Ok(r) => {
                        let warn = !r.warnings.is_empty();
                        model.phase = Phase::Review { review: Box::new(r) };
                        haptic(if warn { Haptic::Warning } else { Haptic::Success })
                    }
                    Err(e) => {
                        refuse(model, text!("Airkeys will not sign this", "Airkeys 拒绝签名"), e.into())
                    }
                },
            },
            Ok(Message::Passkey(request)) => match &model.wallet {
                None => Command::done(),
                Some(_) => match passkey::review(&request) {
                    Ok(r) => {
                        model.phase = Phase::Passkey {
                            review: Box::new(r),
                            typed: String::new(),
                            again: String::new(),
                        };
                        haptic(Haptic::Success)
                    }
                    Err(e) => {
                        refuse(model, text!("Airkeys will not sign this", "Airkeys 拒绝签名"), e.into())
                    }
                },
            },
            Ok(Message::EvmSign(request)) => match &model.wallet {
                None => Command::done(),
                Some(wallet) => match evm_sign::review(&request, wallet) {
                    Ok(r) => {
                        let warn = !r.warnings.is_empty();
                        model.phase = Phase::EvmSign { review: Box::new(r) };
                        haptic(if warn { Haptic::Warning } else { Haptic::Success })
                    }
                    Err(e) => {
                        refuse(model, text!("Airkeys will not sign this", "Airkeys 拒绝签名"), e.into())
                    }
                },
            },
            Ok(m) => refuse(
                model,
                text!("This is not a request", "这不是请求"),
                text!(
                    "This code holds the phone's “{}” message. Scan the code on the web app's Send screen.",
                    "这个动态码里是手机的“{}”消息。请扫描网页助手“转出”页面上的动态码。",
                    m.type_name()
                ),
            ),
        }
    }

    /// The hold to sign on a passkey request: the passkey the person chose signs, and the reply
    /// is shown as a code for the page.
    fn sign_passkey(&self, model: &mut Model) -> Cmd {
        let (Phase::Passkey { review, typed, again }, Some(wallet)) = (&model.phase, &model.wallet) else {
            return Command::done();
        };
        let create = review.method() == Method::Create;
        match review.choose(typed, again).map(|approval| approval.sign(wallet)) {
            Ok(reply) => {
                let caption = if create {
                    text!(
                        "Show this to the SignThis page: the new passkey's public key and signature.",
                        "给 SignThis 页面扫描：新通行密钥的公钥和签名。"
                    )
                } else {
                    text!(
                        "Show this to the SignThis page. It holds the signature and no key.",
                        "给 SignThis 页面扫描。里面是签名，没有密钥。"
                    )
                };
                let title = text!("Signed", "已签名");
                self.show_code(model, title, caption, Message::PasskeySigned(reply), Phase::Home);
                haptic(Haptic::Success)
            }
            Err(e) => {
                model.toast = Some(e.into());
                haptic(Haptic::Error)
            }
        }
    }

    /// The hold to sign on typed data or a message: the account signs the digest, and the reply
    /// is shown as a code for the wallet that asked.
    fn sign_evm(&self, model: &mut Model) -> Cmd {
        let (Phase::EvmSign { review }, Some(wallet)) = (&model.phase, &model.wallet) else {
            return Command::done();
        };
        match review.sign(wallet) {
            Ok(reply) => {
                let caption = text!(
                    "Show this to the wallet that asked. It holds the signature and no key.",
                    "给发起请求的钱包扫描。里面是签名，没有密钥。"
                );
                let title = text!("Signed", "已签名");
                self.show_code(model, title, caption, Message::EvmSigned(reply), Phase::Home);
                haptic(Haptic::Success)
            }
            Err(e) => {
                let title = text!("Signing failed", "签名失败");
                model.phase = Phase::Refused { title, message: e.into() };
                haptic(Haptic::Error)
            }
        }
    }

    /// A QR code arrived while scanning for a recovery phrase.
    fn qr(&self, model: &mut Model, payload: &[u8]) -> Cmd {
        let Phase::Scan { problem, .. } = &mut model.phase else { return Command::done() };
        match Mnemonic::from_qr(payload) {
            Ok(phrase) => {
                model.phase = Phase::Import { text: Zeroizing::new(format!("{} ", phrase.phrase())) };
                haptic(Haptic::Success)
            }
            Err(e) => {
                // the camera stays off until the person tries again
                *problem = Some(e.into());
                haptic(Haptic::Error)
            }
        }
    }

    fn back(&self, model: &mut Model) {
        let phase = std::mem::replace(&mut model.phase, Phase::Welcome);
        model.phase = match phase {
            Phase::Import { .. } => Phase::Welcome,
            Phase::Passphrase { typed, .. } => Phase::Import { text: typed },
            Phase::Code { back, .. } => *back,
            Phase::Scan { purpose: Purpose::Phrase, typed, .. } => match typed {
                Some(text) => Phase::Import { text },
                None => Phase::Welcome,
            },
            Phase::Scan { purpose: Purpose::Request, .. }
            | Phase::Account { .. }
            | Phase::Connect { .. }
            | Phase::Review { .. }
            | Phase::Passkey { .. }
            | Phase::EvmSign { .. }
            | Phase::Refused { .. } => Phase::Home,
            other => other,
        };
    }

    fn action(&self, action: Action, model: &mut Model) -> Cmd {
        let open = model.wallet.is_some();
        // while the phone is online, only the radios, the language and closing the wallet are heard
        if !model.offline()
            && !matches!(
                action,
                Action::Radios { .. } | Action::Close | Action::DismissToast | Action::Language { .. }
            )
        {
            return Command::done();
        }
        match action {
            Action::Language { language } => model.language = language,
            Action::Close => model.forget(),
            Action::Radios { wifi, bluetooth, cellular, network } => {
                model.radios = [wifi, bluetooth, cellular, network]
            }
            Action::Back => self.back(model),
            Action::DismissToast => model.toast = None,

            // ---------------------------------------------------------- the phrase
            Action::Begin if matches!(model.phase, Phase::Welcome) => {
                model.phase = Phase::Import { text: Zeroizing::new(String::new()) };
            }
            Action::PhraseInput { text } => {
                let text = Zeroizing::new(text);
                if let Phase::Import { text: t } = &mut model.phase {
                    *t = autocomplete(t, &text);
                }
            }
            Action::Suggestion { word } => {
                let word = Zeroizing::new(word);
                if let Phase::Import { text } = &mut model.phase {
                    *text = complete_last(text, &word);
                }
            }
            Action::PhraseDone => {
                if let Phase::Import { text } = &mut model.phase {
                    *text = expand(text, true);
                    match Mnemonic::parse(text) {
                        Ok(phrase) => {
                            let typed = text.clone();
                            let passphrase = Zeroizing::new(String::new());
                            model.phase = Phase::Passphrase { phrase, typed, passphrase, problem: None };
                        }
                        Err(e) => model.toast = Some(e.into()),
                    }
                }
            }
            Action::PassphraseInput { passphrase: p } => {
                let p = Zeroizing::new(p);
                if let Phase::Passphrase { passphrase, problem, .. } = &mut model.phase {
                    *passphrase = Zeroizing::new(p.chars().take(256).collect());
                    *problem = None;
                }
            }
            Action::Open => {
                let Phase::Passphrase { phrase, passphrase, problem, .. } = &mut model.phase else {
                    return Command::done();
                };
                match phrase.seed(passphrase).and_then(|seed| Wallet::new(&seed)) {
                    Ok(wallet) => {
                        model.wallet = Some(wallet);
                        model.index = 0;
                        model.phase = Phase::Home;
                        return haptic(Haptic::Success);
                    }
                    Err(e) => *problem = Some(e.into()),
                }
            }

            // ---------------------------------------------------------- accounts
            Action::Account { index } if open && index < ACCOUNTS => model.index = index,
            Action::Page { next } if open => {
                let first = page_of(model.index).start;
                model.index = if next {
                    if first + PAGE < ACCOUNTS { first + PAGE } else { first }
                } else {
                    first.saturating_sub(PAGE)
                };
            }
            Action::OpenAccount { network } if open => {
                model.phase = Phase::Account { network: network.into() }
            }
            Action::ShareAccount { network } if open => {
                let index = model.index;
                self.share(
                    model,
                    &[network.into()],
                    index..index + 1,
                    Phase::Account { network: network.into() },
                )
            }
            Action::Connect if open => model.phase = Phase::Connect { selected: [true; 2], all: true },
            Action::ConnectScope { all: choice } => {
                if let Phase::Connect { all, .. } = &mut model.phase {
                    *all = choice;
                }
            }
            Action::ToggleNetwork { network } => {
                if let Phase::Connect { selected, .. } = &mut model.phase {
                    let n: Network = network.into();
                    let i = Network::ALL.iter().position(|x| *x == n).unwrap();
                    selected[i] = !selected[i];
                }
            }
            Action::ShowAccounts if open => {
                if let Phase::Connect { selected, all } = model.phase {
                    let networks: Vec<Network> =
                        Network::ALL.iter().zip(selected).filter(|(_, s)| *s).map(|(n, _)| *n).collect();
                    let indexes = if all { page_of(model.index) } else { model.index..model.index + 1 };
                    if networks.is_empty() {
                        model.toast = Some(text!("Choose at least one network.", "至少选择一个网络。"));
                    } else {
                        self.share(model, &networks, indexes, Phase::Home);
                    }
                }
            }

            // ---------------------------------------------------------- scanning, signing
            Action::Scan => {
                let scan = |purpose, typed| Phase::Scan {
                    purpose,
                    progress: None,
                    bar: 0.0,
                    outline: None,
                    done: false,
                    tip: None,
                    problem: None,
                    typed,
                };
                let next = match &model.phase {
                    // "try again" after a failure
                    Phase::Scan { purpose, typed, problem: Some(_), .. } => {
                        Some(scan(*purpose, typed.clone()))
                    }
                    _ if open => Some(scan(Purpose::Request, None)),
                    Phase::Welcome => Some(scan(Purpose::Phrase, None)),
                    Phase::Import { text } => Some(scan(Purpose::Phrase, Some(text.clone()))),
                    _ => None,
                };
                if let Some(next) = next {
                    model.phase = next;
                }
            }
            Action::CameraFailed { message } => {
                if let Phase::Scan { problem, .. } = &mut model.phase {
                    // from the shell, in its own language
                    *problem = Some(Text::same(message));
                }
            }
            Action::Reject => {
                if matches!(model.phase, Phase::Review { .. } | Phase::Passkey { .. } | Phase::EvmSign { .. })
                {
                    model.phase = Phase::Home;
                }
            }
            Action::NicknameInput { again: second, text } => {
                if let Phase::Passkey { typed, again, .. } = &mut model.phase {
                    // A–Z become a–z as they are typed; anything else stays, to be refused
                    let text: String = passkey::fold(&text.chars().take(MAX_TYPED).collect::<String>());
                    *(if second { again } else { typed }) = text;
                }
            }
            Action::Sign if matches!(model.phase, Phase::Passkey { .. }) => return self.sign_passkey(model),
            Action::Sign if matches!(model.phase, Phase::EvmSign { .. }) => return self.sign_evm(model),
            Action::Sign => {
                let (Phase::Review { review }, Some(wallet)) = (&model.phase, &model.wallet) else {
                    return Command::done();
                };
                return match review.sign(wallet) {
                    Ok(signed) => {
                        let n = signed.txs.len();
                        let caption = if n == 1 {
                            text!(
                                "Scan this with the web app to broadcast the transaction. Until then, nothing is sent.",
                                "用网页助手扫描这个动态码来广播这笔交易。在此之前，什么都不会发出。"
                            )
                        } else {
                            text!(
                                "Scan this with the web app to broadcast all {n} transactions. Until then, nothing is sent.",
                                "用网页助手扫描这个动态码来广播全部 {n} 笔交易。在此之前，什么都不会发出。"
                            )
                        };
                        let title = text!("Signed", "已签名");
                        self.show_code(model, title, caption, Message::Signed(signed), Phase::Home);
                        haptic(Haptic::Success)
                    }
                    Err(e) => {
                        let title = text!("Signing failed", "签名失败");
                        model.phase = Phase::Refused { title, message: e.into() };
                        haptic(Haptic::Error)
                    }
                };
            }
            Action::Done => {
                if matches!(model.phase, Phase::Code { .. } | Phase::Refused { .. }) {
                    self.back(model);
                }
            }
            Action::Speed { speed } => model.speed = speed,
            _ => {}
        }
        Command::done()
    }
}

/// Typing forward expands every finished word — one followed by a space — that is the start
/// of exactly one word in the list (every BIP-39 word is unique by its first four letters):
/// "aban " becomes "abandon ". Nothing changes under the person's fingers mid-word, deleting
/// never expands, and a pasted phrase of prefixes expands in one go.
///
/// The phrase passes through here a keystroke at a time: every copy is wiped when dropped, and
/// buffers are sized up front so that growing one never leaves the old one behind.
fn autocomplete(old: &str, new: &str) -> Zeroizing<String> {
    let mut text = Zeroizing::new(String::with_capacity(new.len().min(1600)));
    text.extend(new.chars().take(400));
    // typing — at the end, or a word fixed in the middle — completes the finished words and
    // keeps one space between words; deleting changes nothing
    if text.chars().count() <= old.chars().count() {
        return text;
    }
    // where the keystroke landed — the end of what changed, found from both ends in characters
    // (a paste may replace text of another length in bytes): the word there is still being
    // typed, unless the keystroke was the space that finishes it
    let (old_chars, new_chars) = (old.chars().count(), text.chars().count());
    let same_start = old.chars().zip(text.chars()).take_while(|(a, b)| a == b).count();
    let same_end = old
        .chars()
        .rev()
        .zip(text.chars().rev())
        .take(old_chars.min(new_chars) - same_start)
        .take_while(|(a, b)| a == b)
        .count();
    let typed_to = text.char_indices().nth(new_chars - same_end).map_or(text.len(), |(i, _)| i);
    let finished = text[..typed_to].ends_with(char::is_whitespace);
    let done = expand_except(&text, false, (!finished).then_some(typed_to));
    let mut tidy = Zeroizing::new(String::with_capacity(done.len() + 1));
    for (k, word) in done.split_whitespace().enumerate() {
        if k > 0 {
            tidy.push(' ');
        }
        tidy.push_str(word);
    }
    if done.ends_with(char::is_whitespace) && !tidy.is_empty() {
        tidy.push(' ');
    }
    tidy
}

/// Expands the finished words of `text` (and the last one too when `all`).
fn expand(text: &str, all: bool) -> Zeroizing<String> {
    expand_except(text, all, None)
}

/// [`expand`], leaving alone the word that ends at or contains byte `keep` (the one being typed).
fn expand_except(text: &str, all: bool, keep: Option<usize>) -> Zeroizing<String> {
    // a word grows by at most 7 letters, and words are at least 2 bytes apart
    let mut out = Zeroizing::new(String::with_capacity(text.len() * 5 + 16));
    let mut rest = text;
    while let Some(i) = rest.find(|c: char| !c.is_whitespace()) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let start = text.len() - rest.len();
        let end = rest.find(char::is_whitespace);
        let token = &rest[..end.unwrap_or(rest.len())];
        let typing = keep.is_some_and(|k| (start..=start + token.len()).contains(&k));
        let lower = Zeroizing::new(token.to_lowercase());
        match completions(&lower, 2)[..] {
            [only] if (end.is_some() || all) && !typing && word_index(&lower).is_none() => out.push_str(only),
            _ => out.push_str(token),
        }
        rest = &rest[token.len()..];
    }
    out.push_str(rest);
    out
}
/// The text with its last, unfinished word replaced by `word` and a space.
fn complete_last(text: &str, word: &str) -> Zeroizing<String> {
    let keep = text.trim_end_matches(|c: char| !c.is_whitespace()).len();
    let mut out = Zeroizing::new(String::with_capacity(keep + word.len() + 1));
    out.push_str(&text[..keep]);
    out.push_str(word);
    out.push(' ');
    out
}

/// What the import screen says about the phrase typed so far.
fn phrase_input(text: &str, lang: Language) -> PhraseInput {
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = lower.split_whitespace().collect();
    let typing = !text.is_empty() && !text.ends_with(char::is_whitespace);
    let words: Vec<WordEntry> = tokens
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let state = if word_index(w).is_some() {
                WordState::Known
            } else if typing && i == tokens.len() - 1 && !completions(w, 1).is_empty() {
                WordState::Typing
            } else {
                WordState::Unknown
            };
            WordEntry { word: w.to_string(), state }
        })
        .collect();
    let current = if typing { tokens.last().copied() } else { None };
    let suggestions: Vec<String> = current
        .map(|w| completions(w, 4))
        .unwrap_or_default()
        .into_iter()
        .filter(|s| Some(*s) != current)
        .map(String::from)
        .collect();
    let mut problem = words.iter().position(|w| w.state == WordState::Unknown).map(|i| {
        if typing && i == words.len() - 1 {
            text!("No word in the list starts with “{}”.", "词表中没有以“{}”开头的词。", words[i].word)
        } else {
            text!("Word {} is not in the BIP-39 word list.", "第 {} 个词不在 BIP-39 词表中。", i + 1)
        }
    });
    let valid = Mnemonic::parse(text).is_ok();
    if problem.is_none() && !valid && !typing && Mnemonic::WORD_COUNTS.contains(&words.len()) {
        problem = Some(text!(
            "The words are in the list, but the phrase is not valid. Check each word and the order.",
            "这些词都在词表中，但助记词无效。请检查每个词和顺序。"
        ));
    }
    let can_continue = words.len() >= Mnemonic::WORD_COUNTS[0] && problem.is_none();
    let problem = problem.map(|p| lang.of(&p));
    PhraseInput { text: text.to_string(), words, suggestions, problem, valid, can_continue }
}

fn account_row(wallet: &Wallet, network: Network, index: u32, lang: Language) -> AccountRow {
    let ((name_en, name_zh), (assets_en, assets_zh)) = (network_name(network), network_assets(network));
    AccountRow {
        network: network.into(),
        name: lang.pick(name_en, name_zh).into(),
        assets: lang.pick(assets_en, assets_zh).into(),
        index,
        address: wallet.address(network, index).unwrap_or_default(),
        path: network.path(index),
    }
}

fn review_view(r: &Review, lang: Language) -> ReviewView {
    let n = r.transfers.len();
    // a Bitcoin request is one transaction, whatever it pays; an EVM request one per transfer
    let several = r.network == Network::Evm && n > 1;
    let hold_label = if several {
        text!("Hold to sign {n} transactions", "按住签名 {n} 笔交易")
    } else {
        text!("Hold to sign", "按住签名")
    };
    let all = |texts: &[Text]| texts.iter().map(|t| lang.of(t)).collect();
    ReviewView {
        network: r.network.into(),
        chain: lang.of(&r.chain),
        testnet: r.testnet,
        from_index: r.from.index,
        from_address: r.from.address.clone(),
        transfers: r
            .transfers
            .iter()
            .enumerate()
            .map(|(k, t)| TransferView {
                label: several.then(|| lang.of(&text!("{} of {n}", "第 {} 笔，共 {n} 笔", k + 1))),
                to: t.to.clone(),
                own_index: t.own,
                amount: t.amount.clone(),
                asset: lang.of(&t.asset),
                token: t.token.clone(),
                verified: t.verified,
                note: t.note.as_ref().map(|n| lang.of(n)),
            })
            .collect(),
        fee: lang.of(&r.fee),
        details: r.details.iter().map(|(l, v)| Detail { label: lang.of(l), value: lang.of(v) }).collect(),
        warnings: all(&r.warnings),
        notices: all(&r.notices),
        hold_label: lang.of(&hold_label),
    }
}

/// What the passkey screen shows: the line to compare with the page, what to type, and what is
/// wrong so far. Typing is checked on every keystroke, by the same [`PasskeyReview::choose`]
/// that signs.
fn passkey_view(r: &PasskeyReview, typed: &str, again: &str, lang: Language) -> PasskeyView {
    let create = r.method() == Method::Create;
    let chosen = r.choose(typed, again);
    let started = |t: &str| !t.is_empty();
    let first = passkey::nickname(typed);
    // the mark of the passkey that would sign; while the second nickname is still to come, of
    // the first
    let passkey = match (&chosen, r.ask()) {
        (Ok(a), _) => Some(a.passkey().clone()),
        (Err(_), Ask::NicknameTwice) => Passkey::of_nickname(typed).ok(),
        _ => None,
    };
    let problem = match (&chosen, r.ask()) {
        (Err(e), Ask::Nickname) if started(typed) => Some(e.clone()),
        (Err(e), Ask::NicknameTwice) if started(again) || (started(typed) && first.is_err()) => {
            Some(e.clone())
        }
        _ => None,
    };
    let field = |again: bool, label: Text, text: &str, placeholder: Text| NicknameField {
        again,
        label: lang.of(&label),
        text: text.to_string(),
        placeholder: lang.of(&placeholder),
    };
    let nickname = || field(false, text!("Nickname", "昵称"), typed, text!("a–z, 0–9", "a–z、0–9"));
    let suggestion = r.suggestion(typed);
    let (fields, hint) = match r.ask() {
        Ask::Confirm => (
            vec![],
            text!(
                "The page names one passkey, and its credential id holds the way to its key: nothing to type.",
                "页面指定了一个通行密钥，它的凭据 id 里就有算出密钥的路径：无需输入。"
            ),
        ),
        Ask::Nickname if r.named_count() == 0 => (
            vec![nickname()],
            text!(
                "Type the nickname you gave this passkey: 1 to 32 letters a–z and digits 0–9 (capitals become small letters). Any nickname gives a valid key, so a typo signs in as someone else: check the mark.",
                "输入你给这个通行密钥起的昵称：1 到 32 个字母 a–z 和数字 0–9（大写字母会变成小写）。任何昵称都能算出有效的密钥，打错就会以另一个身份登录：请核对标记。"
            ),
        ),
        Ask::Nickname => (
            vec![nickname()],
            text!(
                "The page names {} passkeys. Type the nickname of yours, 1 to 32 letters a–z and digits 0–9: it must give one of them.",
                "页面指定了 {} 个通行密钥。输入你的那个的昵称（1 到 32 个字母 a–z 和数字 0–9）：它必须对应其中之一。",
                r.named_count()
            ),
        ),
        Ask::NicknameTwice => (
            vec![
                nickname(),
                field(
                    true,
                    text!("Nickname again", "再次输入昵称"),
                    again,
                    text!("The same nickname", "相同的昵称"),
                ),
            ],
            text!(
                "Choose a nickname of 1 to 32 letters a–z and digits 0–9 (capitals become small letters), and type it twice. The same nickname always gives the same key, here or on any phone with your recovery phrase.",
                "选一个由 1 到 32 个字母 a–z 和数字 0–9 组成的昵称（大写字母会变成小写），输入两遍。同一个昵称总是算出同一个密钥，在这里或任何装有你助记词的手机上都一样。"
            ),
        ),
    };
    let mut warnings = Vec::new();
    match &suggestion {
        // another valid nickname, once one is typed: two passkeys, and the person chooses
        Some(Suggestion::Differs(s)) if first.is_ok() => warnings.push(text!(
            "The site suggests “{s}”, also a valid nickname. “{s}” and “{typed}” are two different passkeys: keep the one you mean.",
            "网站建议“{s}”，它也是有效的昵称。“{s}”和“{typed}”是两个不同的通行密钥：请用你想要的那个。"
        )),
        Some(Suggestion::Unusable) => warnings.push(text!(
            "The site suggested the name “{}”, which cannot be used as typed: a nickname is 1 to 32 letters a–z and digits 0–9. Choose one yourself.",
            "网站建议的名称“{}”不能照原样使用：昵称是 1 到 32 个字母 a–z 和数字 0–9。请自己选一个。",
            r.suggested().unwrap_or_default()
        )),
        _ => {}
    }
    let mut notices = Vec::new();
    // a usable suggestion, before anything is typed: said once, plainly
    let usable = match &suggestion {
        Some(Suggestion::Same) => Some(typed.to_string()),
        Some(Suggestion::Differs(s)) if first.is_err() => Some(s.clone()),
        _ => None,
    };
    if let Some(s) = usable {
        notices.push(text!("The site suggests the nickname “{s}”.", "网站建议的昵称是“{s}”。"));
    }
    if create {
        notices.push(text!(
            "Creating a passkey gives the page its public key. Its key is of its own, on a hardened path: it reveals nothing about your accounts or other passkeys.",
            "创建通行密钥会把它的公钥交给页面。它的密钥是独立的，在硬化路径上：不会透露你的账户或其他通行密钥的任何信息。"
        ));
        notices.push(text!(
            "One nickname is one key on every site: two sites given the same nickname can tell it is the same passkey.",
            "一个昵称在所有网站上都是同一个密钥：用同一个昵称的两个网站能看出这是同一个通行密钥。"
        ));
    }
    let mark = passkey.as_ref().map_or_else(|| "········".to_string(), Passkey::mark);
    let mut details = vec![
        (text!("Site (rpId)", "网站（rpId）"), Text::same(r.rp_id())),
        (text!("Hash signed with it", "一同签名的哈希"), Text::same(r.hash())),
        (text!("Algorithm", "算法"), Text::same("ES256 (P-256)")),
    ];
    if let Some(p) = &passkey {
        details.push((text!("Credential id", "凭据 id"), Text::same(airkeys_hex(&p.credential_id()))));
        details.push((text!("Derivation path", "派生路径"), Text::same(p.path())));
    }
    PasskeyView {
        title: lang.of(&if create {
            text!("Create a passkey", "创建通行密钥")
        } else {
            text!("Sign with a passkey", "用通行密钥签名")
        }),
        statement: lang.of(&text!(
            "This signs something this phone cannot read. It trusts the SignThis page you are looking at, like a security key: check what that page shows before you sign.",
            "这会签名这部手机读不懂的内容。它信任你正在看的 SignThis 页面，就像一把安全密钥：签名前请先看清那个页面显示的内容。"
        )),
        site: r.rp_id().to_string(),
        compare: format!("{} · {mark} · {}", r.rp_id(), r.hash_digits()),
        compare_hint: lang.of(&if r.ask() == Ask::Confirm {
            text!(
                "The page shows the same line: the site, the passkey's mark and the start of what is signed. Check that they match.",
                "页面上显示同样的一行：网站、通行密钥的标记和所签内容的开头。请核对两者一致。"
            )
        } else {
            text!(
                "The page shows the site and the start of what is signed: check that they match. The mark between them is the passkey's, from the nickname typed; it is the same each time.",
                "页面上显示网站和所签内容的开头：请核对两者一致。中间的标记属于这个通行密钥，由输入的昵称算出，每次都一样。"
            )
        }),
        hint: lang.of(&hint),
        fields,
        problem: problem.map(|e| lang.of(&e.into())),
        warnings: warnings.iter().map(|w| lang.of(w)).collect(),
        notices: notices.iter().map(|n| lang.of(n)).collect(),
        details: details.iter().map(|(l, v)| Detail { label: lang.of(l), value: lang.of(v) }).collect(),
        hold_label: lang.of(&if create {
            text!("Hold to create passkey", "按住创建通行密钥")
        } else {
            text!("Hold to sign", "按住签名")
        }),
        reject_label: lang.of(&text!("Reject", "拒绝")),
        can_sign: chosen.is_ok(),
    }
}

/// What the screen for typed data or a message shows (PROTOCOL §10.5): the phone signs blind,
/// and says so; the digits are what the wallet and Elume show for the same code.
fn evm_sign_view(r: &EvmSignReview, lang: Language) -> EvmSignView {
    let statement = match r.kind {
        Kind::Safe => text!(
            "This phone cannot read what this Safe transaction does: it shows the fields below as the data states them, and does not decode its data. Read it with Elume (elume.dev), which films this same code: its digits must be the same.",
            "这部手机读不懂这笔 Safe 交易的作用：它只按数据本身显示下面的字段，不解码其中的 data。请用 Elume（elume.dev）来读，它扫描同一个动态码：显示的数字必须相同。"
        ),
        Kind::TypedData | Kind::Message => text!(
            "This phone cannot read what this signature does. Read it with Elume (elume.dev), which films this same code: its digits must be the same.",
            "这部手机读不懂这个签名的作用。请用 Elume（elume.dev）来读，它扫描同一个动态码：显示的数字必须相同。"
        ),
    };
    let message = r.message.as_ref().map(|m| {
        let mut notes = Vec::new();
        if m.hex {
            notes.push(text!("Not text: shown as hex.", "不是文字：以十六进制显示。"));
        } else if m.text.contains("⟨U+") {
            notes.push(text!(
                "Invisible characters are written out, as ⟨U+200B⟩.",
                "看不见的字符已写出，如 ⟨U+200B⟩。"
            ));
        }
        if m.cut {
            notes.push(text!(
                "The phone shows its start: {} of {} bytes.",
                "手机只显示它的开头：{1} 字节中的 {0} 字节。",
                m.shown,
                m.bytes
            ));
        }
        let note =
            (!notes.is_empty()).then(|| notes.iter().map(|n| lang.of(n)).collect::<Vec<_>>().join(" "));
        SignedText { label: lang.of(&text!("Message", "消息")), text: m.text.clone(), hex: m.hex, note }
    });
    let all = |texts: &[Text]| texts.iter().map(|t| lang.of(t)).collect();
    EvmSignView {
        title: lang.of(&r.title),
        statement: lang.of(&statement),
        digits: r.digits(),
        digits_label: lang.of(&text!("Compare", "核对")),
        digits_hint: lang.of(&text!(
            "The first 8 hex digits of what is signed. The wallet that asked shows them, and so does Elume for the same code: sign only if they are the same.",
            "所签内容的前 8 位十六进制数字。发起请求的钱包会显示它们，Elume 读同一个动态码时也会显示：相同才签名。"
        )),
        account: lang.of(&text!("Signs with account #{}", "用账户 #{} 签名", r.from.index)),
        from_index: r.from.index,
        from_address: r.from.address.clone(),
        testnet: r.testnet,
        fields: r
            .fields
            .iter()
            .map(|f| SignField {
                label: lang.of(&f.label),
                value: lang.of(&f.value),
                address: f.address,
                danger: f.danger,
            })
            .collect(),
        message,
        warnings: all(&r.warnings),
        notices: all(&r.notices),
        details: r.details.iter().map(|(l, v)| Detail { label: lang.of(l), value: lang.of(v) }).collect(),
        hold_label: lang.of(&text!("Hold to sign", "按住签名")),
        reject_label: lang.of(&text!("Reject", "拒绝")),
    }
}

/// Lowercase hex, as the protocol writes bytes.
fn airkeys_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl App for Airkeys {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, event: Event, model: &mut Model) -> Cmd {
        let cmd = match event {
            Event::Action(a) => self.action(a, model),
            Event::Received(bytes) => match model.phase {
                Phase::Scan { purpose: Purpose::Request, .. } => self.received(model, &bytes),
                _ => Command::done(),
            },
            Event::QrScanned(mut payload) => {
                let cmd = match model.phase {
                    Phase::Scan { purpose: Purpose::Phrase, .. } => self.qr(model, &payload),
                    _ => Command::done(),
                };
                payload.zeroize(); // it may hold a phrase or its entropy
                cmd
            }
            Event::Progress { received, needed } => {
                if let Phase::Scan { progress, bar, .. } = &mut model.phase {
                    *progress = Some((received, needed));
                    // a code that has said how much it takes; short of 1 until it is complete
                    // (a fountain code may need a few more symbols than that), and never back:
                    // a failed file check, or another code, starts the count again
                    if needed > 0 {
                        *bar = bar.max((received as f32 / needed as f32).min(0.99));
                    }
                }
                Command::done()
            }
            Event::Seen { outline: seen, done: complete } => {
                if let Phase::Scan { outline, done, tip, .. } = &mut model.phase {
                    // the code gone: nothing to say about its cells
                    if seen.is_none() || complete {
                        *tip = None;
                    }
                    *outline = seen;
                    *done = complete;
                }
                Command::done()
            }
            Event::Tip(next) => {
                if let Phase::Scan { tip, outline: Some(_), done: false, .. } = &mut model.phase {
                    *tip = next;
                }
                Command::done()
            }
        };
        model.rev += 1;
        let platform = model.reconcile();
        Command::all([platform, cmd, render()])
    }

    fn view(&self, model: &Model) -> ViewModel {
        let wallet = model.wallet.as_ref();
        let lang = model.language;
        let say = |t: &Text| lang.of(t);
        let pick = |(en, zh): Words| lang.pick(en, zh).to_string();
        let screen = match (&model.phase, wallet) {
            _ if !model.offline() => Screen::Offline {
                radios: RADIOS
                    .iter()
                    .zip(model.radios)
                    .map(|(&(kind, name, on, active), state)| RadioRow {
                        kind,
                        name: pick(name),
                        state,
                        detail: match state {
                            RadioState::Off => None,
                            RadioState::On => Some(pick(on)),
                            RadioState::Active => Some(pick(active)),
                            RadioState::Unknown => Some(pick((
                                "This phone does not say. Airkeys counts it as on.",
                                "这部手机没有提供状态。Airkeys 按已打开处理。",
                            ))),
                        },
                    })
                    .collect(),
                wallet_open: wallet.is_some(),
            },
            (Phase::Welcome, _) => Screen::Welcome,
            (Phase::Import { text }, _) => Screen::Import { phrase: phrase_input(text, lang) },
            (Phase::Passphrase { passphrase, problem, .. }, _) => Screen::Passphrase {
                passphrase: passphrase.to_string(),
                problem: problem
                    .as_ref()
                    .map(say)
                    .or_else(|| check_passphrase(passphrase).err().map(|e| say(&e.into()))),
            },
            (Phase::Home, Some(w)) => Screen::Home {
                index: model.index,
                accounts: Network::ALL.iter().map(|&n| account_row(w, n, model.index, lang)).collect(),
                page: {
                    let p = page_of(model.index);
                    WheelPage {
                        first: p.start,
                        last: p.end - 1,
                        label: format!("#{} – #{}", p.start, p.end - 1),
                        previous: p.start > 0,
                        next: p.end < ACCOUNTS,
                    }
                },
            },
            (Phase::Account { network }, Some(w)) => {
                Screen::Account { account: account_row(w, *network, model.index, lang) }
            }
            (Phase::Connect { selected, all }, Some(_)) => Screen::Connect {
                index: model.index,
                scopes: vec![
                    ScopeChoice {
                        all: false,
                        title: say(&text!("Account #{}", "账户 #{}", model.index)),
                        detail: pick(("The account on the home screen.", "首页上的账户。")),
                        selected: !all,
                    },
                    ScopeChoice {
                        all: true,
                        title: say(&text!(
                            "Accounts #{} to #{}",
                            "账户 #{} 到 #{}",
                            page_of(model.index).start,
                            page_of(model.index).end - 1
                        )),
                        detail: say(&text!(
                            "{PAGE} accounts, for every balance. For another {PAGE}, turn the wheel on the home screen to them first. The web app and the services it reads balances from can tell these addresses belong together.",
                            "{PAGE} 个账户，可查看全部余额。要连接另外 {PAGE} 个，先在首页把滚轮转到那里。网页助手和它查询余额所用的服务能看出这些地址属于同一个钱包。"
                        )),
                        selected: *all,
                    },
                ],
                choices: Network::ALL
                    .iter()
                    .zip(selected)
                    .map(|(n, s)| NetworkChoice {
                        network: (*n).into(),
                        name: pick(network_name(*n)),
                        selected: *s,
                    })
                    .collect(),
            },
            (Phase::Code { title, caption, json, .. }, _) => Screen::Code {
                title: say(title),
                caption: say(caption),
                json: json.clone(),
                message: crate::view::lay_out_json(json),
                speeds: SPEEDS
                    .iter()
                    .map(|&(speed, label, detail)| SpeedChoice {
                        speed,
                        label: pick(label),
                        detail: pick(detail),
                        selected: speed == model.speed,
                    })
                    .collect(),
            },
            (Phase::Scan { purpose, progress, bar, outline, done, tip, problem, .. }, _) => {
                let (title, hint) = match purpose {
                    Purpose::Request => (
                        ("Scan request", "扫描请求"),
                        (
                            "Point the camera at the code on the web app's Send screen, on a SignThis page, or on a wallet that asks for a signature.",
                            "把摄像头对准网页助手“转出”页面、SignThis 页面或请求签名的钱包上的动态码。",
                        ),
                    ),
                    Purpose::Phrase => (
                        ("Scan recovery phrase", "扫描助记词"),
                        (
                            "Point the camera at your SeedQR or CompactSeedQR. You check the words before the wallet opens.",
                            "把摄像头对准你的 SeedQR 或 CompactSeedQR。打开钱包前，你会先核对这些词。",
                        ),
                    ),
                };
                let (received, needed) = progress.unwrap_or((0, 0));
                // a problem stops the camera: nothing in view until "try again"
                let (outline, done) = if problem.is_some() { (&None, &false) } else { (outline, done) };
                let state = match (done, outline) {
                    (true, _) => ScanState::Done,
                    (false, None) => ScanState::Searching,
                    (false, Some(_)) if received > 0 => ScanState::Receiving,
                    (false, Some(_)) => ScanState::Seen,
                };
                let status = match (purpose, state) {
                    (Purpose::Request, ScanState::Searching) => ("Looking for the code", "正在寻找动态码"),
                    (Purpose::Request, ScanState::Seen) => {
                        ("Code found. Hold steady.", "已找到动态码，请保持稳定")
                    }
                    (Purpose::Request, ScanState::Receiving) => ("Receiving", "正在接收"),
                    (Purpose::Request, ScanState::Done) => ("Received", "已接收"),
                    (Purpose::Phrase, ScanState::Searching) => ("Looking for the QR code", "正在寻找二维码"),
                    (Purpose::Phrase, ScanState::Seen | ScanState::Receiving) => {
                        ("QR code found. Hold steady.", "已找到二维码，请保持稳定")
                    }
                    (Purpose::Phrase, ScanState::Done) => ("Read", "已读取"),
                };
                let fraction = if *done { 1.0 } else { *bar };
                Screen::Scan {
                    title: pick(title),
                    hint: pick(hint),
                    state,
                    status: pick(status),
                    outline: outline.clone(),
                    tip: tip
                        .filter(|_| problem.is_none() && outline.is_some() && !*done)
                        .map(|t| tip_text(&t, lang)),
                    // a QR code has no parts to count
                    progress: (*purpose == Purpose::Request).then(|| ScanProgress {
                        received,
                        needed,
                        fraction,
                        label: format!("{}%", (fraction * 100.0).floor() as u32),
                    }),
                    problem: problem.as_ref().map(say),
                }
            }
            (Phase::Review { review }, Some(_)) => Screen::Review { review: review_view(review, lang) },
            (Phase::Passkey { review, typed, again }, Some(_)) => {
                Screen::Passkey { passkey: passkey_view(review, typed, again, lang) }
            }
            (Phase::EvmSign { review }, Some(_)) => Screen::EvmSign { sign: evm_sign_view(review, lang) },
            (Phase::Refused { title, message }, _) => {
                Screen::Refused { title: say(title), message: say(message) }
            }
            // a wallet screen without a wallet cannot happen; show the start
            (_, None) => Screen::Welcome,
        };
        ViewModel {
            rev: model.rev,
            screen,
            toast: model.toast.as_ref().map(say),
            version: format!(
                "Airkeys {} · protocol v{}",
                env!("CARGO_PKG_VERSION"),
                airkeys_wallet::protocol::VERSION
            ),
            language: lang,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_text_of_any_script_never_panics() {
        // more characters in fewer bytes, a replacement ending inside a multi-byte character,
        // an emoji pasted over a word
        for (old, new) in [("éé", "abc"), ("ab", "xé√"), ("aban", "😀 aban "), ("é aban", "aban aban ")]
        {
            let _ = autocomplete(old, new);
        }
        assert_eq!(*autocomplete("é", "é aban "), "é abandon ", "a finished word still completes");
    }

    #[test]
    fn completing_the_last_word() {
        assert_eq!(*complete_last("abandon aba", "abandon"), "abandon abandon ");
        assert_eq!(*complete_last("zo", "zoo"), "zoo ");
        assert_eq!(*complete_last("abandon ", "about"), "abandon about ");
    }

    #[test]
    fn finished_prefixes_expand_while_typing_forward() {
        assert_eq!(*autocomplete("", "a"), "a");
        assert_eq!(*autocomplete("ab", "aba"), "aba", "nothing changes mid-word");
        assert_eq!(*autocomplete("aban", "aban "), "abandon ");
        assert_eq!(*autocomplete("Aban", "Aban "), "abandon ");
        assert_eq!(*autocomplete("abandon actu", "abandon actu "), "abandon actual ");
        // a word that begins others stays itself; an ambiguous prefix stays as typed
        assert_eq!(*autocomplete("act", "act "), "act ");
        assert_eq!(*autocomplete("ab", "ab "), "ab ");
        // deleting never expands
        assert_eq!(*autocomplete("abandon abou ", "abandon abou"), "abandon abou");
        // a pasted phrase of prefixes expands in one go, except the word still open
        assert_eq!(*autocomplete("", "aban abou zoo"), "abandon about zoo");
        assert_eq!(*expand("aban abou", true), "abandon about");
    }

    #[test]
    fn phrase_hints() {
        let en = Language::En;
        let p = phrase_input("abandon abandon xyz abandon", en);
        assert_eq!(p.problem.as_deref(), Some("Word 3 is not in the BIP-39 word list."));
        assert_eq!(p.words[2].state, WordState::Unknown);
        let p = phrase_input("abandon ab", en);
        assert_eq!(p.suggestions, vec!["abandon", "ability", "able", "about"]);
        assert_eq!(p.words[1].state, WordState::Typing);
        assert!(p.problem.is_none());
        let p = phrase_input("abandon qq", en);
        assert!(p.problem.unwrap().contains("starts with “qq”"));
        let twelve = "abandon ".repeat(12);
        assert!(phrase_input(&twelve, en).problem.unwrap().contains("not valid"));
        let zh = phrase_input(&twelve, Language::Zh).problem.unwrap();
        assert!(zh.contains("助记词无效"), "{zh}");
        let ok = "abandon ".repeat(11) + "about ";
        let p = phrase_input(&ok, en);
        assert!(p.valid && p.problem.is_none() && p.suggestions.is_empty() && p.words.len() == 12);
    }
}
