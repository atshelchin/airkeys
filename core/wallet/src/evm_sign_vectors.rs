//! The test vectors of PROTOCOL §10, reproduced byte for byte: every valid request read, its
//! digest computed, what the phone states about it, the reply signed; every refused request
//! refused whole.
//!
//! `tests/data/evm-sign-vectors.json` is their home: other implementations, Elume among them,
//! copy it from here. Its digests were computed by viem, ethers, SignThis's core and Foundry's
//! cast, which agreed (its `confirmedBy`); nothing here is taken from it but the expected values.

use crate::eip712::to_decimal;
use crate::evm_sign::{self, Kind, Payload};
use crate::hash::{hex, unhex};
use crate::protocol::Message;
use crate::{Mnemonic, Wallet, evm};
use serde_json::Value;

const VECTORS: &str = include_str!("../tests/data/evm-sign-vectors.json");

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn chinese(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

fn setup() -> (Value, Wallet) {
    let v: Value = serde_json::from_str(VECTORS).unwrap();
    let w =
        Wallet::new(&Mnemonic::parse(s(&v["recoveryPhrase"])).unwrap().seed(s(&v["passphrase"])).unwrap())
            .unwrap();
    assert_eq!(w.address(crate::Network::Evm, 0).unwrap(), s(&v["account"]["address"]));
    assert_eq!(hex(&w.key(crate::Network::Evm, 0).unwrap().to_bytes()), s(&v["account"]["privateKey"])[2..]);
    (v, w)
}

#[test]
fn every_valid_request_of_the_vectors() {
    let (v, w) = setup();
    assert_eq!(s(&v["safeTxType"]), crate::eip712::SAFE_TX_TYPE);
    assert_eq!(s(&v["safeDomainType"]), crate::eip712::SAFE_DOMAIN_TYPE);
    let valid = v["valid"].as_array().unwrap();
    assert_eq!(valid.len(), 16);
    let mut safes = 0;
    for x in valid {
        let name = s(&x["name"]);
        let json = s(&x["request"]);
        let message = Message::parse(json.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(message.to_json(), json, "{name}: read and written again, the same bytes");
        assert_eq!(message.file_name(), "airkeys-evm-sign.json");
        let Message::EvmSign(request) = message else { panic!("{name}") };

        // what the phone computes and states
        let r = evm_sign::review(&request, &w).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(format!("0x{}", hex(&r.digest)), s(&x["digest"]), "{name}");
        assert_eq!(r.digits(), s(&x["digits"]), "{name}");
        let phone = &x["phone"];
        let field = |label: &str| r.fields.iter().find(|f| f.label.en == label).map(|f| f.value.en.clone());
        let kind = match r.kind {
            Kind::Safe => "safe",
            Kind::TypedData => "typedData",
            Kind::Message => "message",
        };
        assert_eq!(kind, s(&phone["kind"]), "{name}");
        match request.payload {
            Payload::TypedData(t) => {
                assert_eq!(t.primary_type(), s(&phone["primaryType"]), "{name}");
                assert_eq!(t.domain_name(), phone["domainName"].as_str(), "{name}");
                assert_eq!(
                    t.chain_id().map(|c| to_decimal(&c)).as_deref(),
                    phone["chainId"].as_str(),
                    "{name}"
                );
                let contract = t.verifying_contract().map(|c| evm::checksum(&c));
                assert_eq!(contract.as_deref(), phone["verifyingContract"].as_str(), "{name}");
                if kind == "safe" {
                    safes += 1;
                    let tx = t.safe_tx().unwrap();
                    assert_eq!(field("Safe"), contract, "{name}");
                    assert_eq!(field("To").unwrap(), s(&phone["to"]), "{name}");
                    assert_eq!(evm::checksum(&tx.to), s(&phone["to"]));
                    assert_eq!(to_decimal(&tx.value), s(&phone["value"]), "{name}");
                    assert_eq!(tx.operation as u64, phone["operation"].as_u64().unwrap(), "{name}");
                    assert_eq!(tx.data.len() as u64, phone["dataBytes"].as_u64().unwrap(), "{name}");
                    let operation = field("Operation").unwrap();
                    assert_eq!(operation, if tx.operation == 1 { "Delegatecall" } else { "Call" }, "{name}");
                    let danger = r.fields.iter().find(|f| f.label.en == "Operation").unwrap().danger;
                    assert_eq!(danger, tx.operation == 1, "{name}: a delegatecall is marked");
                } else {
                    assert_eq!(field("Type").as_deref(), Some(t.primary_type()), "{name}");
                    assert_eq!(field("Contract"), contract, "{name}");
                }
            }
            Payload::Message(m) => {
                assert_eq!(m.len() as u64, phone["bytes"].as_u64().unwrap());
                let shown = r.message.as_ref().unwrap();
                assert_eq!(shown.hex, s(&phone["shownAs"]) == "hex", "{name}");
            }
        }
        for t in r.warnings.iter().chain(&r.notices).chain(std::iter::once(&r.title)) {
            assert!(chinese(&t.zh) && !chinese(&t.en), "{name}: {t:?}");
        }
        for f in &r.fields {
            assert!(!f.label.zh.is_empty() && !chinese(&f.label.en), "{name}: {f:?}");
        }

        // what the phone signs and sends back
        let reply = r.sign(&w).unwrap();
        assert_eq!(reply.signature, s(&x["signature"]), "{name}: RFC 6979, the same signature");
        let out = Message::EvmSigned(reply.clone());
        assert_eq!(out.to_json(), s(&x["reply"]), "{name}");
        assert_eq!(out.file_name(), "airkeys-evm-signed.json");
        assert_eq!(Message::parse(out.to_json().as_bytes()).unwrap(), out);
        let sig = unhex(&reply.signature[2..]).unwrap();
        assert_eq!(
            evm_sign::recover(&r.digest, &sig).map(|a| evm::checksum(&a)).as_deref(),
            Some(s(&v["account"]["address"]))
        );
        // low s: at most n / 2
        assert!(
            *hex(&sig[32..64]) <= *"7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0",
            "{name}"
        );
    }
    assert_eq!(safes, 5);
}

#[test]
fn every_refused_request_of_the_vectors() {
    let (v, w) = setup();
    let refused = v["refused"].as_array().unwrap();
    assert!(refused.len() >= 70, "{}", refused.len());
    for x in refused {
        let (name, json) = (s(&x["name"]), s(&x["request"]));
        let parsed = Message::parse(json.as_bytes());
        let e = match s(&x["stage"]) {
            "message" => match parsed {
                Err(e) => e,
                Ok(m) => panic!("{name} ({}): taken: {m:?}", s(&x["why"])),
            },
            "review" => {
                let Ok(Message::EvmSign(r)) = parsed else { panic!("{name}: {parsed:?}") };
                evm_sign::review(&r, &w).expect_err(name)
            }
            other => panic!("{other}"),
        };
        assert!(chinese(&e.zh) && !chinese(&e.en), "{name}: {e:?}");
        eprintln!("{name}: {}", e.en);
    }
}
