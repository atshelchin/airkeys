//! What an EVM account signs besides the transfers it builds (PROTOCOL §10): EIP-712 typed
//! data, such as a Safe transaction it approves as an owner, and EIP-191 personal messages.
//!
//! **This is blind signing.** The phone computes the digest itself from the data it was given,
//! shows the first 8 hex digits of it and what the data's own fields say (the account, the kind,
//! the domain; a Safe transaction's `to`, `value` and `operation`), and says that it cannot read
//! what the signature does. Reading it is left to an explainer that films the same code (Elume)
//! and must show the same digits. There is no bare-hash signing (`eth_sign`): the phone always
//! hashes what it is given.
//!
//! [`review`] checks the request against the wallet; only [`EvmSignReview::sign`] signs, and
//! only what was reviewed.

use crate::amount::Amount;
use crate::eip712::{self, Json, SafeTx, TypedData};
use crate::hash::{hex, keccak256, unhex};
use crate::protocol::{Account, Source, valid_id};
use crate::{MAX_INDEX, Network, Result, Text, Wallet, bail, evm, registry, shown, text};
use k256::ecdsa::{RecoveryId, Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

/// What a request asks the account to sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// EIP-712 typed data (`eth_signTypedData_v4`), read and hashed by the phone.
    TypedData(Box<TypedData>),
    /// An EIP-191 personal message (`personal_sign`): its bytes, 1 or more.
    Message(Vec<u8>),
}

impl Payload {
    /// The digest that is signed: EIP-712's hash, or EIP-191's.
    pub fn digest(&self) -> [u8; 32] {
        match self {
            Payload::TypedData(t) => t.digest(),
            Payload::Message(m) => message_digest(m),
        }
    }
}

/// An `evm-sign` request, wallet → phone (PROTOCOL §10.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvmSignRequest {
    pub id: String,
    pub from: Source,
    pub payload: Payload,
}

/// An `evm-signed` reply, phone → wallet (PROTOCOL §10.2): the account, the digest the phone
/// computed and its signature, `r ‖ s ‖ v` with `v` 27 or 28. Hex with `0x`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvmSigned {
    pub id: String,
    pub address: String,
    pub digest: String,
    pub signature: String,
}

/// EIP-191 version `0x45` (`personal_sign`): keccak256 of `"\x19Ethereum Signed Message:\n"`,
/// the length in decimal, and the bytes.
pub fn message_digest(bytes: &[u8]) -> [u8; 32] {
    let prefix = format!("\x19Ethereum Signed Message:\n{}", bytes.len());
    keccak256(&[prefix.as_bytes(), bytes].concat())
}

/// The digits to compare: the first 4 bytes of a digest, as 8 lowercase hex digits.
pub fn digits(digest: &[u8; 32]) -> String {
    hex(&digest[..4])
}

/// `0x` and lowercase hex.
fn hex0x(b: &[u8]) -> String {
    format!("0x{}", hex(b))
}

/// The address whose key made `signature` (65 bytes, `v` 27 or 28) over `digest`.
pub fn recover(digest: &[u8; 32], signature: &[u8]) -> Option<evm::Address> {
    let (rs, v) = (signature.get(..64)?, *signature.get(64)?);
    if signature.len() != 65 || !(v == 27 || v == 28) {
        return None;
    }
    let sig = Signature::from_slice(rs).ok()?;
    let key = VerifyingKey::recover_from_prehash(digest, &sig, RecoveryId::new(v == 28, false)).ok()?;
    let point = key.to_sec1_point(false);
    Some(keccak256(&point.as_bytes()[1..])[12..].try_into().unwrap())
}

// ---------------------------------------------------------------- reading the request

impl EvmSignRequest {
    /// The fields of §10.1 after `airkeys` and `type`: `id`, `from`, and exactly one of
    /// `typedData` and `message`; nothing else, nothing `null`. `tree` is the whole message as
    /// read by [`Json::parse`].
    pub(crate) fn parse(tree: &Json) -> Result<EvmSignRequest> {
        let Json::Object(members) = tree else {
            bail!("This is not an Airkeys message.", "这不是 Airkeys 消息。")
        };
        for (k, v) in members {
            if !matches!(k.as_str(), "airkeys" | "type" | "id" | "from" | "typedData" | "message") {
                bail!("The message has an unknown field “{}”.", "消息里有未知字段“{}”。", shown(k));
            }
            if *v == Json::Null {
                bail!("“{}” is not valid: null.", "“{}”无效：null。", shown(k));
            }
        }
        let Some(Json::String(id)) = tree.get("id") else {
            bail!("The request id is not valid.", "请求 id 无效。")
        };
        if !valid_id(id) {
            bail!("The request id is not valid.", "请求 id 无效。");
        }
        let Some(from) = tree.get("from") else {
            bail!("The message has no “from”.", "消息里没有“from”。")
        };
        let from = match (from, from.get("index"), from.get("address")) {
            (Json::Object(m), Some(Json::Number(eip712::Num::U(i))), Some(Json::String(a)))
                if m.len() == 2 && *i <= u32::MAX as u64 =>
            {
                Source { index: *i as u32, address: a.clone() }
            }
            _ => bail!(
                "“from” is not valid: it has “index” (an account number) and “address”, and nothing else.",
                "“from”无效：它应只有“index”（账户编号）和“address”。"
            ),
        };
        let payload = match (tree.get("typedData"), tree.get("message")) {
            (Some(_), Some(_)) => bail!(
                "The request has both “typedData” and “message”: it asks for one signature.",
                "请求里同时有“typedData”和“message”：一个请求只签一样东西。"
            ),
            (None, None) => bail!(
                "The request has neither “typedData” nor “message”.",
                "请求里既没有“typedData”，也没有“message”。"
            ),
            (Some(t), None) => Payload::TypedData(Box::new(TypedData::parse(t)?)),
            (None, Some(m)) => {
                let bytes = match m {
                    Json::String(s) => s.strip_prefix("0x").filter(|h| !h.is_empty()).and_then(unhex),
                    _ => None,
                };
                match bytes {
                    Some(b) => Payload::Message(b),
                    None => bail!(
                        "“message” is not valid: it is 0x and the message's bytes in lowercase hex, at least one.",
                        "“message”无效：应为 0x 加消息字节的小写十六进制，至少一个字节。"
                    ),
                }
            }
        };
        Ok(EvmSignRequest { id: id.clone(), from, payload })
    }
}

impl EvmSigned {
    /// The shape of §10.2: a valid id, an address, a 32-byte digest and a 65-byte signature, in
    /// `0x` lowercase hex (the address checksummed or not).
    pub(crate) fn check(&self) -> Result<()> {
        let hex_of = |s: &str, n: usize| s.strip_prefix("0x").and_then(unhex).is_some_and(|b| b.len() == n);
        if !valid_id(&self.id)
            || evm::parse_address(&self.address).is_err()
            || !hex_of(&self.digest, 32)
            || !hex_of(&self.signature, 65)
        {
            bail!("The signed reply is not valid.", "签名回复无效。");
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- the review

/// What the phone tells of the data: a Safe transaction, other typed data, or a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Safe,
    TypedData,
    Message,
}

/// A line of the review: a label and its value, as the data states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: Text,
    pub value: Text,
    /// The value is an address, shown whole.
    pub address: bool,
    /// Something to look at twice (a delegatecall).
    pub danger: bool,
}

/// A personal message as it can be shown: text when it is printable UTF-8, its invisible
/// characters written out (`⟨U+200B⟩`), else hex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub hex: bool,
    /// The message's length in bytes.
    pub bytes: usize,
    /// How many of its bytes the text shows: all, unless the message is longer than the phone
    /// shows ([`MAX_SHOWN`]).
    pub shown: usize,
    /// The text stops short of the whole message.
    pub cut: bool,
}

/// The most characters of a message the phone shows (and half as many bytes in hex).
pub const MAX_SHOWN: usize = 4096;

/// Characters that are invisible, or look like a plain space, and so are written out.
fn invisible(c: char) -> bool {
    matches!(c as u32,
        0x09 | 0x0d | 0xa0 | 0xad | 0x34f | 0x61c | 0x115f | 0x1160 | 0x1680 | 0x17b4 | 0x17b5
        | 0x180b..=0x180f | 0x2000..=0x200f | 0x2028..=0x202f | 0x205f..=0x206f | 0x3000 | 0x3164
        | 0xe000..=0xf8ff | 0xfe00..=0xfe0f | 0xfeff | 0xffa0 | 0xfff0..=0xffff | 0x1d173..=0x1d17a
        | 0xe0000..=0xe0fff | 0xf0000..=0x10ffff)
}

/// A message as the phone shows it ([`Shown`]): UTF-8 with no control character but a line
/// break, tab or carriage return is text; anything else is hex.
pub fn readable(bytes: &[u8]) -> Shown {
    let text = std::str::from_utf8(bytes)
        .ok()
        .filter(|t| !t.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r')));
    match text {
        Some(t) => {
            let mut out = String::new();
            let mut shown = t.len();
            for (n, (at, c)) in t.char_indices().enumerate() {
                if n == MAX_SHOWN {
                    shown = at;
                    break;
                }
                if invisible(c) {
                    out.push_str(&format!("⟨U+{:04X}⟩", c as u32));
                } else {
                    out.push(c);
                }
            }
            Shown { text: out, hex: false, bytes: bytes.len(), shown, cut: shown < bytes.len() }
        }
        None => {
            let n = bytes.len().min(MAX_SHOWN / 2);
            Shown { text: hex0x(&bytes[..n]), hex: true, bytes: bytes.len(), shown: n, cut: n < bytes.len() }
        }
    }
}

/// A request the phone can sign, as the person sees it before deciding.
#[derive(Clone, Debug)]
pub struct EvmSignReview {
    pub id: String,
    pub from: Account,
    pub kind: Kind,
    pub digest: [u8; 32],
    /// "Safe transaction", "Typed data", "Message".
    pub title: Text,
    /// The data's own fields: the Safe, the chain, `to`, `value`, `operation`; or the type,
    /// the domain's name, the chain and the contract.
    pub fields: Vec<Field>,
    /// A personal message, to read.
    pub message: Option<Shown>,
    /// A listed test network.
    pub testnet: bool,
    pub details: Vec<(Text, Text)>,
    pub warnings: Vec<Text>,
    pub notices: Vec<Text>,
    payload: Payload,
}

/// "Ethereum", "Base", "Chain 12345" (or the id in full when it is past 64 bits); the listed
/// chain, when there is one.
fn chain_of(id: &[u8; 32]) -> (Text, Option<&'static registry::Chain>) {
    let small = id[..24].iter().all(|&b| b == 0).then(|| u64::from_be_bytes(id[24..].try_into().unwrap()));
    match small.and_then(|n| registry::get().evm_chain(n)) {
        Some(c) => (text!("{} · chain {}", "{} · 链 {}", c.name, c.chain_id.unwrap()), Some(c)),
        None => (text!("Chain {}", "链 {}", eip712::to_decimal(id)), None),
    }
}

fn address_field(label: Text, a: &evm::Address) -> Field {
    Field { label, value: Text::same(evm::checksum(a)), address: true, danger: false }
}

fn field(label: Text, value: Text) -> Field {
    Field { label, value, address: false, danger: false }
}

/// Checks a request against this wallet (PROTOCOL §10.4) and says what the phone shows.
pub fn review(request: &EvmSignRequest, wallet: &Wallet) -> Result<EvmSignReview> {
    let from = &request.from;
    if from.index > MAX_INDEX {
        bail!("Account numbers go up to {MAX_INDEX}.", "账户编号最大为 {MAX_INDEX}。");
    }
    let derived = wallet.address(Network::Evm, from.index)?;
    if derived != from.address {
        bail!(
            "This request is for another wallet: it signs with {}, but account #{} of this wallet is {derived}. Check the recovery phrase and passphrase.",
            "这个请求属于另一个钱包：它用 {} 签名，但本钱包的账户 #{} 是 {derived}。请检查助记词和密码短语。",
            shown(&from.address),
            from.index
        );
    }
    let digest = request.payload.digest();
    let mut r = EvmSignReview {
        id: request.id.clone(),
        from: Account { network: Network::Evm, index: from.index, address: derived },
        kind: Kind::Message,
        digest,
        title: text!("Message", "消息"),
        fields: Vec::new(),
        message: None,
        testnet: false,
        details: vec![(text!("Digest", "摘要"), Text::same(hex0x(&digest)))],
        warnings: Vec::new(),
        notices: Vec::new(),
        payload: request.payload.clone(),
    };
    match &request.payload {
        Payload::Message(m) => {
            let shown = readable(m);
            r.details.push((text!("Length", "长度"), text!("{} bytes", "{} 字节", m.len())));
            r.details.push((text!("Standard", "标准"), Text::same("EIP-191 (personal_sign)")));
            r.message = Some(shown);
        }
        Payload::TypedData(t) => review_typed(t, &mut r),
    }
    r.notices.push(text!(
        "Signing reveals the public key of EVM account #{}: anyone with the signature can compute it, as from a transaction. Anything left at this address is then exposed.",
        "签名会公开 EVM 账户 #{} 的公钥：拿到签名的人都能算出它，和交易一样。之后留在这个地址上的资产都会暴露。",
        from.index
    ));
    Ok(r)
}

fn review_typed(t: &TypedData, r: &mut EvmSignReview) {
    let chain = t.chain_id().map(|id| chain_of(&id));
    let listed = chain.as_ref().and_then(|(_, c)| *c);
    r.testnet = listed.is_some_and(|c| c.testnet);
    match (&chain, t.chain_id()) {
        (Some((_, None)), Some(id)) => r.warnings.push(text!(
            "Chain {} is not in Airkeys' list: only its number is shown.",
            "链 {} 不在 Airkeys 的列表中：只显示它的编号。",
            eip712::to_decimal(&id)
        )),
        (None, _) => r.warnings.push(text!(
            "The data names no chain: the signature may be accepted on every chain.",
            "数据没有指明链：这个签名可能在所有链上都被接受。"
        )),
        _ => {}
    }
    let network = chain.as_ref().map(|(name, _)| field(text!("Network", "网络"), name.clone()));
    if let Some(safe) = t.safe_tx() {
        let address = t.verifying_contract().expect("a Safe's domain has its address");
        r.kind = Kind::Safe;
        r.title = text!("Safe transaction", "Safe 交易");
        r.fields.push(address_field(text!("Safe", "Safe"), &address));
        r.fields.extend(network);
        review_safe(&safe, &address, listed, r);
    } else {
        r.kind = Kind::TypedData;
        r.title = text!("Typed data", "类型化数据");
        r.fields.push(field(text!("Type", "类型"), Text::same(t.primary_type())));
        if let Some(name) = t.domain_name() {
            r.fields.push(field(text!("Domain", "域"), Text::same(shown(name))));
        }
        r.fields.extend(network);
        if let Some(c) = t.verifying_contract() {
            r.fields.push(address_field(text!("Contract", "合约"), &c));
        }
    }
    if let Some(v) = t.domain_version() {
        r.details.push((text!("Domain version", "域版本"), Text::same(shown(v))));
    }
    if let Some(s) = t.salt() {
        r.details.push((text!("Domain salt", "域盐值"), Text::same(hex0x(&s))));
    }
    r.details.push((text!("Domain type", "域类型"), Text::same(t.domain_encoding())));
    r.details.push((text!("Signed type", "签名的类型"), Text::same(t.primary_encoding())));
    r.details.push((text!("Domain separator", "域分隔符"), Text::same(hex0x(&t.domain_separator()))));
    r.details.push((text!("Message hash", "消息哈希"), Text::same(hex0x(&t.message_hash()))));
    r.details.push((text!("Standard", "标准"), Text::same("EIP-712 (eth_signTypedData_v4)")));
}

/// A whole number of wei as the chain's coin: "1.5 ETH"; "1.5 native coin" on a chain Airkeys
/// does not list.
fn coin(wei: &[u8; 32], chain: Option<&registry::Chain>) -> Text {
    let amount = Amount::parse(&eip712::to_decimal(wei)).expect("a 256-bit value is an amount");
    match chain {
        Some(c) => Text::same(format!("{} {}", amount.format(c.decimals), c.symbol)),
        None => text!("{} native coin", "{} 原生币", amount.format(18)),
    }
}

fn review_safe(s: &SafeTx, safe: &evm::Address, chain: Option<&registry::Chain>, r: &mut EvmSignReview) {
    r.fields.push(address_field(text!("To", "调用"), &s.to));
    r.fields.push(field(text!("Value", "金额"), coin(&s.value, chain)));
    let (operation, danger) = match s.operation {
        0 => (text!("Call", "调用（call）"), false),
        1 => (text!("Delegatecall", "委托调用（delegatecall）"), true),
        n => (text!("{} (not a Safe operation)", "{}（不是 Safe 的操作）", n), true),
    };
    r.fields.push(Field { label: text!("Operation", "操作"), value: operation, address: false, danger });
    r.fields.push(field(
        text!("Data", "数据"),
        if s.data.is_empty() {
            text!("None", "无")
        } else {
            text!("{} bytes, not decoded by the phone", "{} 字节，手机不解码", s.data.len())
        },
    ));
    match s.operation {
        0 => {}
        1 => r.warnings.push(text!(
            "Delegatecall: the code at {} runs as the Safe itself, with all its funds and its owners. Sign only for a contract you know, such as Safe's MultiSend.",
            "委托调用：{} 处的代码会以 Safe 自身的身份运行，能动用它的全部资金和所有者设置。只为你认识的合约签名，比如 Safe 的 MultiSend。",
            evm::checksum(&s.to)
        )),
        n => r.warnings.push(text!(
            "Operation {} is neither a call nor a delegatecall: the Safe refuses this transaction.",
            "操作 {} 既不是 call 也不是 delegatecall：Safe 会拒绝这笔交易。",
            n
        )),
    }
    if s.to == *safe {
        r.notices.push(text!(
            "It calls the Safe itself, as a change of its owners, threshold or modules does.",
            "它调用的是 Safe 自身，修改所有者、门槛或模块时就是这样。"
        ));
    }
    let zero = [0u8; 32];
    let token = if s.gas_token == [0; 20] { None } else { Some(evm::checksum(&s.gas_token)) };
    let receiver = if s.refund_receiver == [0; 20] { None } else { Some(evm::checksum(&s.refund_receiver)) };
    if s.gas_price != zero {
        let price = eip712::to_decimal(&s.gas_price);
        r.warnings.push(match (&token, &receiver) {
            (None, None) => text!(
                "The Safe pays back the gas of this transaction, at up to {} wei per gas, to whoever executes it.",
                "Safe 会为这笔交易退还 gas 费，每 gas 最多 {} wei，付给执行它的人。",
                price
            ),
            _ => text!(
                "The Safe pays back the gas of this transaction, at up to {} per gas in {}, to {}.",
                "Safe 会为这笔交易退还 gas 费，每 gas 最多 {}，以 {} 支付，付给 {}。",
                price,
                token.clone().unwrap_or_else(|| "ETH".into()),
                receiver.clone().unwrap_or_else(|| "tx.origin".into())
            ),
        });
    }
    r.details.push((Text::same("Nonce"), Text::same(eip712::to_decimal(&s.nonce))));
    r.details.push((Text::same("safeTxGas"), Text::same(eip712::to_decimal(&s.safe_tx_gas))));
    r.details.push((Text::same("baseGas"), Text::same(eip712::to_decimal(&s.base_gas))));
    r.details.push((Text::same("gasPrice"), Text::same(eip712::to_decimal(&s.gas_price))));
    r.details.push((Text::same("gasToken"), Text::same(evm::checksum(&s.gas_token))));
    r.details.push((Text::same("refundReceiver"), Text::same(evm::checksum(&s.refund_receiver))));
    if !s.data.is_empty() {
        r.details.push((text!("Data", "数据"), Text::same(hex0x(&s.data))));
    }
    r.details.push((text!("Value in wei", "金额（wei）"), Text::same(eip712::to_decimal(&s.value))));
}

impl EvmSignReview {
    /// The digits to compare: the first 8 hex digits of the digest.
    pub fn digits(&self) -> String {
        digits(&self.digest)
    }

    /// What was asked: the typed data or the message.
    pub fn payload(&self) -> &Payload {
        &self.payload
    }

    /// Signs the digest with the account's key: RFC 6979, low *s*, `v` 27 or 28.
    pub fn sign(&self, wallet: &Wallet) -> Result<EvmSigned> {
        let key = wallet.key(Network::Evm, self.from.index)?;
        let (sig, recid) = key.sign_prehash_recoverable(&self.digest);
        let mut out = sig.to_bytes().to_vec();
        out.push(27 + recid.is_y_odd() as u8);
        Ok(EvmSigned {
            id: self.id.clone(),
            address: self.from.address.clone(),
            digest: hex0x(&self.digest),
            signature: hex0x(&out),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_read_as_text_or_hex() {
        let s = readable(b"Hello\nAirkeys");
        assert_eq!((s.text.as_str(), s.hex, s.cut), ("Hello\nAirkeys", false, false));
        let s = readable("pay\u{200b}me\u{202e}\t".as_bytes());
        assert_eq!(s.text, "pay⟨U+200B⟩me⟨U+202E⟩⟨U+0009⟩");
        let s = readable(&[0xde, 0xad, 0xbe, 0xef]);
        assert_eq!((s.text.as_str(), s.hex), ("0xdeadbeef", true));
        assert!(readable(b"a\x00b").hex, "a control character: hex");
        assert!(readable(&[0xff, 0xfe]).hex, "not UTF-8: hex");
        let long = readable(&vec![b'a'; MAX_SHOWN + 1]);
        assert!(
            long.cut
                && long.text.len() == MAX_SHOWN
                && long.bytes == MAX_SHOWN + 1
                && long.shown == MAX_SHOWN
        );
        let long = readable(&vec![0; MAX_SHOWN]);
        assert!(long.cut && long.text.len() == 2 + MAX_SHOWN && long.shown == MAX_SHOWN / 2);
        assert_eq!(readable("é".repeat(MAX_SHOWN + 1).as_bytes()).shown, 2 * MAX_SHOWN, "in bytes");
    }

    #[test]
    fn eip191_digest() {
        // the digest ethers and viem give for hashMessage("hello")
        assert_eq!(
            hex(&message_digest(b"hello")),
            "50b2c43fd39106bafbba0da34fc430e1f91e3c96ea2acee2bc34119f92b37750"
        );
    }
}
