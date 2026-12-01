//! Passkeys computed from the recovery phrase (PROTOCOL §9): Airkeys as a security key for a
//! SignThis page, which plays the browser's part.
//!
//! ```text
//! seed ──SLIP-10 nist256p1──▶ m/65738275'/8075'/n'/a'/b'/c'/d' ──▶ a P-256 key
//! nickname (1–32 of a–z 0–9) ──▶ h = SHA-256 ──▶ a b c d: its first four 32-bit words, top bit cleared
//! credential id = n (2 bytes) ‖ h[0..16]          mark = h[0..4] in hex
//! ```
//!
//! The credential id holds the whole path, so a request that names one needs nothing typed.
//! Nothing is stored: not the nickname, not the key, not a list. The page builds and shows what
//! is signed (`clientDataJSON`); the phone receives only its hash. [`review`] checks a request
//! and says what the person must type; [`PasskeyReview::choose`] takes what they typed and gives
//! the only value that can be signed, an [`Approval`].

use crate::hash::{hex, sha256, unhex};
use crate::keys::{Node, hmac512, split};
use crate::protocol::{Method, PasskeyRequest, PasskeySigned};
use crate::{PURPOSE, Result, Wallet, bail, shown};
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::hazmat::PrehashSigner;
use p256::elliptic_curve::ff::{Field, PrimeField};

/// The second step of every passkey path: "PK" as ASCII decimal codes (80 75).
pub const PASSKEYS: u32 = 8075;
/// ES256, COSE algorithm −7: ECDSA on P-256 with SHA-256. The only algorithm of version 1.
pub const ES256: i64 = -7;
/// `n` of ES256: the COSE number without its sign, the third step of its path.
const ES256_N: u16 = 7;
/// A credential id: `n` (2 bytes) and the first 16 bytes of the nickname's hash.
pub const CREDENTIAL_ID_LEN: usize = 18;
/// The longest nickname, in characters (each one byte: `a`–`z`, `0`–`9`).
pub const MAX_NICKNAME: usize = 32;

const HARDENED: u32 = 0x8000_0000;

// ---------------------------------------------------------------- SLIP-10, curve nist256p1

/// A P-256 scalar below n, or `None`.
fn below_n(bytes: &[u8]) -> Option<p256::Scalar> {
    let bytes: [u8; 32] = bytes.try_into().ok()?;
    p256::Scalar::from_repr(bytes.into()).into()
}

/// A P-256 scalar in `1..n`, or `None`.
fn scalar(bytes: &[u8]) -> Option<p256::Scalar> {
    below_n(bytes).filter(|s| !bool::from(s.is_zero()))
}

/// The SLIP-10 master node: HMAC-SHA512("Nist256p1 seed", seed), again over its own output
/// while the key is 0 or not below n.
fn master(seed: &[u8]) -> Node {
    let mut i = hmac512(b"Nist256p1 seed", &[seed]);
    while scalar(&i[..32]).is_none() {
        i = hmac512(b"Nist256p1 seed", &[&i[..]]);
    }
    split(&i)
}

/// The hardened child `index'`. SLIP-10 retries, never skips: when IL is not below n or the key
/// would be 0, I = HMAC-SHA512(c, 01 ‖ IR ‖ index) and the step is taken again.
fn child(parent: &Node, index: u32) -> Node {
    let n = (index | HARDENED).to_be_bytes();
    let k = scalar(&parent.key).expect("a node's key is a valid scalar");
    let mut i = hmac512(&parent.chain, &[&[0], &parent.key, &n]);
    loop {
        if let Some(il) = below_n(&i[..32]) {
            let key = il + k;
            if !bool::from(key.is_zero()) {
                let mut node = split(&i);
                node.key = key.to_bytes().into();
                return node;
            }
        }
        i = hmac512(&parent.chain, &[&[1], &i[32..], &n]);
    }
}

/// The node `m/65738275'/8075'/7'` of a BIP-39 seed: every ES256 passkey is below it.
pub(crate) fn parent(seed: &[u8]) -> Node {
    let mut node = master(seed);
    for i in [PURPOSE, PASSKEYS, ES256_N as u32] {
        node = child(&node, i);
    }
    node
}

// ---------------------------------------------------------------- the passkey

/// What a nickname field does while the person types, and nothing more: `A`–`Z` (U+0041–U+005A)
/// become `a`–`z`. Every other character stays, so that [`nickname`] refuses it. Not a general
/// lower-casing, which would turn the Kelvin sign (U+212A) into `k`.
pub fn fold(typed: &str) -> String {
    typed.chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c }).collect()
}

/// Whether `text` is a nickname: 1 to 32 characters, each `a`–`z` or `0`–`9`.
pub fn is_nickname(text: &str) -> bool {
    (1..=MAX_NICKNAME).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// `text` as a nickname, or why it is not one. Nothing is normalised, trimmed or mapped: a key
/// comes only from text that is spelled one way on every keyboard and hides no character.
pub fn nickname(text: &str) -> Result<&str> {
    if text.is_empty() {
        bail!("Type the passkey's nickname.", "请输入通行密钥的昵称。");
    }
    if let Some(c) = text.chars().find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit())) {
        bail!(
            "“{}” cannot be in a nickname: use only letters a–z and digits 0–9.",
            "昵称里不能有“{}”：只能用字母 a–z 和数字 0–9。",
            shown(&c.to_string())
        );
    }
    if text.len() > MAX_NICKNAME {
        bail!(
            "A nickname has at most {MAX_NICKNAME} characters; this one has {}.",
            "昵称最多 {MAX_NICKNAME} 个字符，这个有 {} 个。",
            text.len()
        );
    }
    Ok(text)
}

/// What a `create` request's suggested name is to the nickname typed, once folded as a field
/// folds it (PROTOCOL §9.4). For the person's information only: the key comes from what they
/// type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    /// The typed nickname.
    Same,
    /// Another valid nickname, so another passkey.
    Differs(String),
    /// Not a nickname even folded: it cannot be used as typed.
    Unusable,
}

/// Which passkey: its algorithm and path, from a nickname or a credential id. Not a key: the
/// key is computed from the wallet only to sign ([`Approval::sign`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passkey {
    id: [u8; CREDENTIAL_ID_LEN],
}

impl Passkey {
    /// The ES256 passkey of a nickname; refused unless [`nickname`] takes it.
    pub fn of_nickname(text: &str) -> Result<Passkey> {
        let h = sha256(nickname(text)?.as_bytes());
        let mut id = [0; CREDENTIAL_ID_LEN];
        id[..2].copy_from_slice(&ES256_N.to_be_bytes());
        id[2..].copy_from_slice(&h[..16]);
        Ok(Passkey { id })
    }

    /// The passkey a credential id names, when it has the Airkeys form (18 bytes) and an
    /// algorithm this version implements.
    pub fn of_credential_id(id: &[u8]) -> Option<Passkey> {
        let id: [u8; CREDENTIAL_ID_LEN] = id.try_into().ok()?;
        (u16::from_be_bytes([id[0], id[1]]) == ES256_N).then_some(Passkey { id })
    }

    /// The credential id: `n` ‖ the first 16 bytes of the nickname's SHA-256.
    pub fn credential_id(&self) -> [u8; CREDENTIAL_ID_LEN] {
        self.id
    }

    /// The COSE algorithm: −7 (ES256).
    pub fn alg(&self) -> i64 {
        -i64::from(u16::from_be_bytes([self.id[0], self.id[1]]))
    }

    /// The mark: the first 8 hex digits of the nickname's hash, the same for the same nickname
    /// wherever it is used. The page shows it too.
    pub fn mark(&self) -> String {
        hex(&self.id[2..6])
    }

    /// The path's indexes, hardened: `65738275' 8075' n' a' b' c' d'`.
    pub fn indexes(&self) -> [u32; 7] {
        let w = |k: usize| u32::from_be_bytes(self.id[k..k + 4].try_into().unwrap()) & !HARDENED;
        let n = u32::from(u16::from_be_bytes([self.id[0], self.id[1]]));
        [PURPOSE, PASSKEYS, n, w(2), w(6), w(10), w(14)].map(|i| i | HARDENED)
    }

    /// The path as text: `m/65738275'/8075'/7'/…`.
    pub fn path(&self) -> String {
        let steps: Vec<String> = self.indexes().iter().map(|i| format!("{}'", i & !HARDENED)).collect();
        format!("m/{}", steps.join("/"))
    }

    /// The private key, from the wallet's passkey node.
    pub(crate) fn key(&self, wallet: &Wallet) -> SigningKey {
        let mut node = child(wallet.passkeys(), self.indexes()[3] & !HARDENED);
        for i in &self.indexes()[4..] {
            node = child(&node, i & !HARDENED);
        }
        SigningKey::from_bytes(&node.key.into()).expect("checked by SLIP-10 derivation")
    }
}

// ---------------------------------------------------------------- bytes

/// The uncompressed public point, `04 ‖ x ‖ y`.
fn point(key: &SigningKey) -> [u8; 65] {
    key.verifying_key().to_sec1_point(false).as_bytes().try_into().expect("65 bytes")
}

/// SubjectPublicKeyInfo of a P-256 key (RFC 5480): what WebAuthn's `getPublicKey()` returns.
pub fn spki(point: &[u8; 65]) -> Vec<u8> {
    const PREFIX: [u8; 26] = [
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86,
        0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    [&PREFIX[..], point].concat()
}

/// COSE_Key of an ES256 key (RFC 9053): `{1: 2, 3: -7, -1: 1, -2: x, -3: y}`, 77 bytes of CBOR.
pub fn cose_key(point: &[u8; 65]) -> Vec<u8> {
    let mut out = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
    out.extend_from_slice(&point[1..33]);
    out.extend_from_slice(&[0x22, 0x58, 0x20]);
    out.extend_from_slice(&point[33..]);
    out
}

/// Airkeys' AAGUID, `64f0777a-f0b6-4091-890c-dfa2058e27b6`: the same on every phone and for every
/// passkey. A name, not a proof: the attestation is self attestation (PROTOCOL §9.3).
pub const AAGUID: [u8; 16] =
    [0x64, 0xf0, 0x77, 0x7a, 0xf0, 0xb6, 0x40, 0x91, 0x89, 0x0c, 0xdf, 0xa2, 0x05, 0x8e, 0x27, 0xb6];

/// WebAuthn's flags (Level 3 §6.1): user present, user verified, backup eligible, backed up,
/// attested credential data.
const UP: u8 = 0x01;
const UV: u8 = 0x04;
const BE: u8 = 0x08;
const BS: u8 = 0x10;
const AT: u8 = 0x40;

/// `authenticatorData`: SHA-256(rpId) ‖ flags ‖ a zero counter. `get`: flags 1d (user present
/// and verified, backup eligible and backed up: the phrase gives the passkey on any phone, and
/// the phone keeps none of it). `create`: 5d, then the attested credential: Airkeys' AAGUID, the
/// id's length, the id and the COSE key.
pub fn authenticator_data(rp_id: &str, created: Option<(&[u8], &[u8])>) -> Vec<u8> {
    let flags = UP | UV | BE | BS;
    let mut out = sha256(rp_id.as_bytes()).to_vec();
    out.push(if created.is_some() { flags | AT } else { flags });
    out.extend_from_slice(&[0; 4]);
    if let Some((id, cose)) = created {
        out.extend_from_slice(&AAGUID);
        out.extend_from_slice(&(id.len() as u16).to_be_bytes());
        out.extend_from_slice(id);
        out.extend_from_slice(cose);
    }
    out
}

/// ECDSA over SHA-256 of `message`: the nonce from RFC 6979, then `s` replaced by `n − s` when it
/// is the larger, then DER.
pub fn sign_es256(key: &SigningKey, message: &[u8]) -> Vec<u8> {
    let sig: p256::ecdsa::Signature = key.sign_prehash(&sha256(message)).expect("a 32-byte digest");
    sig.normalize_s().to_der().as_bytes().to_vec()
}

// ---------------------------------------------------------------- the review

/// What the person does on the phone before it signs (PROTOCOL §9.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The request names one passkey: nothing to type, only to confirm.
    Confirm,
    /// `get` naming no passkey, or several: type the nickname.
    Nickname,
    /// `create`: type the nickname twice.
    NicknameTwice,
}

/// A `passkey` request that passed every check, as the person sees it before deciding. Its
/// fields are read-only: what is signed cannot change after the review.
#[derive(Clone, Debug)]
pub struct PasskeyReview {
    id: String,
    method: Method,
    rp_id: String,
    ask: Ask,
    /// `create`: the nickname the requester suggests.
    suggested: Option<String>,
    client_data_hash: [u8; 32],
    /// `get`: the passkeys named that this version can compute (empty: any passkey).
    named: Vec<Passkey>,
}

/// Whether `rp_id` reads as a site's domain: lowercase letters, digits and hyphens in labels of
/// 1 to 63, separated by dots, not an IP address. A browser holds an rpId to this form, and the
/// person must be able to read it (a name in another script arrives as `xn--…`).
fn domain(rp_id: &str) -> bool {
    let labels: Vec<&str> = rp_id.split('.').collect();
    rp_id.len() <= 253
        && labels.iter().all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
        && !labels.last().unwrap().bytes().all(|b| b.is_ascii_digit())
}

/// Checks a `passkey` request (PROTOCOL §9.5) and says what the person must do. Nothing here
/// needs the wallet: which key answers follows from the request and what is typed.
pub fn review(r: &PasskeyRequest) -> Result<PasskeyReview> {
    if !domain(&r.rp_id) {
        bail!(
            "The page names the site “{}”, which is not a domain name. Airkeys signs only for a site it can show.",
            "页面给出的网站“{}”不是域名。Airkeys 只为能显示出来的网站签名。",
            shown(&r.rp_id)
        );
    }
    let Some(client_data_hash) = unhex(&r.client_data_hash).and_then(|h| <[u8; 32]>::try_from(h).ok()) else {
        bail!(
            "The hash of what the page signs is not 32 bytes of hex.",
            "页面要签名内容的哈希不是 32 字节的十六进制。"
        )
    };
    let mut review = PasskeyReview {
        id: r.id.clone(),
        method: r.method,
        rp_id: r.rp_id.clone(),
        ask: Ask::Nickname,
        suggested: None,
        client_data_hash,
        named: Vec::new(),
    };
    match r.method {
        Method::Create => {
            if !r.algs.iter().flatten().any(|a| *a == ES256) {
                bail!(
                    "The page asks for a passkey of an algorithm Airkeys does not have (Airkeys makes ES256 passkeys).",
                    "页面要求的通行密钥算法 Airkeys 不支持（Airkeys 生成 ES256 通行密钥）。"
                );
            }
            review.ask = Ask::NicknameTwice;
            review.suggested = r.name.clone();
        }
        Method::Get => {
            let Some(ids) = &r.credentials else { return Ok(review) };
            let mut seen = Vec::new();
            for id in ids {
                let bytes = unhex(id).unwrap_or_default();
                if bytes.len() != CREDENTIAL_ID_LEN {
                    bail!(
                        "The page names a passkey that is not of the Airkeys form (18 bytes).",
                        "页面指定的通行密钥不是 Airkeys 的格式（18 字节）。"
                    );
                }
                if seen.contains(&bytes) {
                    bail!("The page names the same passkey twice.", "页面两次指定了同一个通行密钥。");
                }
                if let Some(p) = Passkey::of_credential_id(&bytes) {
                    review.named.push(p);
                }
                seen.push(bytes);
            }
            if review.named.is_empty() {
                bail!(
                    "The page asks for passkeys of an algorithm this version of Airkeys does not have.",
                    "页面要求的通行密钥使用了这个版本的 Airkeys 不支持的算法。"
                );
            }
            if ids.len() == 1 {
                review.ask = Ask::Confirm;
            }
        }
    }
    Ok(review)
}

impl PasskeyReview {
    /// `create` or `get`.
    pub fn method(&self) -> Method {
        self.method
    }

    /// The site the signature is for, as the page states it.
    pub fn rp_id(&self) -> &str {
        &self.rp_id
    }

    /// What the person must do before signing.
    pub fn ask(&self) -> Ask {
        self.ask
    }

    /// The first 8 hex digits of `clientDataHash`, which the page shows beside its code.
    pub fn hash_digits(&self) -> String {
        hex(&self.client_data_hash[..4])
    }

    /// `clientDataHash` in full: the hash of what the page signs.
    pub fn hash(&self) -> String {
        hex(&self.client_data_hash)
    }

    /// The number of passkeys the request names that this version can compute (0: any).
    pub fn named_count(&self) -> usize {
        self.named.len()
    }

    /// The one passkey the request names ([`Ask::Confirm`]).
    pub fn named(&self) -> Option<&Passkey> {
        (self.ask == Ask::Confirm).then(|| &self.named[0])
    }

    /// `create`: the name the requester suggests, as it may be shown (any text).
    pub fn suggested(&self) -> Option<String> {
        self.suggested.as_deref().map(shown)
    }

    /// `create`: the suggested name folded as a field folds it, compared with `typed`.
    pub fn suggestion(&self, typed: &str) -> Option<Suggestion> {
        let folded = fold(self.suggested.as_deref()?);
        Some(if !is_nickname(&folded) {
            Suggestion::Unusable
        } else if folded == typed {
            Suggestion::Same
        } else {
            Suggestion::Differs(folded)
        })
    }

    /// The passkey that answers, from what the person typed (as the field folded it): nothing
    /// for [`Ask::Confirm`], the nickname for [`Ask::Nickname`], the nickname and again for
    /// [`Ask::NicknameTwice`]. Text that is not a nickname is refused, never repaired.
    pub fn choose(&self, typed: &str, again: &str) -> Result<Approval<'_>> {
        let passkey = match self.ask {
            Ask::Confirm => self.named[0].clone(),
            Ask::Nickname => {
                let p = Passkey::of_nickname(typed)?;
                if !self.named.is_empty() && !self.named.contains(&p) {
                    bail!(
                        "This nickname gives none of the passkeys the page asks for. Check its spelling.",
                        "这个昵称对应的不是页面要求的任何一个通行密钥。请检查拼写。"
                    );
                }
                p
            }
            Ask::NicknameTwice => {
                let p = Passkey::of_nickname(typed)?;
                if again != typed {
                    bail!("The two nicknames are not the same.", "两次输入的昵称不一样。");
                }
                p
            }
        };
        Ok(Approval { review: self, passkey })
    }
}

/// What the person confirmed: a reviewed request and the passkey that answers it. Only
/// [`PasskeyReview::choose`] makes one, and only it can be signed.
#[derive(Debug)]
pub struct Approval<'a> {
    review: &'a PasskeyReview,
    passkey: Passkey,
}

impl Approval<'_> {
    /// The passkey that answers.
    pub fn passkey(&self) -> &Passkey {
        &self.passkey
    }

    /// Builds `authenticatorData` and signs it with the client data hash: the reply.
    pub fn sign(&self, wallet: &Wallet) -> PasskeySigned {
        let r = self.review;
        let key = self.passkey.key(wallet);
        let id = self.passkey.credential_id();
        // create: the new public key, as SPKI in the reply and as a COSE key in authenticatorData
        let created = (r.method == Method::Create).then(|| {
            let p = point(&key);
            (spki(&p), cose_key(&p))
        });
        let data = authenticator_data(&r.rp_id, created.as_ref().map(|(_, cose)| (&id[..], &cose[..])));
        let signature = sign_es256(&key, &[&data[..], &r.client_data_hash].concat());
        PasskeySigned {
            id: r.id.clone(),
            credential_id: hex(&id),
            alg: created.as_ref().map(|_| self.passkey.alg()),
            public_key: created.as_ref().map(|(spki, _)| hex(spki)),
            authenticator_data: hex(&data),
            signature: hex(&signature),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::unhex;

    /// SLIP-0010 (github.com/satoshilabs/slips, slip-0010.md), curve nist256p1: every hardened
    /// step of the official vectors — chain code, private key, public key. (Airkeys derives only
    /// hardened steps, so the vectors' public-derivation steps are not reproduced.)
    #[test]
    fn slip10_nist256p1_vectors() {
        let v1 = "000102030405060708090a0b0c0d0e0f";
        let v2 = "fffcf9f6f3f0edeae7e4e1dedbd8d5d2cfccc9c6c3c0bdbab7b4b1aeaba8a5a29f9c999693908d8a8784817e7b7875726f6c696663605d5a5754514e4b484542";
        let cases: [(&str, &[u32], &str, &str, &str); 5] = [
            // test vector 1: m, m/0'
            (
                v1,
                &[],
                "beeb672fe4621673f722f38529c07392fecaa61015c80c34f29ce8b41b3cb6ea",
                "612091aaa12e22dd2abef664f8a01a82cae99ad7441b7ef8110424915c268bc2",
                "0266874dc6ade47b3ecd096745ca09bcd29638dd52c2c12117b11ed3e458cfa9e8",
            ),
            (
                v1,
                &[0],
                "3460cea53e6a6bb5fb391eeef3237ffd8724bf0a40e94943c98b83825342ee11",
                "6939694369114c67917a182c59ddb8cafc3004e63ca5d3b84403ba8613debc0c",
                "0384610f5ecffe8fda089363a41f56a5c7ffc1d81b59a612d0d649b2d22355590c",
            ),
            // test vector 2: m
            (
                v2,
                &[],
                "96cd4465a9644e31528eda3592aa35eb39a9527769ce1855beafc1b81055e75d",
                "eaa31c2e46ca2962227cf21d73a7ef0ce8b31c756897521eb6c7b39796633357",
                "02c9e16154474b3ed5b38218bb0463e008f89ee03e62d22fdcc8014beab25b48fa",
            ),
            // derivation retry: IL ≥ n at m/28578'
            (
                v1,
                &[28578],
                "e94c8ebe30c2250a14713212f6449b20f3329105ea15b652ca5bdfc68f6c65c2",
                "06f0db126f023755d0b8d86d4591718a5210dd8d024e3e14b6159d63f53aa669",
                "02519b5554a4872e8c9c1c847115363051ec43e93400e030ba3c36b52a3e70a5b7",
            ),
            // seed retry: the master key's first IL is ≥ n
            (
                "a7305bc8df8d0951f0cb224c0e95d7707cbdf2c6ce7e8d481fec69c7ff5e9446",
                &[],
                "7762f9729fed06121fd13f326884c82f59aa95c57ac492ce8c9654e60efd130c",
                "3b8c18469a4634517d6d0b65448f8e6c62091b45540a1743c5846be55d47d88f",
                "0383619fadcde31063d8c5cb00dbfe1713f3e6fa169d8541a798752a1c1ca0cb20",
            ),
        ];
        for (seed, path, chain, key, public) in cases {
            let mut node = master(&unhex(seed).unwrap());
            for &i in path {
                node = child(&node, i);
            }
            assert_eq!(hex(&node.chain), chain, "{seed} {path:?}");
            assert_eq!(hex(&node.key), key, "{seed} {path:?}");
            let k = SigningKey::from_bytes(&node.key.into()).unwrap();
            assert_eq!(hex(k.verifying_key().to_sec1_point(true).as_bytes()), public);
        }
    }

    /// RFC 6979 §A.2.5 (P-256, SHA-256), messages "sample" and "test"; then low-S and DER.
    #[test]
    fn rfc6979_p256_vectors() {
        let x = unhex("c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721").unwrap();
        let key = SigningKey::from_bytes(&<[u8; 32]>::try_from(x).unwrap().into()).unwrap();
        assert_eq!(
            hex(&point(&key)[1..]),
            "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6\
             7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299"
        );
        for (message, r, s) in [
            (
                "sample",
                "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716",
                "f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8",
            ),
            (
                "test",
                "f1abb023518351cd71d881567b1ea663ed3efcf6c5132b354f28d3b0b7d38367",
                "019f4113742a2b14bd25926b49c649155f267e60d3814b4c0cc84250e46f0083",
            ),
        ] {
            // as RFC 6979 computes it, before low-S
            let raw: p256::ecdsa::Signature = key.sign_prehash(&sha256(message.as_bytes())).unwrap();
            let (rr, ss) = raw.split_bytes();
            assert_eq!((hex(&rr), hex(&ss)), (r.to_string(), s.to_string()), "{message}");
            // what Airkeys sends: s ≤ n/2, DER
            let low = raw.normalize_s();
            let der = sign_es256(&key, message.as_bytes());
            assert_eq!(der, low.to_der().as_bytes());
            // n / 2, rounded down: the largest low s
            assert!(
                *hex(&low.s().to_bytes())
                    <= *"7fffffff800000007fffffffffffffffde737d56d38bcf4279dce5617e3192a8"
            );
            assert_eq!(hex(&low.r().to_bytes()), r);
        }
        // "sample"'s s is high: replaced by n − s, which verifies too
        let n_minus_s = "0834e36ad29a83bf2bc9385e491d6099c8fdf9d1ed67aa7ea5f51f93782857a9";
        let der = sign_es256(&key, b"sample");
        assert!(hex(&der).ends_with(n_minus_s), "{}", hex(&der));
        use p256::ecdsa::signature::Verifier;
        let sig = p256::ecdsa::Signature::from_der(&der).unwrap();
        assert!(key.verifying_key().verify(b"sample", &sig).is_ok());
    }

    #[test]
    fn nicknames() {
        for ok in ["a", "0", "alice2", &"z".repeat(32)] {
            assert_eq!(nickname(ok).unwrap(), ok);
        }
        for bad in
            ["", "Alice", " alice", "alice ", "ali-ce", "al\u{e9}", "ale\u{301}", "\u{212a}", &"a".repeat(33)]
        {
            assert!(nickname(bad).is_err(), "{bad:?}");
        }
        assert!(nickname(&"a".repeat(33)).unwrap_err().en.contains("33"));
        assert!(nickname("ali ce").unwrap_err().en.contains("“ ”"));
        assert!(
            nickname("ali\u{0}ce").unwrap_err().en.contains("“?”"),
            "a control character is shown defused"
        );
        // the field folds A–Z and nothing else
        assert_eq!(fold("ALICE2"), "alice2");
        assert_eq!(fold("\u{212a}\u{c4}lice"), "\u{212a}\u{c4}lice");
    }

    #[test]
    fn a_credential_id_holds_the_path() {
        let p = Passkey::of_nickname("alice").unwrap();
        let again = Passkey::of_credential_id(&p.credential_id()).unwrap();
        assert_eq!(again, p);
        assert_eq!(again.path(), p.path());
        assert_eq!(p.alg(), ES256);
        let mut other = p.credential_id();
        other[1] = 8;
        assert!(Passkey::of_credential_id(&other).is_none(), "an algorithm this version lacks");
        assert!(Passkey::of_credential_id(&other[..17]).is_none());
    }

    /// PROTOCOL §9.3: the flags of WebAuthn Level 3 §6.1, the AAGUID and the lengths.
    #[test]
    fn authenticator_data_says_backed_up() {
        let id = Passkey::of_nickname("alice").unwrap().credential_id();
        let cose = [0u8; 77];
        let get = authenticator_data("example.com", None);
        let create = authenticator_data("example.com", Some((&id, &cose)));
        assert_eq!((get.len(), create.len()), (37, 150));
        assert_eq!((get[32], create[32]), (0x1d, 0x5d));
        for flags in [get[32], create[32]] {
            // UP (bit 0), UV (bit 2), BE (bit 3), BS (bit 4); RFU bits 1 and 5, and ED (bit 7), clear
            assert_eq!(flags & 0b1011_1111, 0b0001_1101);
            assert!(flags & BS == 0 || flags & BE != 0, "BS without BE is not allowed");
        }
        assert_eq!(create[32] & AT, AT);
        assert_eq!(get[32] & AT, 0);
        let uuid = hex(&create[37..53]);
        assert_eq!(
            format!("{}-{}-{}-{}-{}", &uuid[..8], &uuid[8..12], &uuid[12..16], &uuid[16..20], &uuid[20..]),
            "64f0777a-f0b6-4091-890c-dfa2058e27b6"
        );
        assert_eq!(create[..37], [&get[..32], &[0x5d, 0, 0, 0, 0][..]].concat()[..]);
        assert_eq!(create[53..55], [0, 18]);
        assert_eq!(create[55..73], id);
    }

    #[test]
    fn site_names() {
        for ok in ["localhost", "example.com", "a-b.example.co.uk", "xn--bcher-kva.example", "1password.com"]
        {
            assert!(domain(ok), "{ok}");
        }
        for bad in [
            "",
            "Example.com",
            "example.com.",
            ".example.com",
            "a..b",
            "-a.com",
            "a-.com",
            "exa mple.com",
            "exämple.com",
            "127.0.0.1",
            "example.com:443",
            "https://example.com",
            "a_b.com",
        ] {
            assert!(!domain(bad), "{bad}");
        }
        assert!(domain(&format!("{}.com", vec!["a".repeat(63); 3].join("."))));
        assert!(!domain(&format!("{}.com", "a".repeat(64))));
        assert!(!domain(&format!("{}.com", vec!["a".repeat(63); 4].join("."))), "over 253");
    }

    const GET: &str = r#"{"airkeys":1,"type":"passkey","id":"aa85ea139f774c9c909ba27716dfa8fe","method":"get","rpId":"localhost","clientDataHash":"f86398f87b9a1edc9bc920773ae1f8205fecc55495df406022570023d049ef74","credentials":["00072bd806c97f0e00af1a1fc3328fa763a9"]}"#;
    const CREATE: &str = r#"{"airkeys":1,"type":"passkey","id":"57a1cc4025e1527a40ab249344304872","method":"create","rpId":"localhost","clientDataHash":"68b1b11fd1f557577ebcf0b78b5a611fd3a43c20e8a9a6eba8d808eb9214beee","name":"Dev Alice","algs":[-7]}"#;

    fn request(json: &str) -> Result<PasskeyRequest> {
        match crate::Message::parse(json.as_bytes())? {
            crate::Message::Passkey(r) => Ok(r),
            m => panic!("not a passkey request: {m:?}"),
        }
    }

    fn chinese(s: &str) -> bool {
        s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    }

    /// The shape of §9.2–§9.3: one change to a valid message, and it is refused whole.
    #[test]
    fn messages_are_strict() {
        assert!(request(GET).is_ok() && request(CREATE).is_ok());
        let without_credentials =
            GET.replace(r#","credentials":["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, "");
        assert!(request(&without_credentials).is_ok(), "get: credentials may be absent");
        let ids = |n: usize| format!("[{}]", vec![r#""00072bd806c97f0e00af1a1fc3328fa763a9""#; n].join(","));
        let hash = "f86398f87b9a1edc9bc920773ae1f8205fecc55495df406022570023d049ef74";
        let mut errors = Vec::new();
        for bad in [
            GET.replace("}", r#","x":1}"#),
            GET.replace(r#""airkeys":1"#, r#""airkeys":2"#),
            GET.replace(r#""method":"get""#, r#""method":"sign""#),
            GET.replace(r#""method":"get""#, r#""method":"GET""#),
            GET.replace(r#""id":"aa85ea139f774c9c909ba27716dfa8fe""#, r#""id":"0x f87e""#),
            GET.replace(r#""id":"aa85ea139f774c9c909ba27716dfa8fe","#, ""),
            GET.replace(r#""rpId":"localhost""#, r#""rpId":"""#),
            GET.replace(r#""rpId":"localhost""#, &format!(r#""rpId":"{}""#, "a".repeat(254))),
            GET.replace(r#""rpId":"localhost""#, r#""rpId":7"#),
            GET.replace(hash, &hash.to_uppercase()),
            GET.replace(hash, &format!("0x{hash}")),
            GET.replace(hash, &hash[1..]),
            GET.replace(hash, ""),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, "[]"),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, &ids(17)),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, r#"["""]"#),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, r#"[7]"#),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, r#""00072bd806c97f0e00af1a1fc3328fa763a9""#),
            GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, "null"),
            GET.replace("]}", r#"],"name":"Alice"}"#),
            GET.replace("]}", r#"],"algs":[-7]}"#),
            CREATE.replace(r#","name":"Dev Alice""#, ""),
            CREATE.replace(r#","algs":[-7]"#, ""),
            CREATE.replace("]}", r#"],"credentials":["00072bd806c97f0e00af1a1fc3328fa763a9"]}"#),
            CREATE.replace(r#""Dev Alice""#, r#""""#),
            CREATE.replace(r#""Dev Alice""#, &format!(r#""{}""#, "é".repeat(33))),
            CREATE.replace("[-7]", "[]"),
            CREATE.replace("[-7]", "[-7.0]"),
            CREATE.replace("[-7]", r#"["-7"]"#),
            CREATE.replace("[-7]", "[2147483648]"),
            CREATE.replace("[-7]", &format!("[{}]", vec!["-7"; 17].join(","))),
            r#"{"airkeys":1,"type":"passkey-signed","id":"x","credentialId":"00","authenticatorData":"00","signature":"00","x":1}"#.into(),
            r#"{"airkeys":1,"type":"passkey-signed","id":"x","credentialId":"00","alg":null,"authenticatorData":"00","signature":"00"}"#.into(),
        ] {
            match request(&bad) {
                Ok(r) => panic!("taken: {bad} → {r:?}"),
                Err(e) => errors.push(e),
            }
        }
        // limits are reached, not passed
        assert!(request(&GET.replace(r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, &ids(16))).is_ok());
        assert!(request(&CREATE.replace(r#""Dev Alice""#, &format!(r#""{}""#, "é".repeat(32)))).is_ok());
        assert!(request(&CREATE.replace("[-7]", "[-2147483648,2147483647,-7]")).is_ok());
        for e in &errors {
            assert!(chinese(&e.zh) && !chinese(&e.en), "{e:?}");
        }
    }

    /// What the phone refuses before it shows anything (§9.5), and what typing must give.
    #[test]
    fn refusals() {
        let refused = |json: String| review(&request(&json).unwrap()).unwrap_err();
        let mut errors = vec![
            refused(GET.replace(r#""localhost""#, r#""Example.com""#)),
            refused(GET.replace(r#""localhost""#, r#""127.0.0.1""#)),
            refused(GET.replace(r#""localhost""#, "\"exa\\u202emple.com\"")),
            refused(GET.replace("d049ef74", "d049ef")),
            refused(GET.replace("fa763a9\"]", "fa763\"]")),
            refused(GET.replace(
                r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#,
                r#"["00072bd806c97f0e00af1a1fc3328fa763a9","00072bd806c97f0e00af1a1fc3328fa763a9"]"#,
            )),
            // an algorithm a later version may have
            refused(GET.replace("00072bd806c9", "00082bd806c9")),
            refused(CREATE.replace("[-7]", "[-8,-257]")),
        ];
        // one ES256 id and one of another algorithm: typed, and checked against the named
        let two = GET.replace(
            r#"["00072bd806c97f0e00af1a1fc3328fa763a9"]"#,
            r#"["00082bd806c9a84b02a7a9d2e2358a31f524","00072bd806c97f0e00af1a1fc3328fa763a9"]"#,
        );
        let r = review(&request(&two).unwrap()).unwrap();
        assert_eq!(r.ask(), Ask::Nickname);
        assert!(r.named().is_none());
        assert_eq!(r.choose("alice", "").unwrap().passkey().mark(), "2bd806c9");
        errors.push(r.choose("alice2", "").unwrap_err());
        errors.push(r.choose("Alice", "").unwrap_err());
        errors.push(r.choose("", "").unwrap_err());
        // one id named: nothing typed counts
        let r = review(&request(GET).unwrap()).unwrap();
        assert_eq!((r.ask(), r.named().map(Passkey::mark)), (Ask::Confirm, Some("2bd806c9".into())));
        assert_eq!(r.choose("anything", "").unwrap().passkey(), r.named().unwrap());
        // none named: any nickname gives a passkey; nothing else is one, not even trimmed
        let r = review(
            &request(&GET.replace(r#","credentials":["00072bd806c97f0e00af1a1fc3328fa763a9"]"#, "")).unwrap(),
        )
        .unwrap();
        assert_eq!(r.ask(), Ask::Nickname);
        assert_eq!(r.choose("alice2", "").unwrap().passkey().mark(), "f52f8152");
        errors.push(r.choose("alice ", "").unwrap_err());
        // create: twice, exactly the same
        let r = review(&request(CREATE).unwrap()).unwrap();
        assert_eq!((r.ask(), r.suggested().as_deref()), (Ask::NicknameTwice, Some("Dev Alice")));
        assert!(r.choose("alice2", "alice2").is_ok());
        errors.push(r.choose("alice2", "alice3").unwrap_err());
        errors.push(r.choose("alice2", "").unwrap_err());
        errors.push(r.choose("Alice2", "Alice2").unwrap_err());
        // the suggestion, folded: unusable here ("dev alice" has a space)
        assert_eq!(r.suggestion("alice2"), Some(Suggestion::Unusable));
        let named = |name: &str| review(&request(&CREATE.replace("Dev Alice", name)).unwrap()).unwrap();
        assert_eq!(named("Alice").suggestion("alice"), Some(Suggestion::Same));
        assert_eq!(named("ALICE").suggestion("alice2"), Some(Suggestion::Differs("alice".into())));
        assert_eq!(named("\u{212a}").suggestion("k"), Some(Suggestion::Unusable), "the Kelvin sign is not k");
        assert_eq!(review(&request(GET).unwrap()).unwrap().suggestion("alice"), None);
        for e in &errors {
            assert!(chinese(&e.zh) && !chinese(&e.en), "{e:?}");
        }
        assert!(errors[0].en.contains("“Example.com”"), "{}", errors[0].en);
        assert!(!errors[2].en.contains('\u{202e}'), "a site name is shown defused");
    }
}
