//! The protections airkeys.app names, as far as this library carries them: what a code holds,
//! and what the phone agrees to sign. The rest are checked on the app's flows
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

/// "Transfers only": a request carries no call data, and nothing but transfers can be asked.
#[test]
fn only_transfers_can_be_asked() {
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
    // other kinds of signing do not exist in the protocol
    for kind in ["signMessage", "personal_sign", "signTypedData", "eth_sign", "approve", "psbt"] {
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
