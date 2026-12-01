//! The test vectors of Airkeys passkeys (PROTOCOL §9), reproduced value for value and byte for
//! byte: the key of each nickname, the texts that are not nicknames, what a field folds, and
//! four whole exchanges with a SignThis signing page, the suggested name's outcome included.
//!
//! `tests/data/signthis-airkeys-vectors.json` is their home: other implementations, SignThis
//! among them, copy it from here. It was first made by SignThis's simulator and signing page in
//! Chrome and recomputed by an independent implementation (its `confirmedBy`); then it was
//! SignThis's `vectors/airkeys/test-vectors.json` of commit f6699e8, apart from its `about` note.
//! The backup flags and the AAGUID (PROTOCOL §9.3) changed the bytes of each reply since: they
//! were recomputed with the simulator's own key and signing code, outside this crate, and checked
//! again by the same independent implementation (its `about` and `confirmedBy` say how). Nothing
//! here is taken from it but the expected values.

use crate::hash::{hex, sha256, unhex};
use crate::passkey::{self, Ask, Passkey, Suggestion, authenticator_data, cose_key, spki};
use crate::protocol::{Message, PasskeySigned};
use crate::{Mnemonic, Wallet};
use p256::ecdsa::signature::Verifier;
use serde_json::Value;

const VECTORS: &str = include_str!("../tests/data/signthis-airkeys-vectors.json");

fn vectors() -> Value {
    serde_json::from_str(VECTORS).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn wallet(v: &Value) -> Wallet {
    let seed = Mnemonic::parse(s(&v["recoveryPhrase"])).unwrap().seed(s(&v["bip39Passphrase"])).unwrap();
    assert_eq!(hex(seed.as_bytes()), s(&v["seed"]));
    Wallet::new(&seed).unwrap()
}

#[test]
fn every_passkey_of_the_vectors() {
    let v = vectors();
    let w = wallet(&v);
    let list = v["passkeys"].as_array().unwrap();
    assert_eq!(list.len(), 6);
    for p in list {
        let name = passkey::nickname(s(&p["nickname"])).unwrap();
        assert_eq!(hex(name.as_bytes()), s(&p["nicknameAscii"]));
        assert_eq!(hex(&sha256(name.as_bytes())), s(&p["h"]));
        let pk = Passkey::of_nickname(name).unwrap();
        assert_eq!(pk.path(), s(&p["path"]));
        let indexes: Vec<u64> =
            p["pathIndexes"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap()).collect();
        assert_eq!(pk.indexes().map(u64::from).to_vec(), indexes);
        assert_eq!(hex(&pk.credential_id()), s(&p["credentialId"]));
        assert_eq!(pk.mark(), s(&p["mark"]));
        // the credential id alone gives the same passkey
        assert_eq!(Passkey::of_credential_id(&pk.credential_id()), Some(pk.clone()));

        let key = pk.key(&w);
        assert_eq!(hex(&key.to_bytes()), s(&p["privateKey"]), "{name}");
        let point = key.verifying_key().to_sec1_point(false);
        let point: [u8; 65] = point.as_bytes().try_into().unwrap();
        assert_eq!(hex(&point[1..33]), s(&p["publicKeyX"]));
        assert_eq!(hex(&point[33..]), s(&p["publicKeyY"]));
        assert_eq!(hex(&spki(&point)), s(&p["publicKeySpki"]));
        let cose = cose_key(&point);
        assert_eq!(cose.len(), 77);
        assert_eq!(hex(&cose), s(&p["publicKeyCose"]));
    }
}

fn code_points(text: &str) -> String {
    text.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ")
}

/// Every text the vectors say is not a nickname is refused, as it is: never trimmed, folded or
/// normalised into one.
#[test]
fn every_text_that_is_not_a_nickname() {
    let v = vectors();
    let list = v["notNicknames"].as_array().unwrap();
    assert_eq!(list.len(), 19);
    for x in list {
        let text = s(&x["text"]);
        assert_eq!(code_points(text), s(&x["codePoints"]));
        assert!(!passkey::is_nickname(text), "{}", s(&x["why"]));
        let e = passkey::nickname(text).unwrap_err();
        assert!(!e.en.is_empty() && !e.zh.is_empty());
        assert!(Passkey::of_nickname(text).is_err(), "{}", s(&x["why"]));
    }
}

/// What a nickname field shows after the person types, and whether that is a nickname.
#[test]
fn what_a_field_folds() {
    let v = vectors();
    let list = v["inputFieldFolding"].as_array().unwrap();
    assert_eq!(list.len(), 6);
    for x in list {
        let typed = s(&x["typed"]);
        assert_eq!(code_points(typed), s(&x["codePoints"]));
        let shows = passkey::fold(typed);
        assert_eq!(shows, s(&x["fieldShows"]), "{typed:?}");
        assert_eq!(passkey::is_nickname(&shows), x["isNickname"].as_bool().unwrap(), "{typed:?}");
    }
}

/// The phone's note on a `create` request's suggested name, as the vectors record it.
fn suggestion_kind(x: &Value) -> Option<&str> {
    x["phoneSaysAboutSuggestion"].get("kind").and_then(Value::as_str)
}

#[test]
fn the_four_exchanges_byte_for_byte() {
    let v = vectors();
    let w = wallet(&v);
    assert_eq!(v["exchanges"].as_object().unwrap().len(), 4);
    for (name, ask) in [
        ("create", Ask::NicknameTwice),
        ("createWithUnusableSuggestion", Ask::NicknameTwice),
        ("getOneCredential", Ask::Confirm),
        ("getNoCredential", Ask::Nickname),
    ] {
        let x = &v["exchanges"][name];
        // what the page built and sent
        assert_eq!(hex(&sha256(s(&x["clientDataJSON"]).as_bytes())), s(&x["clientDataHash"]), "{name}");
        let json = s(&x["airkeys-passkey.json"]);
        let message = Message::parse(json.as_bytes()).unwrap();
        assert_eq!(message.to_json(), json, "{name}: read and written again, the same bytes");
        assert_eq!(message.file_name(), "airkeys-passkey.json");
        let Message::Passkey(request) = message else { panic!("{name}") };

        // what the phone shows and asks
        let review = passkey::review(&request).unwrap();
        assert_eq!(review.ask(), ask, "{name}");
        let typed: Vec<&str> = x["typedOnPhone"].as_array().unwrap().iter().map(s).collect();
        let approval =
            review.choose(typed.first().copied().unwrap_or(""), typed.get(1).copied().unwrap_or("")).unwrap();
        let shows = format!("{} · {} · {}", review.rp_id(), approval.passkey().mark(), review.hash_digits());
        assert_eq!(shows, s(&x["phoneShows"]), "{name}");
        assert_eq!(review.suggested(), x["suggestedName"].as_str().map(String::from), "{name}");
        let note = review.suggestion(typed.first().copied().unwrap_or(""));
        let kind = note.as_ref().map(|n| match n {
            Suggestion::Same => "same",
            Suggestion::Differs(_) => "differs",
            Suggestion::Unusable => "unusable",
        });
        assert_eq!(kind, suggestion_kind(x), "{name}");

        // what the phone signs and sends back
        assert_eq!(hex(&sha256(review.rp_id().as_bytes())), s(&x["rpIdHash"]));
        let reply = approval.sign(&w);
        assert_eq!(reply.authenticator_data, s(&x["authenticatorData"]), "{name}");
        let signed_data = format!("{}{}", reply.authenticator_data, request.client_data_hash);
        assert_eq!(signed_data, s(&x["signedData"]));
        assert_eq!(reply.signature, s(&x["signatureDer"]), "{name}");
        let sig = p256::ecdsa::Signature::from_der(&unhex(&reply.signature).unwrap()).unwrap();
        let (r, s_) = sig.split_bytes();
        assert_eq!((hex(&r), hex(&s_)), (s(&x["signatureR"]).to_string(), s(&x["signatureS"]).to_string()));
        let out = Message::PasskeySigned(reply.clone());
        assert_eq!(out.to_json(), s(&x["airkeys-passkey-signed.json"]), "{name}");
        assert_eq!(out.file_name(), "airkeys-passkey-signed.json");
        assert_eq!(Message::parse(out.to_json().as_bytes()).unwrap(), out);

        // and it verifies under the passkey's public key, as the requester checks it
        verifies(&reply, &signed_data, &w, approval.passkey(), s(&x["pageRpId"]));
    }
}

/// The signature verifies over `authenticatorData ‖ clientDataHash` under the key of the
/// credential id; for `create`, the public key sent is that key.
fn verifies(reply: &PasskeySigned, signed_data: &str, w: &Wallet, pk: &Passkey, rp_id: &str) {
    let key = *pk.key(w).verifying_key();
    if let Some(spki_hex) = &reply.public_key {
        let point: [u8; 65] = key.to_sec1_point(false).as_bytes().try_into().unwrap();
        assert_eq!(*spki_hex, hex(&spki(&point)));
        assert_eq!(reply.alg, Some(-7));
        // the attested credential in authenticatorData: AAGUID, length, id, COSE key
        let data = unhex(&reply.authenticator_data).unwrap();
        assert_eq!(data[..], authenticator_data(rp_id, Some((&pk.credential_id(), &cose_key(&point))))[..]);
    }
    let sig = p256::ecdsa::Signature::from_der(&unhex(&reply.signature).unwrap()).unwrap();
    assert!(key.verify(&unhex(signed_data).unwrap(), &sig).is_ok());
}

/// "Readable codes", for passkeys: a reply carries no private key, no seed and no word of the
/// phrase; a `get` reply no public key; and no reply anything of a Bitcoin or EVM account.
#[test]
fn a_passkey_reply_carries_no_secret() {
    let v = vectors();
    let w = wallet(&v);
    for name in ["create", "createWithUnusableSuggestion", "getOneCredential", "getNoCredential"] {
        let x = &v["exchanges"][name];
        let reply = s(&x["airkeys-passkey-signed.json"]);
        let Message::Passkey(request) = Message::parse(s(&x["airkeys-passkey.json"]).as_bytes()).unwrap()
        else {
            panic!()
        };
        let review = passkey::review(&request).unwrap();
        let typed: Vec<&str> = x["typedOnPhone"].as_array().unwrap().iter().map(s).collect();
        let approval =
            review.choose(typed.first().copied().unwrap_or(""), typed.get(1).copied().unwrap_or("")).unwrap();
        assert_eq!(Message::PasskeySigned(approval.sign(&w)).to_json(), reply);
        let key = approval.passkey().key(&w);
        let point = key.verifying_key().to_sec1_point(false);
        assert!(!reply.contains(&hex(&key.to_bytes())), "{name}: the private key");
        assert!(
            !reply.contains(s(&v["seed"])) && !reply.contains("abandon"),
            "{name}: the seed or the phrase"
        );
        assert_eq!(
            reply.contains(&hex(&point.as_bytes()[1..33])),
            name.starts_with("create"),
            "{name}: the public key"
        );
        for network in crate::Network::ALL {
            for index in 0..10 {
                let k = w.key(network, index).unwrap();
                let public = k.verifying_key();
                for secret in [
                    hex(&k.to_bytes()),
                    hex(public.to_sec1_point(true).as_bytes()),
                    hex(&public.to_sec1_point(false).as_bytes()[1..]),
                ] {
                    assert!(!reply.contains(&secret), "{name}: a key of {network} account #{index}");
                }
            }
        }
    }
}
