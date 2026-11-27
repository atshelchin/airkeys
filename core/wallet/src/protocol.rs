//! The Airkeys wire protocol, version 1: its messages and their exact JSON
//! ([`docs/PROTOCOL.md`](https://github.com/atshelchin/airkeys/blob/main/docs/PROTOCOL.md)). What a request means and whether the
//! phone signs it is [`review()`](crate::review()), for a passkey request
//! [`passkey::review`](crate::passkey::review), and for typed data or a message
//! [`evm_sign::review`](crate::evm_sign::review).

use crate::amount::Amount;
use crate::eip712::Json;
use crate::evm_sign::{EvmSignRequest, EvmSigned, Payload};
use crate::{Network, Result, bail, shown};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The protocol version this crate speaks: the `airkeys` field of every message (PROTOCOL §8).
pub const VERSION: u64 = 1;
/// The largest message a receiver accepts (PROTOCOL §2.6).
pub const MAX_MESSAGE: usize = 1 << 20;
/// Every account number the phone offers (100) on both networks.
pub const MAX_ACCOUNTS: usize = 200;

/// An account of this wallet, as `accounts` and `signed` list it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub network: Network,
    pub index: u32,
    pub address: String,
}

/// The account a request spends from: both fields, so the phone can tell that the request
/// was made for this wallet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub index: u32,
    pub address: String,
}

/// An account reference (PROTOCOL §3): an address, an account of this wallet, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// The token an EVM transfer moves: its contract, and the symbol and decimals the request
/// claims for it (checked against the registry, PROTOCOL §5.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenRef {
    pub address: String,
    pub symbol: String,
    pub decimals: u8,
}

// ---------------------------------------------------------------- sign requests

/// A coin a Bitcoin request spends, with the whole transaction that created it (PROTOCOL §5.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BtcInput {
    pub txid: String,
    pub vout: u32,
    pub amount: Amount,
    pub prev_tx: String,
}

/// A payment of a Bitcoin request (PROTOCOL §5.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BtcOutput {
    pub to: Target,
    pub amount: Amount,
}

/// The Bitcoin part of a `sign` request: one transaction (PROTOCOL §5.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinSign {
    pub inputs: Vec<BtcInput>,
    pub outputs: Vec<BtcOutput>,
}

/// One EVM transaction of a request: a native or token transfer, with its nonce and fees
/// (PROTOCOL §5.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EvmTx {
    pub to: Target,
    pub amount: Amount,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<TokenRef>,
    pub nonce: u64,
    pub gas: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fee_per_gas: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_priority_fee_per_gas: Option<Amount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gas_price: Option<Amount>,
}

/// The EVM part of a `sign` request: a chain and its transactions, in nonce order
/// (PROTOCOL §5.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EvmSign {
    pub chain_id: u64,
    pub txs: Vec<EvmTx>,
}

/// What a `sign` request asks for, by network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Bitcoin(BitcoinSign),
    Evm(EvmSign),
}

impl Body {
    /// The network the request is for.
    pub fn network(&self) -> Network {
        match self {
            Body::Bitcoin(_) => Network::Bitcoin,
            Body::Evm(_) => Network::Evm,
        }
    }
}

/// A `sign` request, web → phone (PROTOCOL §5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignRequest {
    pub id: String,
    pub from: Source,
    pub body: Body,
}

// ---------------------------------------------------------------- signed

/// A signed transaction of a reply: its hash and the raw bytes to broadcast, both hex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedTx {
    pub hash: String,
    pub raw: String,
}

/// A `signed` reply, phone → web: the request's id, its transactions, and the accounts of
/// this wallet it paid (PROTOCOL §6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub id: String,
    pub network: Network,
    pub txs: Vec<SignedTx>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<Account>,
}

// ---------------------------------------------------------------- passkeys

/// The most credential ids a `passkey` request names, and the most algorithms it lists
/// (PROTOCOL §9.2, as SignThis limits them).
pub const MAX_PASSKEY_LIST: usize = 16;
/// The longest name a `create` request may suggest, in UTF-8 bytes (any text: a suggestion).
pub const MAX_PASSKEY_NAME: usize = 64;

/// What a `passkey` request asks for, as WebAuthn names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// Make a passkey: its public key goes back.
    Create,
    /// Sign with a passkey.
    Get,
}

/// A `passkey` request, page → phone (PROTOCOL §9.2): sign `clientDataHash` for `rpId`. Byte
/// fields are hex as written, checked by [`passkey::review`](crate::passkey::review).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasskeyRequest {
    pub id: String,
    pub method: Method,
    pub rp_id: String,
    pub client_data_hash: String,
    /// `get` only: the credential ids that may answer; absent, any passkey may.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<Vec<String>>,
    /// `create` only: the name the requester suggests, any text; it may not be a nickname.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `create` only: the COSE algorithms the requester accepts, in its order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algs: Option<Vec<i64>>,
}

/// A `passkey-signed` reply, phone → page (PROTOCOL §9.3). `alg` and `publicKey` for `create`
/// only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PasskeySigned {
    pub id: String,
    pub credential_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alg: Option<i64>,
    /// SubjectPublicKeyInfo, hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    pub authenticator_data: String,
    /// DER, hex.
    pub signature: String,
}

/// Lowercase hex of at least one byte (PROTOCOL §2.4).
fn hex_bytes(s: &str) -> bool {
    !s.is_empty() && crate::hash::unhex(s).is_some()
}

impl PasskeyRequest {
    /// The shape of §9.2: the fields of its method and no other, each within its limits.
    fn check(&self) -> Result<()> {
        if !valid_id(&self.id) {
            bail!("The request id is not valid.", "请求 id 无效。");
        }
        let create_fields = self.name.is_some() && self.algs.is_some() && self.credentials.is_none();
        let get_fields = self.name.is_none() && self.algs.is_none();
        match self.method {
            Method::Create if !create_fields => bail!(
                "A create request has “name” and “algs”, and no “credentials”.",
                "创建请求必须有“name”和“algs”，不能有“credentials”。"
            ),
            Method::Get if !get_fields => {
                bail!("A get request has no “name” or “algs”.", "签名请求不能有“name”或“algs”。")
            }
            _ => {}
        }
        if !(1..=253).contains(&self.rp_id.len()) {
            bail!("The site name (rpId) is 1 to 253 bytes.", "网站名（rpId）应为 1 到 253 字节。");
        }
        if !hex_bytes(&self.client_data_hash) {
            bail!("“clientDataHash” is not lowercase hex.", "“clientDataHash”不是小写十六进制。");
        }
        if let Some(ids) = &self.credentials
            && (!(1..=MAX_PASSKEY_LIST).contains(&ids.len()) || !ids.iter().all(|id| hex_bytes(id)))
        {
            bail!(
                "“credentials” lists 1 to {MAX_PASSKEY_LIST} credential ids in lowercase hex.",
                "“credentials”应列出 1 到 {MAX_PASSKEY_LIST} 个小写十六进制的凭据 id。"
            );
        }
        if let Some(name) = &self.name
            && !(1..=MAX_PASSKEY_NAME).contains(&name.len())
        {
            bail!("“name” is 1 to 64 bytes.", "“name”应为 1 到 64 字节。");
        }
        if let Some(algs) = &self.algs
            && (!(1..=MAX_PASSKEY_LIST).contains(&algs.len())
                || algs.iter().any(|a| i32::try_from(*a).is_err()))
        {
            bail!(
                "“algs” lists 1 to {MAX_PASSKEY_LIST} COSE algorithm numbers.",
                "“algs”应列出 1 到 {MAX_PASSKEY_LIST} 个 COSE 算法编号。"
            );
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- messages

/// An Airkeys message: one of PROTOCOL §4–§6, a passkey message of §9, or a message of §10
/// (typed data or a personal message for an EVM account).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Accounts(Vec<Account>),
    Sign(SignRequest),
    Signed(Signed),
    Passkey(PasskeyRequest),
    PasskeySigned(PasskeySigned),
    EvmSign(EvmSignRequest),
    EvmSigned(EvmSigned),
}

/// `id`: 1–64 characters of `[A-Za-z0-9_-]` (PROTOCOL §5).
pub fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn take<T: DeserializeOwned>(map: &mut Map<String, Value>, key: &str) -> Result<T> {
    let Some(v) = map.remove(key) else {
        bail!("The message has no “{key}”.", "消息里没有“{key}”。")
    };
    serde_json::from_value(v)
        .map_err(|e| crate::err!("“{key}” is not valid: {}.", "“{key}”无效：{}。", shown(&e.to_string())))
}

fn rest<T: DeserializeOwned>(map: Map<String, Value>) -> Result<T> {
    serde_json::from_value(Value::Object(map))
        .map_err(|e| crate::err!("The message is not valid: {}.", "消息无效：{}。", shown(&e.to_string())))
}

impl Message {
    /// Parses and checks the shape of a message (§2). Whether a request can be signed is
    /// decided by [`crate::review::review`].
    pub fn parse(bytes: &[u8]) -> Result<Message> {
        if bytes.len() > MAX_MESSAGE {
            bail!("The message is larger than 1 MiB.", "消息超过 1 MiB。");
        }
        let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(bytes) else {
            bail!("This is not an Airkeys message.", "这不是 Airkeys 消息。");
        };
        match map.remove("airkeys") {
            Some(Value::Number(n)) if n.as_u64() == Some(VERSION) => {}
            Some(Value::Number(n)) => {
                bail!(
                    "This message uses Airkeys protocol version {n}. This app speaks version {VERSION}.",
                    "这条消息使用 Airkeys 协议版本 {n}，本应用使用版本 {VERSION}。"
                )
            }
            _ => bail!("This is not an Airkeys message.", "这不是 Airkeys 消息。"),
        }
        let kind: String = take(&mut map, "type")?;
        let message = match kind.as_str() {
            "accounts" => {
                let accounts: Vec<Account> = take(&mut map, "accounts")?;
                if !(1..=MAX_ACCOUNTS).contains(&accounts.len()) {
                    bail!(
                        "An accounts message lists 1 to {MAX_ACCOUNTS} accounts.",
                        "账户消息应列出 1 到 {MAX_ACCOUNTS} 个账户。"
                    );
                }
                if let Some(k) = map.keys().next() {
                    bail!("The message has an unknown field “{}”.", "消息里有未知字段“{}”。", shown(k));
                }
                Message::Accounts(accounts)
            }
            "sign" => {
                let id: String = take(&mut map, "id")?;
                if !valid_id(&id) {
                    bail!("The request id is not valid.", "请求 id 无效。");
                }
                let network: Network = take(&mut map, "network")?;
                let from: Source = take(&mut map, "from")?;
                let body = match network {
                    Network::Bitcoin => Body::Bitcoin(rest(map)?),
                    Network::Evm => Body::Evm(rest(map)?),
                };
                Message::Sign(SignRequest { id, from, body })
            }
            "signed" => Message::Signed(rest(map)?),
            // read again, strictly: no member twice anywhere, objects in their order
            "evm-sign" => Message::EvmSign(EvmSignRequest::parse(&Json::parse(bytes)?)?),
            "evm-signed" => {
                if let Some(k) = map.iter().find(|(_, v)| v.is_null()).map(|(k, _)| k) {
                    bail!("“{}” is not valid: null.", "“{}”无效：null。", shown(k));
                }
                let r: EvmSigned = rest(map)?;
                r.check()?;
                Message::EvmSigned(r)
            }
            "passkey" | "passkey-signed" => {
                // an absent field and a null one are not the same message
                if let Some(k) = map.iter().find(|(_, v)| v.is_null()).map(|(k, _)| k) {
                    bail!("“{}” is not valid: null.", "“{}”无效：null。", shown(k));
                }
                if kind == "passkey" {
                    let r: PasskeyRequest = rest(map)?;
                    r.check()?;
                    Message::Passkey(r)
                } else {
                    Message::PasskeySigned(rest(map)?)
                }
            }
            other => {
                bail!("“{}” is not an Airkeys message type.", "“{}”不是 Airkeys 消息类型。", shown(other))
            }
        };
        Ok(message)
    }

    /// The message's `type`: "accounts", "sign", "signed", "passkey", "passkey-signed",
    /// "evm-sign" or "evm-signed".
    pub fn type_name(&self) -> &'static str {
        match self {
            Message::Accounts(_) => "accounts",
            Message::Sign(_) => "sign",
            Message::Signed(_) => "signed",
            Message::Passkey(_) => "passkey",
            Message::PasskeySigned(_) => "passkey-signed",
            Message::EvmSign(_) => "evm-sign",
            Message::EvmSigned(_) => "evm-signed",
        }
    }

    /// Compact JSON: `airkeys` and `type` first, then the fields in the order of §4–§6, §9 and
    /// §10 (typed data with its members in the order they arrived).
    pub fn to_json(&self) -> String {
        #[derive(Serialize)]
        struct Envelope<'a, T: Serialize> {
            airkeys: u64,
            #[serde(rename = "type")]
            kind: &'a str,
            #[serde(flatten)]
            body: T,
        }
        #[derive(Serialize)]
        struct AccountsBody<'a> {
            accounts: &'a [Account],
        }
        #[derive(Serialize)]
        struct SignBody<'a, B: Serialize> {
            id: &'a str,
            network: Network,
            from: &'a Source,
            #[serde(flatten)]
            body: &'a B,
        }
        #[derive(Serialize)]
        struct EvmSignBody<'a> {
            id: &'a str,
            from: &'a Source,
            #[serde(rename = "typedData", skip_serializing_if = "Option::is_none")]
            typed_data: Option<&'a Json>,
            #[serde(skip_serializing_if = "Option::is_none")]
            message: Option<String>,
        }
        fn json<T: Serialize>(kind: &str, body: T) -> String {
            serde_json::to_string(&Envelope { airkeys: VERSION, kind, body }).expect("serialisable")
        }
        let kind = self.type_name();
        match self {
            Message::Accounts(accounts) => json(kind, AccountsBody { accounts }),
            Message::Signed(signed) => json(kind, signed),
            Message::Passkey(r) => json(kind, r),
            Message::PasskeySigned(r) => json(kind, r),
            Message::EvmSigned(r) => json(kind, r),
            Message::EvmSign(r) => {
                let (typed_data, message) = match &r.payload {
                    Payload::TypedData(t) => (Some(t.json()), None),
                    Payload::Message(m) => (None, Some(format!("0x{}", crate::hash::hex(m)))),
                };
                json(kind, EvmSignBody { id: &r.id, from: &r.from, typed_data, message })
            }
            Message::Sign(r) => {
                let (id, network, from) = (r.id.as_str(), r.body.network(), &r.from);
                match &r.body {
                    Body::Bitcoin(body) => json(kind, SignBody { id, network, from, body }),
                    Body::Evm(body) => json(kind, SignBody { id, network, from, body }),
                }
            }
        }
    }

    /// The Lumen Code file name (PROTOCOL §2.1).
    pub fn file_name(&self) -> String {
        format!("airkeys-{}.json", self.type_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_rules() {
        let e = |s: &str| Message::parse(s.as_bytes()).err().unwrap().en;
        assert!(e("[]").contains("not an Airkeys"));
        assert!(e(r#"{"type":"accounts"}"#).contains("not an Airkeys"));
        assert!(e(r#"{"airkeys":2,"type":"accounts"}"#).contains("version 2"));
        assert!(e(r#"{"airkeys":"1","type":"accounts"}"#).contains("not an Airkeys"));
        assert!(e(r#"{"airkeys":1,"type":"hello"}"#).contains("not an Airkeys message type"));
        assert!(e(r#"{"airkeys":1,"type":"accounts","accounts":[]}"#).contains("1 to 200"));
        let ok =
            r#"{"airkeys":1,"type":"accounts","accounts":[{"network":"evm","index":0,"address":"0x00"}]}"#;
        assert!(Message::parse(ok.as_bytes()).is_ok());
        let extra = ok.replace("}]}", "}],\"x\":1}");
        assert!(Message::parse(extra.as_bytes()).is_err());
        let extra = ok.replace("\"0x00\"}", "\"0x00\",\"path\":\"m\"}");
        assert!(Message::parse(extra.as_bytes()).is_err());
    }

    #[test]
    fn round_trips() {
        let json = r#"{"airkeys":1,"type":"sign","id":"a-1","network":"bitcoin","from":{"index":0,"address":"bc1q"},"inputs":[{"txid":"ab","vout":1,"amount":"5","prevTx":"00"}],"outputs":[{"to":{"index":1},"amount":"4"}]}"#;
        let m = Message::parse(json.as_bytes()).unwrap();
        assert_eq!(m.to_json(), json);
        let Message::Sign(r) = &m else { panic!() };
        assert_eq!(r.body.network(), Network::Bitcoin);
        let signed = Message::Signed(Signed {
            id: "x".into(),
            network: Network::Evm,
            txs: vec![SignedTx { hash: "0x1".into(), raw: "0x2".into() }],
            accounts: vec![],
        });
        assert_eq!(
            signed.to_json(),
            r#"{"airkeys":1,"type":"signed","id":"x","network":"evm","txs":[{"hash":"0x1","raw":"0x2"}]}"#
        );
        assert_eq!(Message::parse(signed.to_json().as_bytes()).unwrap(), signed);
    }

    #[test]
    fn ids() {
        assert!(valid_id("c0ffee-01_A"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id(&"a".repeat(65)));
    }
}
