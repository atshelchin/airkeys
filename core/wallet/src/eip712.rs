//! EIP-712 typed structured data as `eth_signTypedData_v4` writes it, read strictly
//! (PROTOCOL §10.3): every type resolved, every value checked against its type, and the digest
//! `keccak256(0x1901 ‖ domainSeparator ‖ hashStruct(message))` computed here, never taken from
//! the request.
//!
//! What the phone accepts is narrower than what some wallets accept, never wider: a value is
//! read one way, or the whole request is refused. Nothing is repaired.

use crate::evm::{self, Address};
use crate::hash::keccak256;
use crate::{Error, Result, shown};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use std::collections::HashSet;
use std::fmt;

/// The most types `types` may hold, `EIP712Domain` included.
pub const MAX_TYPES: usize = 64;
/// The most members a struct may have.
pub const MAX_MEMBERS: usize = 128;
/// The deepest the primary type may nest: each struct and each array dimension counts one.
pub const MAX_DEPTH: usize = 16;
/// The longest name of a type or a member.
pub const MAX_NAME: usize = 64;
/// The largest integer a JSON number may hold here: 2⁵³ − 1, the largest every JSON reader
/// holds exactly.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// The domain's type name.
pub const DOMAIN: &str = "EIP712Domain";
/// The members `EIP712Domain` may have, in the order it must list them (EIP-712).
const DOMAIN_MEMBERS: [(&str, &str); 5] = [
    ("name", "string"),
    ("version", "string"),
    ("chainId", "uint256"),
    ("verifyingContract", "address"),
    ("salt", "bytes32"),
];

/// A Safe's transaction type (Safe 1.0.0 and later), exactly as `encodeType` writes it.
pub const SAFE_TX_TYPE: &str = "SafeTx(address to,uint256 value,bytes data,uint8 operation,uint256 safeTxGas,uint256 baseGas,uint256 gasPrice,address gasToken,address refundReceiver,uint256 nonce)";
/// A Safe's domain (Safe 1.3.0 and later): the chain and the Safe.
pub const SAFE_DOMAIN_TYPE: &str = "EIP712Domain(uint256 chainId,address verifyingContract)";

// ---------------------------------------------------------------- JSON, read strictly

/// A JSON value as written: objects keep their members in order, and an object with a member
/// twice is refused when it is read (serde_json's own `Value` keeps the last one silently).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(Num),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// A JSON number, as serde_json reads it: a non-negative or a negative integer within 64 bits,
/// or anything else (a fraction, an exponent, `-0`, a larger integer), kept as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Num {
    U(u64),
    I(i64),
    Other(String),
}

/// The text of the error when an object has a member twice: the member.
const TWICE: &str = "twice: ";

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Json, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Json;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> std::result::Result<Json, E> {
                Ok(Json::Null)
            }
            fn visit_bool<E>(self, b: bool) -> std::result::Result<Json, E> {
                Ok(Json::Bool(b))
            }
            fn visit_u64<E>(self, n: u64) -> std::result::Result<Json, E> {
                Ok(Json::Number(Num::U(n)))
            }
            fn visit_i64<E>(self, n: i64) -> std::result::Result<Json, E> {
                Ok(Json::Number(if n >= 0 { Num::U(n as u64) } else { Num::I(n) }))
            }
            fn visit_f64<E>(self, n: f64) -> std::result::Result<Json, E> {
                Ok(Json::Number(Num::Other(n.to_string())))
            }
            fn visit_str<E>(self, s: &str) -> std::result::Result<Json, E> {
                Ok(Json::String(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> std::result::Result<Json, E> {
                Ok(Json::String(s))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Json, A::Error> {
                let mut items = Vec::new();
                while let Some(x) = seq.next_element()? {
                    items.push(x);
                }
                Ok(Json::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Json, A::Error> {
                let mut members: Vec<(String, Json)> = Vec::new();
                let mut seen = HashSet::new();
                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(de::Error::custom(format!("{TWICE}{key}")));
                    }
                    members.push((key, map.next_value()?));
                }
                Ok(Json::Object(members))
            }
        }
        d.deserialize_any(V)
    }
}

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Json::Null => s.serialize_unit(),
            Json::Bool(b) => s.serialize_bool(*b),
            Json::Number(Num::U(n)) => s.serialize_u64(*n),
            Json::Number(Num::I(n)) => s.serialize_i64(*n),
            // never part of a request the phone accepts; written as JSON reads it back
            Json::Number(Num::Other(t)) => s.serialize_f64(t.parse().unwrap_or(f64::NAN)),
            Json::String(t) => s.serialize_str(t),
            Json::Array(items) => {
                let mut seq = s.serialize_seq(Some(items.len()))?;
                for x in items {
                    seq.serialize_element(x)?;
                }
                seq.end()
            }
            Json::Object(members) => {
                let mut map = s.serialize_map(Some(members.len()))?;
                for (k, v) in members {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl Json {
    /// Reads JSON text, refusing an object that has a member twice, wherever it is.
    pub fn parse(bytes: &[u8]) -> Result<Json> {
        serde_json::from_slice(bytes).map_err(|e| {
            let text = e.to_string();
            let text = text.rsplit_once(" at line ").map_or(&text[..], |(t, _)| t);
            match text.strip_prefix(TWICE) {
                Some(key) => crate::err!(
                    "The message has the member “{}” twice in one object.",
                    "消息的同一个对象里有两个“{}”成员。",
                    shown(key)
                ),
                None => crate::err!("This is not an Airkeys message.", "这不是 Airkeys 消息。"),
            }
        })
    }

    /// The member `key` of an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// What kind of JSON value this is, in a few words.
    fn kind(&self) -> (&'static str, &'static str) {
        match self {
            Json::Null => ("null", "null"),
            Json::Bool(_) => ("a boolean", "布尔值"),
            Json::Number(_) => ("a number", "数字"),
            Json::String(_) => ("a string", "字符串"),
            Json::Array(_) => ("an array", "数组"),
            Json::Object(_) => ("an object", "对象"),
        }
    }
}

// ---------------------------------------------------------------- types

/// An atomic type, or a struct of `types` (by its place in [`TypedData::structs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Uint(u16),
    Int(u16),
    Bool,
    Address,
    String,
    Bytes,
    Fixed(u8),
    Struct(usize),
}

/// A member's type: a base and its array dimensions, innermost first (`T[2][]` is a dynamic
/// array of `T[2]`: dims `[Some(2), None]`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ty {
    base: Base,
    dims: Vec<Option<u32>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    name: String,
    ty: Ty,
    /// The type exactly as written: what `encodeType` writes.
    written: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Struct {
    name: String,
    members: Vec<Member>,
}

/// An atomic type's name: `uint8`…`uint256`, `int8`…`int256` (multiples of 8), `bool`,
/// `address`, `string`, `bytes`, `bytes1`…`bytes32`.
fn atomic(name: &str) -> Option<Base> {
    let size = |digits: &str, min: u16, max: u16, step: u16| -> Option<u16> {
        // no leading zero, no sign: written as Solidity writes it
        if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u16 = digits.parse().ok()?;
        (n >= min && n <= max && n.is_multiple_of(step)).then_some(n)
    };
    Some(match name {
        "bool" => Base::Bool,
        "address" => Base::Address,
        "string" => Base::String,
        "bytes" => Base::Bytes,
        _ if name.starts_with("uint") => Base::Uint(size(&name[4..], 8, 256, 8)?),
        _ if name.starts_with("int") => Base::Int(size(&name[3..], 8, 256, 8)?),
        _ => Base::Fixed(size(name.strip_prefix("bytes")?, 1, 32, 1)? as u8),
    })
}

/// Names a struct may not take: atomic types, and the names Solidity keeps for types EIP-712
/// does not have (`uint`, `int`, `byte`, `fixed…`, `ufixed…`, `function`).
fn reserved(name: &str) -> bool {
    // the prefix alone, or followed by a digit: what reads as a type with a size
    let sized = |p: &str| {
        name.strip_prefix(p)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    atomic(name).is_some()
        || name == "function"
        || ["uint", "int", "bytes", "byte", "fixed", "ufixed"].iter().any(|p| sized(p))
}

/// A Solidity identifier of 1 to 64 characters: a letter, `_` or `$`, then letters, digits, `_`
/// or `$`.
fn identifier(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=MAX_NAME).contains(&b.len())
        && (b[0].is_ascii_alphabetic() || b[0] == b'_' || b[0] == b'$')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'$')
}

// ---------------------------------------------------------------- errors

fn refuse(en: String, zh: String) -> Error {
    Error { en, zh }
}

/// "“message.to” is not valid: …"
fn bad(path: &str, en: &str, zh: &str) -> Error {
    refuse(format!("“{path}” is not valid: {en}."), format!("“{path}”无效：{zh}。"))
}

// ---------------------------------------------------------------- values

/// A value of the message or the domain, checked against its type and ready to encode: an
/// atomic value as its 32-byte word, `string` and `bytes` as their contents.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Val {
    Word([u8; 32]),
    Text(String),
    Bytes(Vec<u8>),
    List(Vec<Val>),
    Struct(Vec<Val>),
}

/// Hex digits of either case after `0x`, an even number of them; `None` for anything else.
fn hex_any(s: &str) -> Option<Vec<u8>> {
    let digits = s.strip_prefix("0x")?;
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    let d = |c: u8| (c as char).to_digit(16).map(|v| v as u8);
    digits.as_bytes().chunks(2).map(|p| Some(d(p[0])? << 4 | d(p[1])?)).collect()
}

/// The number of significant bits of a big-endian 256-bit value.
fn bit_len(v: &[u8; 32]) -> u32 {
    match v.iter().position(|&b| b != 0) {
        None => 0,
        Some(i) => (32 - i as u32) * 8 - v[i].leading_zeros(),
    }
}

/// `2^(bits − 1)` exactly: only the top bit of a `bits`-bit number set.
fn is_power(v: &[u8; 32], bits: u32) -> bool {
    bit_len(v) == bits && v.iter().map(|b| b.count_ones()).sum::<u32>() == 1
}

fn negate(v: &mut [u8; 32]) {
    let mut carry = 1u16;
    for b in v.iter_mut().rev() {
        let x = (!*b) as u16 + carry;
        *b = x as u8;
        carry = x >> 8;
    }
}

/// Decimal digits (no sign, no leading zero) as a 256-bit value; `None` past 2²⁵⁶ − 1.
fn decimal(digits: &str) -> Option<[u8; 32]> {
    let mut limbs = [0u64; 4];
    for d in digits.bytes().map(|b| (b - b'0') as u128) {
        let mut carry = d;
        for limb in limbs.iter_mut().rev() {
            let v = *limb as u128 * 10 + carry;
            *limb = v as u64;
            carry = v >> 64;
        }
        if carry != 0 {
            return None;
        }
    }
    let mut be = [0u8; 32];
    for (i, limb) in limbs.iter().enumerate() {
        be[i * 8..i * 8 + 8].copy_from_slice(&limb.to_be_bytes());
    }
    Some(be)
}

/// A 256-bit value in decimal digits.
pub fn to_decimal(v: &[u8; 32]) -> String {
    let mut n = *v;
    let mut digits = Vec::new();
    loop {
        let mut rem = 0u32;
        for b in n.iter_mut() {
            let x = (rem << 8) | *b as u32;
            *b = (x / 10) as u8;
            rem = x % 10;
        }
        digits.push(b'0' + rem as u8);
        if n.iter().all(|&b| b == 0) {
            break;
        }
    }
    digits.reverse();
    String::from_utf8(digits).expect("digits")
}

/// An integer of `uintN` or `intN` (PROTOCOL §10.3): a JSON integer up to 2⁵³ − 1 either way,
/// a decimal string (a `-` for `intN` only, no leading zero, no `-0`), or `0x` and 1 to 64 hex
/// digits (never negative). Its 32-byte word: big-endian, two's complement for a negative.
fn integer(j: &Json, signed: bool, bits: u16, path: &str) -> Result<[u8; 32]> {
    let ty = format!("{}{bits}", if signed { "int" } else { "uint" });
    let range = || bad(path, &format!("out of range for {ty}"), &format!("超出 {ty} 的范围"));
    let (negative, magnitude) = match j {
        Json::Number(Num::U(n)) if *n <= MAX_SAFE_INTEGER => (false, decimal(&n.to_string()).unwrap()),
        Json::Number(Num::I(n)) if n.unsigned_abs() <= MAX_SAFE_INTEGER => {
            (true, decimal(&n.unsigned_abs().to_string()).unwrap())
        }
        Json::Number(_) => {
            return Err(bad(
                path,
                &format!(
                    "a JSON number for {ty} is a whole number up to 2^53 − 1; write another as a string"
                ),
                &format!("{ty} 的 JSON 数字应为 2^53 − 1 以内的整数；其他的请写成字符串"),
            ));
        }
        Json::String(s) => {
            if let Some(h) = s.strip_prefix("0x") {
                if !(1..=64).contains(&h.len()) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(bad(
                        path,
                        &format!("{ty} in hex is 0x and 1 to 64 hex digits"),
                        &format!("十六进制的 {ty} 应为 0x 加 1 到 64 位十六进制数字"),
                    ));
                }
                let mut padded = [b'0'; 64];
                padded[64 - h.len()..].copy_from_slice(h.as_bytes());
                let bytes = hex_any(&format!("0x{}", std::str::from_utf8(&padded).unwrap())).unwrap();
                (false, bytes.try_into().unwrap())
            } else {
                let (negative, digits) = match s.strip_prefix('-') {
                    Some(d) => (true, d),
                    None => (false, &s[..]),
                };
                let canonical = !digits.is_empty()
                    && digits.len() <= 78
                    && digits.bytes().all(|b| b.is_ascii_digit())
                    && (digits == "0" || !digits.starts_with('0'))
                    && !(negative && digits == "0");
                if !canonical {
                    return Err(bad(
                        path,
                        &format!(
                            "{ty} is written in decimal digits with no leading zero (a minus sign for an int, never -0), or as 0x and hex digits"
                        ),
                        &format!(
                            "{ty} 应写成不带前导零的十进制数字（int 可带负号，但不能是 -0），或 0x 加十六进制数字"
                        ),
                    ));
                }
                match decimal(digits) {
                    Some(m) => (negative, m),
                    None => return Err(range()),
                }
            }
        }
        other => {
            let (en, zh) = other.kind();
            return Err(bad(path, &format!("{en}, not {ty}"), &format!("是{zh}，不是 {ty}")));
        }
    };
    let bits = bits as u32;
    let fits = match (signed, negative) {
        (false, true) => false,
        (false, false) => bit_len(&magnitude) <= bits,
        (true, false) => bit_len(&magnitude) < bits,
        (true, true) => bit_len(&magnitude) < bits || is_power(&magnitude, bits),
    };
    if !fits {
        return Err(range());
    }
    let mut word = magnitude;
    if negative {
        negate(&mut word);
    }
    Ok(word)
}

// ---------------------------------------------------------------- typed data

/// Typed data that passed every check, its digest computed. Read-only: what is signed cannot
/// change after it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedData {
    /// The typed data as it arrived, members in their order.
    json: Json,
    structs: Vec<Struct>,
    domain_type: usize,
    primary: usize,
    domain: Vec<Val>,
    message: Vec<Val>,
    domain_separator: [u8; 32],
    message_hash: [u8; 32],
    digest: [u8; 32],
}

/// The fields of a Safe transaction (`SafeTx`), as the typed data states them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SafeTx {
    pub to: Address,
    /// Wei of the native coin, as a 256-bit big-endian word.
    pub value: [u8; 32],
    pub data: Vec<u8>,
    /// 0: call, 1: delegatecall; the Safe refuses any other.
    pub operation: u8,
    pub safe_tx_gas: [u8; 32],
    pub base_gas: [u8; 32],
    pub gas_price: [u8; 32],
    pub gas_token: Address,
    pub refund_receiver: Address,
    pub nonce: [u8; 32],
}

fn object<'a>(j: &'a Json, path: &str) -> Result<&'a [(String, Json)]> {
    match j {
        Json::Object(m) => Ok(m),
        other => {
            let (en, zh) = other.kind();
            Err(bad(path, &format!("{en}, not an object"), &format!("是{zh}，不是对象")))
        }
    }
}

fn string<'a>(j: &'a Json, path: &str) -> Result<&'a str> {
    match j {
        Json::String(s) => Ok(s),
        other => {
            let (en, zh) = other.kind();
            Err(bad(path, &format!("{en}, not a string"), &format!("是{zh}，不是字符串")))
        }
    }
}

/// Exactly the members `names`, each once: none missing, none other.
fn exactly<'a>(members: &'a [(String, Json)], names: &[&str], path: &str) -> Result<Vec<&'a Json>> {
    if let Some((k, _)) = members.iter().find(|(k, _)| !names.contains(&k.as_str())) {
        return Err(refuse(
            format!("“{path}” has a member “{}” that its type does not have.", shown(k)),
            format!("“{path}”里有它的类型所没有的成员“{}”。", shown(k)),
        ));
    }
    names
        .iter()
        .map(|n| {
            members.iter().find(|(k, _)| k == n).map(|(_, v)| v).ok_or_else(|| {
                refuse(format!("“{path}” has no member “{n}”."), format!("“{path}”里没有成员“{n}”。"))
            })
        })
        .collect()
}

impl TypedData {
    /// Reads `typedData` (PROTOCOL §10.3) and computes its digest.
    pub fn parse(j: &Json) -> Result<TypedData> {
        let path = "typedData";
        let top = exactly(object(j, path)?, &["types", "primaryType", "domain", "message"], path)?;
        let (types, primary, domain, message) = (top[0], top[1], top[2], top[3]);
        let structs = Self::types(types)?;
        let find = |name: &str| structs.iter().position(|s| s.name == name);
        let Some(domain_type) = find(DOMAIN) else {
            return Err(refuse(
                "“typedData.types” has no “EIP712Domain”: it is part of the typed data.".into(),
                "“typedData.types”里没有“EIP712Domain”：它是类型化数据的一部分。".into(),
            ));
        };
        let primary_name = string(primary, "typedData.primaryType")?;
        let primary = match find(primary_name) {
            Some(i) if i != domain_type => i,
            Some(_) => {
                return Err(refuse(
                    "The primary type is “EIP712Domain”: Airkeys signs a message under a domain, not a domain alone.".into(),
                    "主类型是“EIP712Domain”：Airkeys 只签某个域之下的消息，不单独签域。".into(),
                ));
            }
            None => {
                return Err(refuse(
                    format!("The primary type “{}” is not in “typedData.types”.", shown(primary_name)),
                    format!("主类型“{}”不在“typedData.types”里。", shown(primary_name)),
                ));
            }
        };
        let mut t = TypedData {
            json: j.clone(),
            structs,
            domain_type,
            primary,
            domain: Vec::new(),
            message: Vec::new(),
            domain_separator: [0; 32],
            message_hash: [0; 32],
            digest: [0; 32],
        };
        t.check_graph()?;
        t.domain = t.struct_value(domain_type, domain, "typedData.domain")?;
        t.message = t.struct_value(primary, message, "typedData.message")?;
        let hashes: Vec<[u8; 32]> =
            (0..t.structs.len()).map(|s| keccak256(t.encode_type(s).as_bytes())).collect();
        t.domain_separator = t.hash_struct(domain_type, &t.domain, &hashes);
        t.message_hash = t.hash_struct(primary, &t.message, &hashes);
        t.digest = keccak256(&[&[0x19, 0x01][..], &t.domain_separator, &t.message_hash].concat());
        Ok(t)
    }

    /// `types`: each struct's name and members, every member's type resolved.
    fn types(j: &Json) -> Result<Vec<Struct>> {
        let path = "typedData.types";
        let entries = object(j, path)?;
        if entries.len() > MAX_TYPES {
            return Err(refuse(
                format!("“{path}” has more than {MAX_TYPES} types."),
                format!("“{path}”里的类型超过 {MAX_TYPES} 个。"),
            ));
        }
        for (name, _) in entries {
            if !identifier(name) || reserved(name) {
                return Err(refuse(
                    format!(
                        "“{}” cannot name a type: use 1 to 64 letters, digits, _ or $, not an atomic type's name.",
                        shown(name)
                    ),
                    format!(
                        "“{}”不能用作类型名：请用 1 到 64 个字母、数字、_ 或 $，且不能是基本类型的名字。",
                        shown(name)
                    ),
                ));
            }
        }
        let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
        let mut structs = Vec::new();
        for (name, members) in entries {
            let path = format!("{path}.{name}");
            let Json::Array(list) = members else {
                return Err(bad(&path, "not a list of members", "不是成员列表"));
            };
            if list.len() > MAX_MEMBERS {
                return Err(refuse(
                    format!("“{path}” has more than {MAX_MEMBERS} members."),
                    format!("“{path}”的成员超过 {MAX_MEMBERS} 个。"),
                ));
            }
            let mut out: Vec<Member> = Vec::new();
            for (i, m) in list.iter().enumerate() {
                let path = format!("{path}[{i}]");
                let fields = exactly(object(m, &path)?, &["name", "type"], &path)?;
                let member = string(fields[0], &format!("{path}.name"))?;
                let written = string(fields[1], &format!("{path}.type"))?;
                if !identifier(member) {
                    return Err(refuse(
                        format!(
                            "“{}” in “{path}” cannot name a member: use 1 to 64 letters, digits, _ or $.",
                            shown(member)
                        ),
                        format!(
                            "“{path}”里的“{}”不能用作成员名：请用 1 到 64 个字母、数字、_ 或 $。",
                            shown(member)
                        ),
                    ));
                }
                if out.iter().any(|x| x.name == member) {
                    return Err(refuse(
                        format!("“{name}” has the member “{member}” twice."),
                        format!("“{name}”里有两个成员“{member}”。"),
                    ));
                }
                let ty = Self::member_type(written, &names, &path)?;
                out.push(Member { name: member.to_string(), ty, written: written.to_string() });
            }
            structs.push(Struct { name: name.clone(), members: out });
        }
        Ok(structs)
    }

    /// A member's type as written: an atomic type or another struct of `types`, then any array
    /// dimensions, `[]` or `[k]` with k from 1, no space anywhere.
    fn member_type(written: &str, names: &[&str], path: &str) -> Result<Ty> {
        let unresolved = || {
            refuse(
                format!(
                    "The type “{}” of “{path}” does not resolve: it is neither an EIP-712 atomic type nor a type of “typedData.types”.",
                    shown(written)
                ),
                format!(
                    "“{path}”的类型“{}”无法解析：它既不是 EIP-712 的基本类型，也不是“typedData.types”里的类型。",
                    shown(written)
                ),
            )
        };
        let end = written.find('[').unwrap_or(written.len());
        let (base, mut rest) = written.split_at(end);
        let base = match atomic(base) {
            Some(b) => b,
            None if base != DOMAIN => match names.iter().position(|n| *n == base) {
                Some(i) => Base::Struct(i),
                None => return Err(unresolved()),
            },
            None => {
                return Err(refuse(
                    format!("“{path}” has the type “EIP712Domain”: the domain may not be part of a message."),
                    format!("“{path}”的类型是“EIP712Domain”：域不能成为消息的一部分。"),
                ));
            }
        };
        let mut dims = Vec::new();
        while !rest.is_empty() {
            let Some(close) = rest.find(']').filter(|_| rest.starts_with('[')) else {
                return Err(unresolved());
            };
            let inner = &rest[1..close];
            dims.push(if inner.is_empty() {
                None
            } else if inner.starts_with('0') || !inner.bytes().all(|b| b.is_ascii_digit()) {
                return Err(unresolved());
            } else {
                Some(inner.parse::<u32>().map_err(|_| unresolved())?)
            });
            rest = &rest[close + 1..];
        }
        Ok(Ty { base, dims })
    }

    /// The domain's type lists EIP-712's members in its order; no struct contains itself; every
    /// type is part of the message; the message nests at most [`MAX_DEPTH`] deep.
    fn check_graph(&self) -> Result<()> {
        let domain = &self.structs[self.domain_type];
        let mut next = 0;
        for m in &domain.members {
            match DOMAIN_MEMBERS[next..].iter().position(|(n, _)| *n == m.name) {
                Some(k) if DOMAIN_MEMBERS[next + k].1 == m.written => next += k + 1,
                _ => {
                    return Err(refuse(
                        "“EIP712Domain” may list only name (string), version (string), chainId (uint256), verifyingContract (address) and salt (bytes32), each at most once and in that order.".into(),
                        "“EIP712Domain”只能列出 name (string)、version (string)、chainId (uint256)、verifyingContract (address) 和 salt (bytes32)，每个最多一次，并按此顺序。".into(),
                    ));
                }
            }
        }
        // depth first from the primary type: a struct met again on its own path is a cycle
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            New,
            Open,
            Done(usize),
        }
        fn visit(t: &TypedData, s: usize, marks: &mut [Mark]) -> Result<usize> {
            match marks[s] {
                Mark::Done(d) => return Ok(d),
                Mark::Open => {
                    let name = &t.structs[s].name;
                    return Err(refuse(
                        format!("The type “{name}” contains itself. Airkeys reads no recursive type."),
                        format!("类型“{name}”包含了它自己。Airkeys 不读取递归类型。"),
                    ));
                }
                Mark::New => {}
            }
            marks[s] = Mark::Open;
            let mut deepest = 0;
            for m in &t.structs[s].members {
                let inner = match m.ty.base {
                    Base::Struct(i) => visit(t, i, marks)?,
                    _ => 0,
                };
                deepest = deepest.max(inner + m.ty.dims.len());
            }
            marks[s] = Mark::Done(deepest + 1);
            Ok(deepest + 1)
        }
        let mut marks = vec![Mark::New; self.structs.len()];
        let depth = visit(self, self.primary, &mut marks)?;
        if depth > MAX_DEPTH {
            return Err(refuse(
                format!(
                    "The message nests {depth} deep; Airkeys reads at most {MAX_DEPTH} (each struct and each array counts one)."
                ),
                format!(
                    "消息嵌套了 {depth} 层；Airkeys 最多读取 {MAX_DEPTH} 层（每个结构体和每层数组各算一层）。"
                ),
            ));
        }
        if let Some(unused) =
            (0..self.structs.len()).find(|&s| s != self.domain_type && marks[s] == Mark::New)
        {
            let name = &self.structs[unused].name;
            return Err(refuse(
                format!(
                    "The type “{name}” is not part of the message. Every type in “typedData.types” must be used."
                ),
                format!("类型“{name}”不是消息的一部分。“typedData.types”里的每个类型都必须用到。"),
            ));
        }
        Ok(())
    }

    fn struct_value(&self, s: usize, j: &Json, path: &str) -> Result<Vec<Val>> {
        let st = &self.structs[s];
        let names: Vec<&str> = st.members.iter().map(|m| m.name.as_str()).collect();
        let given = exactly(object(j, path)?, &names, path)?;
        st.members
            .iter()
            .zip(given)
            .map(|(m, v)| self.value(&m.ty, m.ty.dims.len(), v, &format!("{path}.{}", m.name)))
            .collect()
    }

    /// The value of `ty` with only its first `dims` dimensions.
    fn value(&self, ty: &Ty, dims: usize, j: &Json, path: &str) -> Result<Val> {
        if dims > 0 {
            let Json::Array(items) = j else {
                let (en, zh) = j.kind();
                return Err(bad(path, &format!("{en}, not an array"), &format!("是{zh}，不是数组")));
            };
            if let Some(k) = ty.dims[dims - 1]
                && items.len() != k as usize
            {
                return Err(bad(
                    path,
                    &format!("{} elements, not {k}", items.len()),
                    &format!("有 {} 个元素，而不是 {k} 个", items.len()),
                ));
            }
            return items
                .iter()
                .enumerate()
                .map(|(i, x)| self.value(ty, dims - 1, x, &format!("{path}[{i}]")))
                .collect::<Result<_>>()
                .map(Val::List);
        }
        let mut word = [0u8; 32];
        Ok(match ty.base {
            Base::Struct(s) => Val::Struct(self.struct_value(s, j, path)?),
            Base::Uint(bits) => Val::Word(integer(j, false, bits, path)?),
            Base::Int(bits) => Val::Word(integer(j, true, bits, path)?),
            Base::Bool => match j {
                Json::Bool(b) => {
                    word[31] = *b as u8;
                    Val::Word(word)
                }
                other => {
                    let (en, zh) = other.kind();
                    return Err(bad(
                        path,
                        &format!("{en}, not true or false"),
                        &format!("是{zh}，不是 true 或 false"),
                    ));
                }
            },
            Base::String => Val::Text(string(j, path)?.to_string()),
            Base::Address => {
                let s = string(j, path)?;
                let a = evm::parse_address(s)
                    .map_err(|e| refuse(format!("“{path}”: {}", e.en), format!("“{path}”：{}", e.zh)))?;
                // lower case, or checksummed: an address in capitals carries no checksum, and
                // viem refuses it
                if s != s.to_ascii_lowercase() && s != evm::checksum(&a) {
                    return Err(bad(
                        path,
                        "an address is written in lower case or with its EIP-55 checksum",
                        "地址应写成小写，或带 EIP-55 校验和",
                    ));
                }
                word[12..].copy_from_slice(&a);
                Val::Word(word)
            }
            Base::Bytes => match hex_any(string(j, path)?) {
                Some(b) => Val::Bytes(b),
                None => {
                    return Err(bad(
                        path,
                        "not 0x and an even number of hex digits",
                        "不是 0x 加偶数位十六进制数字",
                    ));
                }
            },
            Base::Fixed(n) => match hex_any(string(j, path)?).filter(|b| b.len() == n as usize) {
                Some(b) => {
                    word[..b.len()].copy_from_slice(&b);
                    Val::Word(word)
                }
                None => {
                    return Err(bad(
                        path,
                        &format!("not 0x and {} hex digits (bytes{n})", 2 * n as usize),
                        &format!("不是 0x 加 {} 位十六进制数字（bytes{n}）", 2 * n as usize),
                    ));
                }
            },
        })
    }

    /// `encodeType`: the struct, then every struct it references, each once, sorted by name.
    fn encode_type(&self, s: usize) -> String {
        let mut found = vec![false; self.structs.len()];
        let mut pending = vec![s];
        while let Some(x) = pending.pop() {
            for m in &self.structs[x].members {
                if let Base::Struct(i) = m.ty.base
                    && i != s
                    && !found[i]
                {
                    found[i] = true;
                    pending.push(i);
                }
            }
        }
        let mut deps: Vec<usize> = (0..self.structs.len()).filter(|&i| found[i]).collect();
        deps.sort_by(|a, b| self.structs[*a].name.as_bytes().cmp(self.structs[*b].name.as_bytes()));
        std::iter::once(s)
            .chain(deps)
            .map(|i| {
                let st = &self.structs[i];
                let members: Vec<String> =
                    st.members.iter().map(|m| format!("{} {}", m.written, m.name)).collect();
                format!("{}({})", st.name, members.join(","))
            })
            .collect()
    }

    /// `hashStruct`: keccak256(typeHash ‖ encodeData of each member).
    fn hash_struct(&self, s: usize, vals: &[Val], type_hashes: &[[u8; 32]]) -> [u8; 32] {
        let mut out = type_hashes[s].to_vec();
        for (m, v) in self.structs[s].members.iter().zip(vals) {
            out.extend_from_slice(&self.encode_value(&m.ty, v, type_hashes));
        }
        keccak256(&out)
    }

    /// `encodeData` of one value: a word as it is; `string` and `bytes` hashed; an array, the
    /// hash of its elements' encodings; a struct, its `hashStruct`.
    fn encode_value(&self, ty: &Ty, v: &Val, type_hashes: &[[u8; 32]]) -> [u8; 32] {
        match v {
            Val::Word(w) => *w,
            Val::Text(t) => keccak256(t.as_bytes()),
            Val::Bytes(b) => keccak256(b),
            Val::List(items) => {
                let mut out = Vec::with_capacity(items.len() * 32);
                for x in items {
                    out.extend_from_slice(&self.encode_value(ty, x, type_hashes));
                }
                keccak256(&out)
            }
            Val::Struct(vals) => {
                let Base::Struct(s) = ty.base else { unreachable!("a struct value has a struct type") };
                self.hash_struct(s, vals, type_hashes)
            }
        }
    }

    // ------------------------------------------------------------ what it says

    /// The digest the phone signs: `keccak256(0x1901 ‖ domainSeparator ‖ hashStruct(message))`.
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// `hashStruct` of the domain.
    pub fn domain_separator(&self) -> [u8; 32] {
        self.domain_separator
    }

    /// `hashStruct` of the message.
    pub fn message_hash(&self) -> [u8; 32] {
        self.message_hash
    }

    /// The typed data as it arrived.
    pub fn json(&self) -> &Json {
        &self.json
    }

    /// `primaryType`.
    pub fn primary_type(&self) -> &str {
        &self.structs[self.primary].name
    }

    /// `encodeType` of the primary type: the type exactly as it is signed.
    pub fn primary_encoding(&self) -> String {
        self.encode_type(self.primary)
    }

    /// `encodeType` of the domain.
    pub fn domain_encoding(&self) -> String {
        self.encode_type(self.domain_type)
    }

    fn domain_member(&self, name: &str) -> Option<&Val> {
        let st = &self.structs[self.domain_type];
        st.members.iter().position(|m| m.name == name).map(|i| &self.domain[i])
    }

    /// The domain's `name`.
    pub fn domain_name(&self) -> Option<&str> {
        match self.domain_member("name")? {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The domain's `version`.
    pub fn domain_version(&self) -> Option<&str> {
        match self.domain_member("version")? {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }

    /// The domain's `chainId`, as a 256-bit word.
    pub fn chain_id(&self) -> Option<[u8; 32]> {
        match self.domain_member("chainId")? {
            Val::Word(w) => Some(*w),
            _ => None,
        }
    }

    /// The domain's `verifyingContract`.
    pub fn verifying_contract(&self) -> Option<Address> {
        match self.domain_member("verifyingContract")? {
            Val::Word(w) => Some(w[12..].try_into().unwrap()),
            _ => None,
        }
    }

    /// The domain's `salt`.
    pub fn salt(&self) -> Option<[u8; 32]> {
        match self.domain_member("salt")? {
            Val::Word(w) => Some(*w),
            _ => None,
        }
    }

    /// The fields of a Safe transaction, when this is exactly one: the primary type is
    /// [`SAFE_TX_TYPE`] (its whole type, not only its name) under the domain [`SAFE_DOMAIN_TYPE`].
    pub fn safe_tx(&self) -> Option<SafeTx> {
        if self.encode_type(self.primary) != SAFE_TX_TYPE
            || self.encode_type(self.domain_type) != SAFE_DOMAIN_TYPE
        {
            return None;
        }
        let word = |i: usize| match &self.message[i] {
            Val::Word(w) => *w,
            _ => unreachable!("SafeTx member {i} is a word"),
        };
        let address = |i: usize| -> Address { word(i)[12..].try_into().unwrap() };
        let Val::Bytes(data) = &self.message[2] else { unreachable!("SafeTx.data is bytes") };
        Some(SafeTx {
            to: address(0),
            value: word(1),
            data: data.clone(),
            operation: word(3)[31],
            safe_tx_gas: word(4),
            base_gas: word(5),
            gas_price: word(6),
            gas_token: address(7),
            refund_receiver: address(8),
            nonce: word(9),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::hex;

    fn typed(json: &str) -> Result<TypedData> {
        TypedData::parse(&Json::parse(json.as_bytes())?)
    }

    const MAIL: &str = r#"{"types":{"EIP712Domain":[{"name":"name","type":"string"},{"name":"version","type":"string"},{"name":"chainId","type":"uint256"},{"name":"verifyingContract","type":"address"}],"Person":[{"name":"name","type":"string"},{"name":"wallet","type":"address"}],"Mail":[{"name":"from","type":"Person"},{"name":"to","type":"Person"},{"name":"contents","type":"string"}]},"primaryType":"Mail","domain":{"name":"Ether Mail","version":"1","chainId":1,"verifyingContract":"0xCcCCccccCCCCcCCCCCCcCcCccCcCCCcCcccccccC"},"message":{"from":{"name":"Cow","wallet":"0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD826"},"to":{"name":"Bob","wallet":"0xbBbBBBBbbBBBbbbBbbBbbbbBBbBbbbbBbBbbBBbB"},"contents":"Hello, Bob!"}}"#;

    /// EIP-712's own example, every intermediate value as the EIP's reference implementation
    /// prints it.
    #[test]
    fn the_eip712_mail_example() {
        let t = typed(MAIL).unwrap();
        assert_eq!(
            t.primary_encoding(),
            "Mail(Person from,Person to,string contents)Person(string name,address wallet)"
        );
        assert_eq!(
            hex(&t.domain_separator()),
            "f2cee375fa42b42143804025fc449deafd50cc031ca257e0b194a650a912090f"
        );
        assert_eq!(
            hex(&t.message_hash()),
            "c52c0ee5d84264471806290a3f2c4cecfc5490626bf912d01f240d7a274b371e"
        );
        assert_eq!(hex(&t.digest()), "be609aee343fb3c4b28e1df9e632fca64fcfaede20f02e86244efddf30957bd2");
        assert_eq!(t.domain_name(), Some("Ether Mail"));
        assert_eq!(t.safe_tx(), None);
    }

    #[test]
    fn integers() {
        let ok = |j: &str, signed, bits| {
            integer(&Json::parse(j.as_bytes()).unwrap(), signed, bits, "x").map(|w| hex(&w))
        };
        let max = "115792089237316195423570985008687907853269984665640564039457584007913129639935";
        assert_eq!(ok(&format!("\"{max}\""), false, 256).unwrap(), "f".repeat(64));
        assert_eq!(ok(&format!("\"0x{}\"", "F".repeat(64)), false, 256).unwrap(), "f".repeat(64));
        assert_eq!(ok("\"-1\"", true, 256).unwrap(), "f".repeat(64));
        assert_eq!(ok("\"-128\"", true, 8).unwrap(), format!("{}80", "f".repeat(62)));
        assert_eq!(ok("-128", true, 8).unwrap(), format!("{}80", "f".repeat(62)));
        assert_eq!(ok("\"0x0001\"", false, 8).unwrap(), format!("{}01", "0".repeat(62)));
        assert_eq!(ok("9007199254740991", false, 64).unwrap(), format!("{}1fffffffffffff", "0".repeat(50)));
        for (j, signed, bits) in [
            ("\"256\"", false, 8),
            ("\"-129\"", true, 8),
            ("\"128\"", true, 8),
            ("\"-1\"", false, 256),
            (
                &format!(
                    "\"{}\"",
                    "115792089237316195423570985008687907853269984665640564039457584007913129639936"
                ),
                false,
                256,
            ),
            ("\"01\"", false, 8),
            ("\"+1\"", false, 8),
            ("\"-0\"", true, 8),
            ("\"1.0\"", false, 8),
            ("\"1e3\"", false, 16),
            ("\" 1\"", false, 8),
            ("\"0x\"", false, 8),
            (&format!("\"0x{}\"", "0".repeat(65)), false, 256),
            ("\"-0x1\"", true, 8),
            ("\"0X1\"", false, 8),
            ("1.5", false, 8),
            ("1.0", false, 8),
            ("1e3", false, 16),
            ("-0", true, 8),
            ("9007199254740992", false, 64),
            ("-9007199254740992", true, 64),
            ("true", false, 8),
            ("null", false, 8),
        ] {
            assert!(ok(j, signed, bits).is_err(), "{j} as {signed} {bits}");
        }
        assert_eq!(to_decimal(&[0xff; 32]), max);
        assert_eq!(to_decimal(&[0; 32]), "0");
    }

    #[test]
    fn type_names() {
        for ok in
            ["uint8", "uint256", "int8", "int256", "bytes1", "bytes32", "bool", "address", "string", "bytes"]
        {
            assert!(atomic(ok).is_some(), "{ok}");
        }
        for no in [
            "uint", "int", "uint7", "uint264", "uint0", "uint08", "bytes0", "bytes33", "byte", "Uint8",
            "uint256 ",
        ] {
            assert!(atomic(no).is_none(), "{no}");
        }
        for name in ["uint", "uint9", "int7", "bytes0", "fixed", "ufixed128x18", "function", "address"] {
            assert!(reserved(name), "{name}");
        }
        for name in ["Mail", "integer", "bytesData", "fixedPoint", "_x", "$y", "SafeTx"] {
            assert!(!reserved(name) && identifier(name), "{name}");
        }
    }

    #[test]
    fn a_member_twice_is_refused_anywhere() {
        assert!(Json::parse(br#"{"a":1,"b":{"c":1,"c":2}}"#).unwrap_err().en.contains("“c” twice"));
        assert!(Json::parse(br#"{"a":1,"a":1}"#).is_err());
        assert!(Json::parse(br#"{"a":"\ud800"}"#).is_err(), "a lone surrogate");
        let j = Json::parse(br#"{"z":1,"a":[true,null,-5,"x"]}"#).unwrap();
        assert_eq!(serde_json::to_string(&j).unwrap(), r#"{"z":1,"a":[true,null,-5,"x"]}"#, "order kept");
    }

    #[test]
    fn shape_refusals() {
        let refused = |from: &str, to: &str| {
            let json = MAIL.replacen(from, to, 1);
            assert_ne!(json, MAIL, "{from}");
            typed(&json).unwrap_err()
        };
        let e = refused(r#""type":"Person"},{"name":"to""#, r#""type":"Persn"},{"name":"to""#);
        assert!(e.en.contains("does not resolve"), "{e}");
        assert!(refused(r#""Hello, Bob!"}"#, r#""Hello, Bob!","cc":"x"}"#).en.contains("“cc”"));
        assert!(refused(r#","contents":"Hello, Bob!""#, "").en.contains("no member “contents”"));
        assert!(
            refused(r#""primaryType":"Mail""#, r#""primaryType":"EIP712Domain""#).en.contains("domain alone")
        );
        assert!(
            refused(r#""primaryType":"Mail""#, r#""primaryType":"Person""#)
                .en
                .contains("not part of the message")
        );
        assert!(
            refused(r#"{"name":"version","type":"string"},"#, r#""#).en.contains("version"),
            "domain value without its type"
        );
        assert!(refused(r#""chainId":1"#, r#""chainId":"1","salt":"0x00""#).en.contains("“salt”"));
        assert!(
            refused(
                r#"{"name":"name","type":"string"},{"name":"version","type":"string"}"#,
                r#"{"name":"version","type":"string"},{"name":"name","type":"string"}"#
            )
            .en
            .contains("in that order")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"address[]""#)
                .en
                .contains("not an array")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"EIP712Domain""#)
                .en
                .contains("may not be part")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"Mail""#)
                .en
                .contains("contains itself")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"address[0]""#)
                .en
                .contains("does not resolve")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"address[ ]""#)
                .en
                .contains("does not resolve")
        );
        assert!(
            refused(r#""wallet","type":"address""#, r#""wallet","type":"uint""#)
                .en
                .contains("does not resolve")
        );
        assert!(refused(r#""Mail":[{"#, r#""uint8":[{"#).en.contains("cannot name a type"));
        assert!(
            refused(r#""message":{"#, r#""domainSeparator":"0x","message":{"#)
                .en
                .contains("“domainSeparator”")
        );
        assert!(
            refused(
                "0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD826",
                "0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD827"
            )
            .en
            .contains("message.from.wallet")
        );
        let deep = MAIL.replace(
            r#""wallet","type":"address""#,
            &format!(r#""wallet","type":"address{}""#, "[]".repeat(15)),
        );
        assert!(typed(&deep).unwrap_err().en.contains("17 deep"));
        // at the limit: 16
        let limit = MAIL
            .replace(
                r#""wallet","type":"address""#,
                &format!(r#""wallet","type":"address{}""#, "[]".repeat(14)),
            )
            .replace(
                r#""wallet":"0xCD2a3d9F938E13CD947Ec05AbC7FE734Df8DD826""#,
                &format!(r#""wallet":{}"#, "[".repeat(14) + &"]".repeat(14)),
            )
            .replace(r#""wallet":"0xbBbBBBBbbBBBbbbBbbBbbbbBBbBbbbbBbBbbBBbB""#, r#""wallet":[]"#);
        assert!(typed(&limit).is_ok(), "{:?}", typed(&limit).err());
        let e = refused("[", "{").en;
        assert!(e.contains("not an Airkeys message"), "{e}");
    }
}
