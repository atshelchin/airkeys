//! The protections airkeys.app names, as far as this library carries them: what a code holds,
//! and what the phone agrees to sign (transactions it builds; typed data and messages it hashes
//! itself, PROTOCOL §10). The rest are checked on the app's flows
//! (`core/app/tests/flows.rs`, the `protection_*` tests) and by the apps' own checks.

use crate::protocol::{Account, Message, SignRequest};
use crate::{Mnemonic, Network, Wallet, review};
use sha2::{Digest, Sha256};

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const NETWORKS: [Network; 2] = [Network::Bitcoin, Network::Evm];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn wallet() -> (Wallet, String) {
    let seed = Mnemonic::parse(PHRASE).unwrap().seed("").unwrap();
    (Wallet::new(&seed).unwrap(), hex(seed.as_bytes()))
}

fn sign_request(json: String) -> SignRequest {
    match Message::parse(json.as_bytes()).unwrap() {
        Message::Sign(r) => r,
        m => panic!("not a request: {m:?}"),
    }
}

/// Everything secret about account `index`: its private key, and its public key in both forms.
fn secrets(w: &Wallet, network: Network, index: u32) -> (String, String, String) {
    let key = w.key(network, index).unwrap();
    let public = key.verifying_key();
    (
        hex(&key.to_bytes()),
        hex(public.to_sec1_point(true).as_bytes()),
        // the uncompressed point without its 04 prefix, as Ethereum hashes it
        hex(&public.to_sec1_point(false).as_bytes()[1..]),
    )
}

/// The words of the phrase and anything an extended key would be written as.
fn assert_no_phrase_or_extended_key(json: &str, seed: &str) {
    assert!(!json.contains(seed), "the seed");
    assert!(!json.contains("abandon"), "a word of the phrase");
    for prefix in ["xpub", "xprv", "zpub", "zprv", "tpub", "tprv"] {
        assert!(!json.contains(prefix), "an extended key ({prefix})");
    }
}

/// "Readable codes": the accounts code carries addresses and nothing a key could be read from.
#[test]
fn an_accounts_code_carries_no_key_public_or_private() {
    let (w, seed) = wallet();
    let accounts: Vec<Account> = (0..100)
        .flat_map(|index| {
            NETWORKS.map(|network| Account { network, index, address: w.address(network, index).unwrap() })
        })
        .collect();
    let json = Message::Accounts(accounts).to_json().to_lowercase();
    assert_no_phrase_or_extended_key(&json, &seed);
    for index in 0..100 {
        for network in NETWORKS {
            let (private, compressed, uncompressed) = secrets(&w, network, index);
            assert!(!json.contains(&private), "the private key of {network:?} #{index}");
            assert!(!json.contains(&compressed), "the public key of {network:?} #{index}");
            assert!(!json.contains(&uncompressed), "the public key of {network:?} #{index}");
        }
    }
}

/// "Readable codes": a signed reply carries transactions, and no private key; the only public
/// key in it is the spending account's, inside its Bitcoin transaction, as spending requires.
#[test]
fn a_signed_reply_carries_no_private_key() {
    let (w, seed) = wallet();
    let evm0 = w.address(Network::Evm, 0).unwrap();
    let evm = sign_request(format!(
        r#"{{"airkeys":1,"type":"sign","id":"e","network":"evm","chainId":1,"from":{{"index":0,"address":"{evm0}"}},"txs":[{{"to":{{"index":1}},"amount":"1000","nonce":0,"gas":21000,"maxFeePerGas":"1000000000","maxPriorityFeePerGas":"1000000"}}]}}"#
    ));
    let btc0 = w.address(Network::Bitcoin, 0).unwrap();
    let script = crate::bitcoin::parse_address(&btc0).unwrap().script;
    // a previous transaction paying account #0 one coin of 100 000 sat
    let mut prev = vec![2, 0, 0, 0, 1];
    prev.extend_from_slice(&[7; 32]);
    prev.extend_from_slice(&[0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 1]);
    prev.extend_from_slice(&100_000u64.to_le_bytes());
    prev.push(script.len() as u8);
    prev.extend_from_slice(&script);
    prev.extend_from_slice(&[0; 4]);
    let mut txid: [u8; 32] = Sha256::digest(Sha256::digest(&prev)).into();
    txid.reverse();
    let btc = sign_request(format!(
        r#"{{"airkeys":1,"type":"sign","id":"b","network":"bitcoin","from":{{"index":0,"address":"{btc0}"}},"inputs":[{{"txid":"{}","vout":0,"amount":"100000","prevTx":"{}"}}],"outputs":[{{"to":{{"index":1}},"amount":"99000"}}]}}"#,
        hex(&txid),
        hex(&prev)
    ));
    for (request, network) in [(evm, Network::Evm), (btc, Network::Bitcoin)] {
        let signed = review(&request, &w).unwrap().sign(&w).unwrap();
        let json = Message::Signed(signed).to_json().to_lowercase();
        assert_no_phrase_or_extended_key(&json, &seed);
        for index in 0..3 {
            let (private, _, _) = secrets(&w, network, index);
            assert!(!json.contains(&private), "the private key of {network:?} #{index}");
        }
        // other accounts' public keys stay out of it too: #1 is only named, by its address
        let (_, compressed, uncompressed) = secrets(&w, network, 1);
        assert!(!json.contains(&compressed) && !json.contains(&uncompressed), "{network:?} #1");
    }
}

/// "Transactions built by the phone": a transaction request carries no call data, and the phone
/// writes every byte of what it signs: a transfer, or the token's `transfer` call.
#[test]
fn transactions_are_built_by_the_phone() {
    let (w, _) = wallet();
    let evm0 = w.address(Network::Evm, 0).unwrap();
    let tx = |extra: &str| {
        format!(
            r#"{{"airkeys":1,"type":"sign","id":"e","network":"evm","chainId":1,"from":{{"index":0,"address":"{evm0}"}},"txs":[{{"to":{{"address":"0x000000000000000000000000000000000000dEaD"}},"amount":"1000","nonce":0,"gas":60000,"maxFeePerGas":"1000000000","maxPriorityFeePerGas":"1000000"{extra}}}]}}"#
        )
    };
    // call data, by any name, is not part of a transfer
    for field in [r#","data":"0x095ea7b3""#, r#","input":"0x095ea7b3""#, r#","value":"1""#] {
        assert!(Message::parse(tx(field).as_bytes()).is_err(), "{field}");
    }
    // no other kind of signing by these names: typed data and messages are `evm-sign` (§10),
    // and nothing signs a hash or a raw transaction as given
    for kind in
        ["signMessage", "personal_sign", "signTypedData", "eth_sign", "approve", "psbt", "signTransaction"]
    {
        let json = format!(r#"{{"airkeys":1,"type":"{kind}","id":"x"}}"#);
        assert!(Message::parse(json.as_bytes()).is_err(), "{kind}");
    }
    // a token transfer: the phone writes the call itself, transfer(to, amount) and nothing else
    let token = tx(
        r#","token":{"address":"0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48","symbol":"USDC","decimals":6}"#,
    );
    let signed = review(&sign_request(token), &w).unwrap().sign(&w).unwrap();
    let raw = signed.txs[0].raw.to_lowercase();
    let call = format!("a9059cbb{:0>64}{:0>64x}", "000000000000000000000000000000000000dead", 1000u32);
    assert!(raw.contains(&call), "transfer(0x…dEaD, 1000) in {raw}");
    assert!(!raw.contains("095ea7b3"), "no approve");
    // the coin: no call data at all (an empty RLP string, 0x80, after the value)
    let coin = review(&sign_request(tx("")), &w).unwrap().sign(&w).unwrap();
    assert!(!coin.txs[0].raw.to_lowercase().contains("a9059cbb"));
}

const TYPED: &str = r#"{"types":{"EIP712Domain":[{"name":"chainId","type":"uint256"},{"name":"verifyingContract","type":"address"}],"SafeTx":[{"name":"to","type":"address"},{"name":"value","type":"uint256"},{"name":"data","type":"bytes"},{"name":"operation","type":"uint8"},{"name":"safeTxGas","type":"uint256"},{"name":"baseGas","type":"uint256"},{"name":"gasPrice","type":"uint256"},{"name":"gasToken","type":"address"},{"name":"refundReceiver","type":"address"},{"name":"nonce","type":"uint256"}]},"primaryType":"SafeTx","domain":{"chainId":1,"verifyingContract":"0x4F2083f5fBede34C2714aFfb3105539775f7FE64"},"message":{"to":"0x8617E340B3D01FA5F11F306F4090FD50E238070D","value":"1","data":"0x","operation":0,"safeTxGas":"0","baseGas":"0","gasPrice":"0","gasToken":"0x0000000000000000000000000000000000000000","refundReceiver":"0x0000000000000000000000000000000000000000","nonce":0}}"#;

fn evm_sign(w: &Wallet, payload: &str) -> String {
    let from = w.address(Network::Evm, 0).unwrap();
    format!(r#"{{"airkeys":1,"type":"evm-sign","id":"t","from":{{"index":0,"address":"{from}"}},{payload}}}"#)
}

/// "Transactions built by the phone", for what is apart from them (PROTOCOL §10): typed data and
/// messages are hashed by the phone from what it was given. No request names the digest, a hash
/// to sign as it is, or a transaction; the reply's digest is the phone's own.
#[test]
fn nothing_is_signed_as_given() {
    let (w, _) = wallet();
    let digest = format!("0x{}", "11".repeat(32));
    for payload in [
        format!(r#""hash":"{digest}""#),
        format!(r#""digest":"{digest}""#),
        format!(r#""typedData":{TYPED},"digest":"{digest}""#),
        format!(
            r#""typedData":{}"#,
            TYPED.replacen(r#""types""#, &format!(r#""digest":"{digest}","types""#), 1)
        ),
        r#""transaction":"0x02f8""#.to_string(),
        format!(r#""message":"{digest}","typedData":{TYPED}"#),
    ] {
        assert!(Message::parse(evm_sign(&w, &payload).as_bytes()).is_err(), "{payload}");
    }
    // the same typed data, one value changed: another digest, computed by the phone
    let sign = |typed: &str| {
        let Message::EvmSign(r) =
            Message::parse(evm_sign(&w, &format!(r#""typedData":{typed}"#)).as_bytes()).unwrap()
        else {
            panic!()
        };
        crate::evm_sign::review(&r, &w).unwrap().sign(&w).unwrap()
    };
    let (one, two) = (sign(TYPED), sign(&TYPED.replace(r#""value":"1""#, r#""value":"2""#)));
    assert_ne!(one.digest, two.digest);
    assert_ne!(one.signature, two.signature);
}

/// "Readable codes", for a signature: the reply holds the request's id, the account's address,
/// the digest and the signature, and no private key, seed or word of the phrase. (The signature
/// reveals the account's public key, as a transaction does; the phone says so.)
#[test]
fn an_evm_signed_reply_carries_no_private_key() {
    let (w, seed) = wallet();
    let Message::EvmSign(r) =
        Message::parse(evm_sign(&w, &format!(r#""typedData":{TYPED}"#)).as_bytes()).unwrap()
    else {
        panic!()
    };
    let review = crate::evm_sign::review(&r, &w).unwrap();
    assert!(review.notices.iter().any(|n| n.en.contains("reveals the public key of EVM account #0")));
    let json = Message::EvmSigned(review.sign(&w).unwrap()).to_json();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["address", "airkeys", "digest", "id", "signature", "type"]);
    let json = json.to_lowercase();
    assert_no_phrase_or_extended_key(&json, &seed);
    for network in NETWORKS {
        for index in 0..3 {
            let (private, compressed, uncompressed) = secrets(&w, network, index);
            assert!(!json.contains(&private), "the private key of {network:?} #{index}");
            assert!(
                !json.contains(&compressed) && !json.contains(&uncompressed),
                "a public key, written out"
            );
        }
    }
}
