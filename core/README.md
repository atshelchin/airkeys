# core

The Rust code of the Android app. Everything that decides is here: keys, addresses,
transactions, the protocol's checks, which screen comes next and what it says about the wallet
and a request. The Kotlin shell draws it and operates the camera and screen.

```
wallet/    airkeys-wallet: pure functions, no I/O
  keys       BIP-39 (phrase, SeedQR), BIP-32 hardened; Wallet = the two account roots
  amount     decimal amounts as the protocol writes them, and their display
  hash       SHA-256d, HASH160, Keccak-256, hex
  passkey    passkeys for a SignThis page: SLIP-10 P-256 keys from a nickname, authenticatorData,
             ES256 signatures, and the checks of PROTOCOL §9 → an Approval that only it can sign
  bitcoin    P2WPKH accounts, recipient parsing, previous-tx checks, BIP-143 signing
  evm        EIP-55, RLP, EIP-1559 / legacy EIP-155 transactions, ERC-20 transfer
  protocol   the JSON messages of docs/PROTOCOL.md (passkey and evm-sign ones included), strict
  review     every check of PROTOCOL §7 → a Review that only it can sign
  eip712     EIP-712 typed data read strictly (PROTOCOL §10.3) and hashed; JSON that refuses a
             member twice
  evm_sign   typed data and EIP-191 messages for an EVM account: the checks of PROTOCOL §10, what
             the phone shows (a Safe transaction's fields), signing → an EvmSignReview
  registry   registry/networks.json, compiled in
app/       airkeys-app (lib `airkeys`): the Crux app + the runtime the shells call (uniffi)
  app        events → phases → view model; platform requests derived from the phase
  view, ops  what crosses the FFI: screens, actions, requests
  runtime    AirkeysCore: dispatch / scan camera frames / code frames to show (Lumen Code, QR)
  plan       a code's grid for an area, and its frame rate at each speed (Slow, Fast, Ultra)
  sight      where the code is in the camera picture: the outline the scan screen draws
  picture    camera frames read where they lie: the region with the code, scaled
  reading    a Lumen Code transfer from frames: region, scale, skipped codewords, the tip
  camera     what the camera should do while a code is read: exposure, focus, frame rate
bindgen/   the uniffi-bindgen binary (Kotlin)
e2e/       signing and recovery checked against real chain software (Node)
scripts/   build-android.sh
```

Dependencies are few and widely used: RustCrypto (`k256`, `p256`, `sha2`, `sha3`, `hmac`,
`pbkdf2`, `ripemd`), `bs58`, `bech32`, `serde` and `zeroize` in the wallet; `crux_core`, `uniffi`,
`lumen-code` (pinned commit) and `rqrr` (QR reading) in the app.

## Commands

```sh
cargo test --workspace --release
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# the phone's signing path as a command line (reads a sign or evm-sign request on stdin, prints the reply);
# test phrases only — a phrase in an environment variable ends up in shell history
AIRKEYS_PHRASE="…" cargo run --release -p airkeys-wallet --example sign < request.json
AIRKEYS_PHRASE="…" cargo run --release -p airkeys-wallet --example sign -- accounts evm 0 1 2

cargo run --release -p airkeys-wallet --example bench        # keys, review, signing
cargo run --release -p airkeys-app --example scan_bench      # camera-frame decoding, old and new frame sizes
cargo run --release -p airkeys-app --example camera_sim      # a simulated phone camera filming a laptop's code
                                                             # (`torn`: only the K40 upright, every capture torn)
cargo run --release -p airkeys-app --example code_bench      # code frames to show, per speed
# the web app's test vectors (CI checks they match the core)
cargo run -q --release -p airkeys-wallet --example vectors > ../app-web/airkeys.app/src/lib/vectors.json
```

Other `app` examples: `phone` (the app without a phone; films its code for a fake webcam),
`render_code` / `read_screens` (codes to PNG and back), `capacity` (bytes per code frame, each speed's grid and rate).

## End-to-end checks (`e2e/`)

| Script | Against |
|---|---|
| `evm.mjs` | an anvil fork of Ethereum mainnet (`EVM_FORK_URL`, default a public node); needs Foundry |
| `safe.mjs` | the same fork: a 2-of-3 Safe 1.4.1 with the phone's account as an owner executes a call and a delegatecall to MultiSend that the phone signed as typed data (PROTOCOL §10) |
| `bitcoin.mjs` | Bitcoin Core regtest (`BITCOIND=/path/to/bitcoind`) |
| `recovery.mjs` | docs/RECOVERY.md with Bitcoin Core (`BITCOIND`), `cast` and `python3` |

Run them from `core/` with Node 18 or later: `node e2e/evm.mjs`.

## Apps

`scripts/build-android.sh`, run by Gradle, builds the libraries and generates the Kotlin
bindings; see [app-android/README.md](../app-android/README.md).
