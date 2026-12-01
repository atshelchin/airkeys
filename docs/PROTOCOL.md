# Airkeys Protocol v1

How the offline Airkeys phone and the online Airkeys web app talk. Status: **v1, normative.**

The phone holds the keys and never goes online. The web app knows the chains: it reads
balances, builds transfer requests and broadcasts signed transactions. They exchange three
kinds of JSON message over [Lumen Code](https://github.com/atshelchin/lumen-code), the
screen-to-camera transfer: one device shows an animated code, the other films it. With a
SignThis signing page, the phone is also a passkey, in two more messages (§9). And an EVM
account signs typed data or a message for a wallet, such as a Safe transaction it approves as
an owner, in two more (§10).

```
phone ── accounts ──► web        addresses only, never a public key
phone ◄──── sign ──── web        transfers to sign, in readable fields
phone ─── signed ───► web        raw transactions, ready to broadcast

phone ◄──── passkey ──────── page   a hash to sign for a site (§9)
phone ─── passkey-signed ──► page   the passkey's signature

phone ◄──── evm-sign ──────── wallet   typed data or a message, signed blind (§10)
phone ─── evm-signed ───────► wallet   its digest and the signature
```

## 1 · Why this protocol exists

A quantum computer that can break secp256k1 recovers a private key from its **public key**.
Bitcoin (P2WPKH) and Ethereum addresses are hashes of public keys, so a public key is only
revealed when its address first spends. Funds held at an address that
has never spent are out of reach.

Every mainstream way of connecting a cold wallet to a computer gives the computer more
than addresses: Ledger's `getAddress` returns the public key, MetaMask asks Trezor for an
xpub, Keystone syncs xpubs. Airkeys exposes **addresses and nothing else** until you decide
to spend, and keeps the rest of your funds hidden when you do. The one other key it gives out
is a passkey's public key, when you create that passkey for a SignThis page (§9.6); it reveals
nothing about any account. A signature of typed data or a message (§10) reveals the public key
of the account that makes it, as a spend does.

## 2 · Rules every message follows

1. A message is one UTF-8 JSON object sent as a Lumen Code v1 file. The file name is
   `airkeys-<type>.json`. Receivers decide by the content, not the name.
2. Every message starts with `"airkeys": 1` (the protocol version) and `"type"`. A receiver
   rejects any other version.
3. **Money is a decimal string in base units** (satoshi, wei) with no sign,
   no exponent, no leading zeros: `"1500000"`. Counts and indices (index, nonce, vout,
   gas, chain id) are JSON integers.
4. Hex is lowercase without a `0x` prefix. EVM data uses a `0x` prefix: addresses, `raw`
   and `hash`. Addresses use each network's normal text form. Typed data (§10.3) keeps the
   spellings `eth_signTypedData_v4` uses, as that section lists them.
5. Receivers reject unknown fields and wrong types. A message is either valid in full or
   rejected in full. The phone never "repairs" a request.
6. A message is at most 1 MiB.

Any person can check a message with the standard Lumen Code receiver
([recv.html](https://lumencode.awesometools.dev/recv.html)). The JSON is meant to be read:
the phone sends no field that holds a key.

## 3 · Accounts and derivation

One recovery phrase (BIP-39, 12–24 words, optional passphrase) gives each network an
ordered list of accounts `#0, #1, #2, …`. **Every derivation step is hardened.**

| `network` | Path for index *i* | Address |
|---|---|---|
| `bitcoin` | `m/65738275'/84'/0'/0'/0'/i'` | P2WPKH, bech32 `bc1q…` |
| `evm` | `m/65738275'/44'/60'/0'/0'/i'` | `0x…`, EIP-55 checksum. One address for every EVM chain |

*i* is 0 to 2³¹−1. The path of a network and index is fixed by this table, so no message
carries a path. The phone offers accounts #0 to #99 to show and connect; a request may name
any index.

All steps are hardened for two reasons. There is no extended public key that could list
every address. And a child key broken through its exposed public key reveals nothing about
its parent or its siblings. That containment lets "spend from #0, move the rest to #1"
keep #1 safe.

The first step, `65738275'`, is "AIRK" in ASCII decimal codes (as BIP-85 writes "SEED" as
`83696968'`). No standard wallet derives under it. A wallet that imported the same phrase may
have handed out the extended public key of `m/44'/60'/0'` or `m/84'/0'/0'`; neither is an
ancestor of an Airkeys account, so breaking it reaches none of them.

An **account reference** names an address in a message:

```json
{ "address": "bc1q…" }                 // any address
{ "index": 1 }                         // this wallet's account #1; the phone derives the address
{ "index": 1, "address": "bc1q…" }     // both; the phone checks that they match
```

## 4 · `accounts` — phone → web

The phone shares the accounts the person selects: one account number, or all of them (#0 to
#99), on one or both networks.

```json
{
  "airkeys": 1,
  "type": "accounts",
  "accounts": [
    { "network": "bitcoin", "index": 0, "address": "bc1qvuapkt7kdu4vnrfttvzmszuj8cfdnedsch0hy3" },
    { "network": "evm", "index": 0, "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158" }
  ]
}
```

`accounts` holds 1–200 entries. The address in each entry is the only key-related value.
The phone shares accounts a page at a time: #0 to #99, #100 to #199 and so on, up to #9999.
A page on both networks makes a 17 KB message (about 9 KB compressed), which the code carries
in several frames.
(The examples in this document use the accounts of the test phrase
`abandon abandon … abandon about`.)

## 5 · `sign` — web → phone

One request spends from one account on one network:

```json
{
  "airkeys": 1,
  "type": "sign",
  "id": "c0ffee01",
  "network": "evm",
  "from": { "index": 0, "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158" },
  …network fields…
}
```

- `id`: 1–64 characters `[A-Za-z0-9_-]`. It is chosen by the web and returned in `signed`.
- `from`: `index` and `address`, both required. If the derived address is different, the
  phone refuses: the request is for another wallet or another passphrase.

The phone **builds every byte it signs** from these fields. A request cannot carry raw
transaction bytes, calldata, scripts or instructions, so the phone can sign only transfers.
What the phone shows is what it signs. Two kinds of signing are apart, and the phone says so:
a passkey request (§9), a hash it cannot read signed with a key of its own that no account
uses; and typed data or a message (§10), which an EVM account signs without the phone reading
what it does. Neither is a transaction.

### 5.1 · Bitcoin

```json
{
  "airkeys": 1, "type": "sign", "id": "c0ffee02",
  "network": "bitcoin",
  "from": { "index": 0, "address": "bc1qvuapkt7kdu4vnrfttvzmszuj8cfdnedsch0hy3" },
  "inputs": [
    { "txid": "8c14…", "vout": 1, "amount": "150000", "prevTx": "02000000000101…" }
  ],
  "outputs": [
    { "to": { "address": "bc1p…" }, "amount": "50000" },
    { "to": { "index": 1 }, "amount": "98590" }
  ]
}
```

- `inputs` (1–200): coins of `from`. `prevTx` is the whole previous transaction in hex. The
  phone checks that its txid is `txid` and that output `vout` pays exactly `amount` to the
  script of `from`. The full previous transaction stops the segwit-v0 fee attack: without
  it, an input amount is only a claim.
- `outputs` (1–16): `to` is any mainnet P2PKH, P2SH, P2WPKH, P2WSH or P2TR address, or an
  account of this wallet (change). At most one output may return change to `from` itself,
  named by `{ "index": from.index }` or by its address as §3 writes it: a wallet kept as a plain
  cold wallet keeps its coins on one account. The phone names it as change back to this
  account; the coins then sit at an address whose key the spend reveals, which the review
  says. `from` in any other spelling (upper case, the legacy or nested form of its key) is
  refused. Each amount must meet the dust limit:
  294 sat for P2WPKH, 330 for P2WSH or P2TR, 540 for P2SH, 546 for P2PKH.
- The fee is the inputs minus the outputs. It must be positive.
- The phone fixes everything else: version 2, lock time 0, sequence `0xfffffffd`
  (replaceable), outputs in request order, and `SIGHASH_ALL` signatures under BIP-143.

### 5.2 · EVM

```json
{
  "airkeys": 1, "type": "sign", "id": "c0ffee03",
  "network": "evm",
  "chainId": 1,
  "from": { "index": 0, "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158" },
  "txs": [
    {
      "to": { "address": "0x8617E340B3D01FA5F11F306F4090FD50E238070D" },
      "amount": "100000000",
      "token": { "address": "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48", "symbol": "USDC", "decimals": 6 },
      "nonce": 7, "gas": 65000,
      "maxFeePerGas": "30000000000", "maxPriorityFeePerGas": "1000000000"
    },
    {
      "to": { "index": 1 },
      "amount": "480000000000000000",
      "nonce": 8, "gas": 21000,
      "maxFeePerGas": "30000000000", "maxPriorityFeePerGas": "30000000000"
    }
  ]
}
```

- `chainId` binds every transaction to one chain (EIP-155).
- `txs` (1–16): each element is one transaction that makes one transfer. `nonce`s are
  consecutive in list order.
- Without `token`, the transaction sends the native coin. With `token`, it calls
  `transfer(to, amount)` on `token.address`: value 0, data `a9059cbb ‖ to ‖ amount`
  (ABI-encoded, 32 bytes each).
- Fees use EIP-1559 (`maxFeePerGas` and `maxPriorityFeePerGas`, with
  `maxPriorityFeePerGas ≤ maxFeePerGas`, type-2 transaction), or the legacy `gasPrice`
  (EIP-155 transaction). A transaction uses one of the two forms. Access lists are always
  empty.

### 5.3 · Tokens

A `token` names its ERC-20 contract with `address`, plus `symbol` and `decimals`. The phone holds a list of well-known tokens: [`registry/networks.json`](../registry/networks.json).

- A listed token must match the list exactly, or the phone refuses the request.
- An unlisted token is signed only after the person sees a warning that names the
  contract and says that the symbol and decimals come from the web app.

## 6 · `signed` — phone → web

```json
{
  "airkeys": 1,
  "type": "signed",
  "id": "c0ffee03",
  "network": "evm",
  "txs": [
    { "hash": "0x5c50…", "raw": "0x02f8b1…" },
    { "hash": "0x9e1d…", "raw": "0x02f872…" }
  ],
  "accounts": [ { "network": "evm", "index": 1, "address": "0xEA373B5359e70C7fE76d048fdfe435f6b910Ccd8" } ]
}
```

- `txs` lists the signed transactions in request order. Bitcoin has exactly one.
- `accounts` lists every account that the request named by `index` alone, so the web can
  track the account that now holds the change. It is left out when the list is empty.

| `network` | `hash` | `raw` | Broadcast with |
|---|---|---|---|
| `bitcoin` | txid (hex, display order) | transaction hex, with witness | `POST /tx` (Esplora) |
| `evm` | `0x` + Keccak-256 of `raw` | `0x` + typed or legacy transaction | `eth_sendRawTransaction` |

Signatures are deterministic (RFC 6979, low *s*): the same request always gives the same
`signed` message.

The signatures in `signed` reveal the public key of `from` to anyone who has the message,
just as broadcasting does. Airkeys says this on the phone before you sign.

## 7 · What the phone checks before it shows a request

The phone refuses a request when any of these is false:

1. The JSON is valid under §2 and §5, and every address parses for its network
   (EIP-55 checksums must be correct when mixed case is used). Addresses longer than 90
   characters and amounts longer than 78 digits are refused before they are read.
2. `from.address` is the address that the phone derives for `from.index`, spelled exactly as
   §3 writes it (checksummed EVM, lowercase bech32).
3. Every `{ "index", "address" }` reference matches the derivation, spelled the same way.
4. No transfer pays `from`, however it is written: an EVM address in any case; a Bitcoin
   address in any case, or as the legacy (P2PKH) or nested (P2SH-P2WPKH) form of the same key.
   The one exception is a Bitcoin output returning change to `from`, written as §5.1 allows,
   at most once.
5. Bitcoin: each `prevTx` has the stated txid and pays `amount` to `from`; every output meets
   the dust limit; the fee is positive.
6. EVM: every amount is above zero; every gas limit is at least 21 000; nonces are consecutive
   (and do not wrap); `maxPriorityFeePerGas ≤ maxFeePerGas`.
7. Listed tokens match the list (§5.3). Any token's symbol is 1–16 printable ASCII
   characters and its decimals at most 36.

The phone shows these as warnings, and the person can still sign:

- an unlisted token, or an EVM chain that is not in the list (only its chain id is shown);
- a listed test network (Sepolia) is labelled "Testnet": its coins have no value;
- a Bitcoin fee above 5 % of what is paid to others (change excluded; of everything when it
  all stays in the wallet), or above 1 000 sat/vB;
- an EVM maximum fee above 5 % of the native coin paid to others, or a price per gas above
  1 000 gwei on any chain (moves to the wallet's own accounts are not a payment);
- the public key of `from` becomes known when this transaction is broadcast.

The phone always shows the network, the chain, every recipient, every amount and the
maximum fee.

## 8 · Versioning

`"airkeys": 1` is the version. Receivers reject unknown fields (§2), so a new field, like
any change an old receiver would misunderstand, needs a new version number.

A new message type is not misunderstood: an older receiver refuses it as an unknown type. The
passkey messages of §9 and the messages of §10 were added to version 1 that way; every message
of §4–§6 is read and answered as before.

The flags and the AAGUID inside a passkey reply's `authenticatorData` (§9.3) changed within
version 1 too: the message, its fields and their lengths are the same, and a SignThis page
reads it as before. What changed is what the reply tells the relying party behind the page:
that the passkey is backed up, and that Airkeys made it.

## 9 · Passkeys — SignThis page ↔ phone

To a SignThis signing page, Airkeys is a **security key**, like a YubiKey. Only the wire is
different: Lumen Code, both ways, instead of USB or NFC.

| WebAuthn role | With a YubiKey | With Airkeys |
|---|---|---|
| Client: builds `clientDataJSON`, shows what it means | The browser | The SignThis page |
| Authenticator: holds the key, builds `authenticatorData`, signs | The YubiKey | The phone |
| Transport | USB, NFC | Lumen Code, both ways |

**The phone signs a hash it cannot read.** What is signed is decided and shown by the page; the
phone keeps the key off the network and shows which site and which passkey sign. This is the
exception to §5's rule: the safety of what is signed comes from the SignThis page the person is
looking at, so that page must be a version they trust.

Every use is two scans: the phone films the page's `passkey` message, the person compares a line
and holds to sign, and the page films the phone's `passkey-signed` reply. This section holds all
that the phone does, and all it may assume about the page (§9.7). What the page checks in a reply
and how it answers its requester are the page's own rules, in the SignThis specification.

The test vectors of this section are
[`core/wallet/tests/data/signthis-airkeys-vectors.json`](../core/wallet/tests/data/signthis-airkeys-vectors.json):
the keys of six nicknames, nineteen texts that are not nicknames, what a field folds, and four
whole exchanges with a SignThis page, every byte of each. They are Airkeys' own; other
implementations, SignThis among them, copy them from here.

### 9.1 · The key

A passkey is computed, never stored: from the seed of §3 (BIP-39: the phrase NFKD-normalised,
the optional passphrase) and a **nickname**, so the same phrase, passphrase and nickname always
give the same key.

- The nickname: 1–32 characters, each `a`–`z` or `0`–`9`. Nothing is normalised, trimmed or
  mapped: any other character (a capital, a space, a hyphen, an accent, a look-alike from another
  script, a control character) makes the text not a nickname, and it is refused. A nickname field
  turns typed `A`–`Z` into `a`–`z`, and nothing else. So a nickname is spelled one way on every
  keyboard and hides no character.
- `h` = SHA-256 of the nickname's ASCII bytes.
- Path: `m/65738275'/8075'/7'/a'/b'/c'/d'`, under SLIP-10 for the curve `nist256p1` (P-256),
  every step hardened, with SLIP-10's own retries. `8075` is "PK"; `7` is the COSE algorithm −7
  (ES256) without its sign; `a b c d` are the first four 32-bit big-endian words of `h`, each
  with its top bit cleared.
- **Credential id**: `0007 ‖ h[0..16]`, 18 bytes: the algorithm's number in 2 bytes, then the
  start of `h`. It holds the whole path, so the phone computes the key from the id alone.
- **Mark**: `h[0..4]` in hex, the same for the same nickname. The page shows it too.

| Nickname (test phrase) | Path | Credential id | Mark |
|---|---|---|---|
| `alice` | `m/65738275'/8075'/7'/735577801'/2131624111'/438289202'/262628265'` | `00072bd806c97f0e00af1a1fc3328fa763a9` | `2bd806c9` |

The rpId is not part of the path: one nickname is one key on every site, and two sites given
the same nickname can tell. ES256 is the only algorithm of version 1; another would get its own
number in the path and in the credential id, and its own rule from path to key, and no existing
key would change. The phone stores no nickname, no key and no list.

### 9.2 · `passkey` — page → phone

```json
{ "airkeys": 1, "type": "passkey", "id": "aa85ea139f774c9c909ba27716dfa8fe", "method": "get",
  "rpId": "example.com", "clientDataHash": "f86398f8…d049ef74",
  "credentials": ["00072bd806c97f0e00af1a1fc3328fa763a9"] }

{ "airkeys": 1, "type": "passkey", "id": "57a1cc4025e1527a40ab249344304872", "method": "create",
  "rpId": "example.com", "clientDataHash": "68b1b11f…9214beee", "name": "Dev Alice", "algs": [-7] }
```

| Field | Meaning |
|---|---|
| `id` | As in §5; returned in the reply |
| `method` | `get` (sign with a passkey) or `create` (make one) |
| `rpId` | The site, as the page states it. 1–253 bytes |
| `clientDataHash` | SHA-256 of the `clientDataJSON` the page built (§9.7), 32 bytes |
| `credentials` | `get` only, may be absent: 1–16 credential ids that may answer. Absent: any passkey |
| `name` | `create` only, required: the name the requester suggests, any text of 1–64 bytes. It may not be a nickname; the key comes from what the person types |
| `algs` | `create` only, required: 1–16 COSE algorithm numbers (32-bit integers), the requester's order. The phone answers with the first it has: in version 1, −7 |

One message has the fields of one method: a field of the other method, a field set to `null` or
an unknown field is refused. The file is `airkeys-passkey.json`.

### 9.3 · `passkey-signed` — phone → page

```json
{ "airkeys": 1, "type": "passkey-signed", "id": "aa85ea139f774c9c909ba27716dfa8fe",
  "credentialId": "00072bd806c97f0e00af1a1fc3328fa763a9",
  "authenticatorData": "a379a6f6…0500000000", "signature": "304402200eeda9…f4392877" }
```

| Field | Meaning |
|---|---|
| `id` | The request's |
| `credentialId` | The passkey that signed, 18 bytes |
| `alg` | `create` only: `-7` |
| `publicKey` | `create` only: the new key as SubjectPublicKeyInfo (DER, 91 bytes), what WebAuthn's `getPublicKey()` returns |
| `authenticatorData` | Below |
| `signature` | Below, DER |

`authenticatorData` is `SHA-256(rpId) ‖ flags ‖ 00000000`; the counter is always zero.

| Method | Flags | Then | Length |
|---|---|---|---|
| `get` | `1d`: user present (`01`), user verified (`04`), backup eligible (`08`), backed up (`10`) | nothing | 37 bytes |
| `create` | `5d`: the same, and attested credential data (`40`) | the AAGUID `64f0777af0b64091890cdfa2058e27b6` (16 bytes), `0012`, the credential id, the COSE key | 150 bytes |

The flags are WebAuthn's (Level 3, §6.1): bit 0 UP, bit 2 UV, bit 3 BE, bit 4 BS, bit 6 AT. Every
Airkeys passkey is backup eligible from its `create` on, and every reply says it is backed up;
the phone never sets BS without BE, which WebAuthn forbids (§6.1.3).

**What "backed up" means.** A passkey is computed from the recovery phrase, the passphrase and
the nickname (§9.1), and the phone keeps none of them: the phrase is typed in or scanned each
time the wallet opens, and is gone when it closes. The same phrase, passphrase and nickname give
the same passkey on any phone, so losing the phone loses no passkey. That is what BE and BS
say. It is Airkeys' own statement, and it holds only if the person has kept the phrase, and the
passphrase if there is one, somewhere safe: Airkeys cannot know that, and nothing in this
protocol can prove it to a relying party. (WebAuthn asks an authenticator not to set BS when it
is unsure of the backup; for Airkeys the phrase *is* the passkey's only copy, and the phone is
never one.) A relying party that needs to know whether a person can recover their passkey must
ask the person, not the flags.

**The AAGUID** `64f0777a-f0b6-4091-890c-dfa2058e27b6` names Airkeys: the same on every phone and
for every passkey, as WebAuthn asks of one kind of authenticator (§6). It is a name, not a
proof. The attestation is self attestation (below): it proves the key, not the device, so
anything can send this AAGUID. A relying party may use it to show "Airkeys" beside a passkey,
never to trust one.

**Passkeys made before these flags.** Airkeys keeps no record of a passkey: its credential id is
computed from the nickname, so no phone can tell when, or by which version, a passkey was
registered. Passkey mode is in no release yet; development builds before this rule answered
`45` and `05` with a zero AAGUID. From this rule on every reply carries the flags above, also for
a passkey registered with the old ones, whose BE therefore changes, which WebAuthn says an
authenticator must not do. A relying party that stored BE at registration may refuse such a
passkey (WebAuthn §7.2: "If credentialRecord.backupEligible is not set, verify that currentBe is
not set"); it needs the passkey registered again (the same nickname gives the same credential
id, so it removes its old record first, or the person picks another nickname). A relying party
that does not compare BE, which WebAuthn leaves to it, sees no difference but the flags.
Telling old registrations from new ones would take a record of them, or a second credential id
for the same nickname, and a `get` that names no credential id would still not know which to
answer; Airkeys keeps one passkey per nickname and no record.

The COSE key is `{1: 2, 3: -7, -1: 1, -2: x, -3: y}` (EC2, ES256, P-256), 77 bytes:
`a5010203262001215820 ‖ x ‖ 225820 ‖ y`, with `x` and `y` 32 bytes each. The SubjectPublicKeyInfo
is `3059301306072a8648ce3d020106082a8648ce3d030107034200 ‖ 04 ‖ x ‖ y`.

`signature`: ECDSA on P-256 over SHA-256 of `authenticatorData ‖ clientDataHash`; the nonce by
RFC 6979, then *s* replaced by *n* − *s* when it is the larger; DER (70 to 72 bytes). For
`create` the new key signs (self attestation): it proves the key, and covers the `create`
challenge.

The same request and nickname always give the same reply. The file is
`airkeys-passkey-signed.json`.

### 9.4 · What the person does

The phone shows "Sign with a passkey" or "Create a passkey", and the line to compare:
`rpId · mark · the first 8 hex digits of clientDataHash`. The mark stands as `········` until a
nickname is typed. The phone says that it signs something it cannot read, trusting the page as a
security key does. The page shows the site and the digits too, and the mark when it names one
passkey: `rpId · mark · digits` then, `rpId · digits` otherwise.

| The request | On the phone |
|---|---|
| Names one credential id | Nothing to type. Hold to sign |
| Names none, or several | Type the nickname, shown in clear. With several, the phone refuses a nickname that gives none of them |
| `create` | Type the nickname twice. Nothing is filled in. `name`, with `A`–`Z` turned into `a`–`z`, is compared with what is typed: the same, another valid nickname (the phone says both are valid and are different passkeys), or not a nickname at all (the phone says the site suggested a name that cannot be used as typed). The person chooses, then holds to create the passkey |

A mistyped nickname gives another valid key. With no credential id named the phone cannot tell:
the person recognises the mark, and the requester finds no account.

### 9.5 · What the phone checks before it shows a request

1. The JSON is valid under §2 and §9.2.
2. `rpId` is a domain name: labels of lowercase ASCII letters, digits and hyphens, 1–63
   characters, not starting or ending with a hyphen, the last not all digits (no IP address).
3. `clientDataHash` is 32 bytes.
4. `get`: every credential id is 18 bytes, none appears twice, and at least one names an
   algorithm this phone has (ES256). An 18-byte id of another algorithm is not refused; it
   cannot answer.
5. `create`: `algs` contains −7.

### 9.6 · What a passkey reveals

A `create` reply gives the page that passkey's public key; that is what creating it means. The
key is on a hardened path of its own under `8075'`: its public key, even its private key,
reveals nothing about any other passkey or any account. A `get` reply carries no key. No reply
carries anything of a Bitcoin or EVM account, and a P-256 key cannot sign their transactions.
A passkey can still control value elsewhere (a smart account that accepts it as a signer); what
it signs there is what the SignThis page showed.

### 9.7 · What the phone may assume about the page

The phone checks none of this; it receives only a hash. A SignThis page:

- builds `clientDataJSON` exactly as a browser does, and nothing else:
  `{"type":"webauthn.get","challenge":"…","origin":"…","crossOrigin":false}`, with `webauthn.create`
  for `create`. These four members in this order, no `topOrigin`; `challenge` in base64url
  without padding; `origin` the page's own. Strings are escaped as WebAuthn's CCDToString does:
  `"` and `\` with a backslash, each code point below U+0020 as `\u00xx`, nothing else.
  `clientDataHash` is SHA-256 of these UTF-8 bytes;
- sends its own request's id (16 random bytes) as `id`, in hex without `0x`;
- sends as `rpId` the rpId it signs for;
- in a `get`, sends only the requester's credential ids of 18 bytes, each once, and does not
  offer Airkeys when the requester names credentials and none is 18 bytes;
- in a `create`, sends the requester's `name` (1–64 bytes, no NUL) and `algs` unchanged (`[-7]`
  when the requester gives none). It sends no list of passkeys to exclude: when the requester
  already has the passkey that answers, the page refuses the reply itself.

The page passes what the phone signed to its requester as a browser passes what a security key
sends (for `create`, inside a `packed` attestation object); the requester verifies the
signature.

### 9.8 · Unlike a browser passkey

| | A browser passkey | An Airkeys passkey |
|---|---|---|
| `create` twice with the same nickname | Two different keys | The same key |
| Kept on the device | The key | Nothing: the phrase is in memory while the wallet is open |
| Found without a credential id | The device lists what it keeps | The person types the nickname |
| The rpId | Checked by the browser against the page's origin | Stated by the page, shown by the phone |
| Attestation | The authenticator maker's | Self attestation: proves the key, not the device |
| AAGUID | The maker's, or zero | Airkeys' own, `64f0777a-…`: a name, not a proof |
| Backed up (BE, BS) | A synced passkey: yes. A security key: no | Yes: the phrase is its copy, if the person kept it (§9.3) |
| User handle | Returned | None |
| Signature counter | May count | Always 0 |
| Algorithms | The platform's | ES256 in version 1 |

### 9.9 · What to know before using one

- **One nickname is one key on every site.** The rpId is not in the path. A signature is still
  bound to one site through `authenticatorData`, but two sites given the same nickname can see
  that it is the same key.
- **A false page can name any site.** No browser checks the rpId for the phone. A page the
  person films can ask for a signature for any site; the phone only shows it. Read the site on
  the phone, and use a SignThis page you trust.
- **A nickname can be guessed.** The credential id and the mark are a hash of the nickname, so
  someone who guesses it can compute both. That gives no access to the key, which needs the
  recovery phrase.

## 10 · Typed data and messages — wallet ↔ phone

Besides the transfers it builds (§5), an EVM account of the phone signs **EIP-712 typed data**
and **EIP-191 personal messages** for a wallet. This is how an Airkeys account is an owner of a
Safe multisig: an owner approves a Safe transaction by signing its `SafeTx`.

**This is blind signing.** The phone computes the digest itself, from the data it is given, and
shows what the data's own fields say; it cannot tell what the signature does (what a Safe
transaction's `data` calls, what a permit allows, where a login leads). Reading that is left to
an explainer, [Elume](https://elume.dev), which films the same code and shows the same digits, as
passkey mode (§9) leaves it to the SignThis page. There is no signing of a bare hash
(`eth_sign`), and no transaction with calldata: the phone hashes everything it signs here
itself, and builds every transaction it signs (§5).

The test vectors of this section are
[`core/wallet/tests/data/evm-sign-vectors.json`](../core/wallet/tests/data/evm-sign-vectors.json):
sixteen requests (EIP-712's own example, five Safe transactions on two chains, a permit, nested
structs and arrays, integer spellings at their limits, an empty domain, four messages) with their
digests, signatures and replies, every byte of each, and seventy-two requests the phone refuses.
They are Airkeys' own; other implementations, Elume among them, copy them from here.

### 10.1 · `evm-sign` — wallet → phone

```json
{ "airkeys": 1, "type": "evm-sign", "id": "safeTokenTransfer",
  "from": { "index": 0, "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158" },
  "typedData": {
    "types": {
      "EIP712Domain": [ { "name": "chainId", "type": "uint256" }, { "name": "verifyingContract", "type": "address" } ],
      "SafeTx": [ { "name": "to", "type": "address" }, { "name": "value", "type": "uint256" }, … ] },
    "primaryType": "SafeTx",
    "domain": { "chainId": 1, "verifyingContract": "0x4F2083f5fBede34C2714aFfb3105539775f7FE64" },
    "message": { "to": "0xA0b86991c6218b36c1d19D4a2e9Eb0cE3606eB48", "value": "0", "data": "0xa9059cbb…05f5e100",
                 "operation": 0, "safeTxGas": "0", "baseGas": "0", "gasPrice": "0", "nonce": 7, … } } }

{ "airkeys": 1, "type": "evm-sign", "id": "messageText",
  "from": { "index": 0, "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158" },
  "message": "0x48656c6c6f2066726f6d204169726b657973" }
```

| Field | Meaning |
|---|---|
| `id` | As in §5; returned in the reply |
| `from` | As in §5: `index` and `address`, both required. The phone refuses an address that is not the one it derives for `index`, spelled as §3 writes it |
| `typedData` | EIP-712 typed data as `eth_signTypedData_v4` takes it, read as §10.3 says |
| `message` | An EIP-191 personal message (`personal_sign`): `0x` and its bytes in lowercase hex, at least one |

A request has exactly one of `typedData` and `message`, and nothing else: an unknown field (a
`hash` to sign as it is, a `digest`, a `transaction`), a field set to `null`, or an object that has
a member twice anywhere in the message is refused. (A JSON reader that keeps the last of two
members would read another request than one that keeps the first.) The file is
`airkeys-evm-sign.json`.

### 10.2 · `evm-signed` — phone → wallet

```json
{ "airkeys": 1, "type": "evm-signed", "id": "safeTokenTransfer",
  "address": "0xF23521DE6e2B111B384c1308b3c59Acc7Bf5e158",
  "digest": "0x795ac3d267f0ba3277ca5358234e5942ab5fb7db614cc11b5389c078840cbbb7",
  "signature": "0x1590776357a2dba9f1187c3dad42bef1e7bd1fe6e74f76c95e7e9e2bfe1e50021e5dbf6061d295a86cf110f96610edc79a8f7e2ad2c3f2faccfaaf0e89d85be91c" }
```

| Field | Meaning |
|---|---|
| `id` | The request's |
| `address` | The account that signed, as §3 writes it |
| `digest` | What was signed, 32 bytes: computed by the phone from the data (§10.3, §10.4), never taken from the request |
| `signature` | 65 bytes, `r ‖ s ‖ v` with `v` 27 or 28: ECDSA on secp256k1 over `digest`, the nonce by RFC 6979, *s* at most *n*/2 |

The same request always gives the same reply. The file is `airkeys-evm-signed.json`. A wallet
checks that `id` is its request's, that `digest` is what it computed itself, and that the
signature recovers to `address`.

For a Safe, a signature over its `SafeTx` under the domain `{ chainId, verifyingContract: <the
Safe> }` is what `checkNSignatures` accepts from an owner that is an account (an EOA), and
`digest` is the `safeTxHash`.

### 10.3 · Typed data

`typedData` has exactly `types`, `primaryType`, `domain` and `message`.

- **`types`** holds 1 to 64 structs, each a list of at most 128 members `{ "name": …, "type": … }`,
  with nothing else in a member. A struct's name and a member's name are 1 to 64 characters
  `[A-Za-z_$][A-Za-z0-9_$]*`. A struct may not take the name of an atomic type, or a name that
  reads as a type with a size (`uint`, `uint7`, `int`, `bytes0`, `byte`, `fixed`, `ufixed128x18`,
  `function`). A member's name appears once in its struct.
- **A member's type** is an atomic type or another struct of `types`, then any array dimensions:
  `[]` (any length) or `[k]` (exactly *k* elements, *k* from 1, no leading zero), with no space
  anywhere. The atomic types are `bool`, `address`, `string`, `bytes`, `bytes1` to `bytes32`, and
  `uint8` to `uint256` and `int8` to `int256` in steps of 8. A type that is none of these does not
  resolve, and the request is refused (`uint`, `uint7`, `bytes33`, `address[0]`, `address `, a
  misspelt struct).
- **`EIP712Domain`** is taken from `types`, as given, and must be there. It lists EIP-712's domain
  members, any of them, each at most once, in EIP-712's order and with its type: `name` (`string`),
  `version` (`string`), `chainId` (`uint256`), `verifyingContract` (`address`), `salt` (`bytes32`).
  So every implementation computes the same domain type, those that derive it from `domain`
  included. No struct contains `EIP712Domain`.
- **`primaryType`** names a struct of `types` other than `EIP712Domain`.
- Every struct but `EIP712Domain` is part of the message: it is reached from `primaryType`. No
  struct contains itself, directly or through others: EIP-712 allows recursive types, Airkeys
  refuses them. The message nests at most **16** deep, the primary type counting one and each
  struct and each array dimension within it one more.
- **`domain`** has exactly the members of `EIP712Domain`, **`message`** exactly those of the
  primary type, and every struct within them exactly its own: none missing, none other.

Each value is read one way, by its type:

| Type | Accepted | Refused |
|---|---|---|
| `uintN`, `intN` | A JSON integer from −(2⁵³ − 1) to 2⁵³ − 1. A string of decimal digits with no leading zero, and a `-` for `intN` only: `"0"`, `"-5"`, `"115792089…639935"`. A string `0x` and 1 to 64 hex digits of either case, leading zeros allowed, never negative: `"0xff"`, `"0x0001"`. Within the type: 0 to 2ᴺ − 1, or −2ᴺ⁻¹ to 2ᴺ⁻¹ − 1 | A fraction or an exponent, as a number or a string (`1.0`, `1.5`, `1e3`, `"1e18"`, `"1.0"`); `-0` and `"-0"`; `+`, a space, a leading zero in decimal; a JSON number past 2⁵³ − 1 (write it as a string); `"0x"`, `"-0x1"`, more than 78 decimal or 64 hex digits; a value out of range; anything but a number or a string |
| `bool` | `true`, `false` | `"true"`, `1` |
| `address` | `0x` and 40 hex digits, in lower case or with its correct EIP-55 checksum | Capitals throughout (no checksum, and viem refuses them); a wrong checksum; 19 or 21 bytes; a number |
| `bytesN` | `0x` and exactly 2N hex digits, either case | Any other length |
| `bytes` | `0x` and an even number of hex digits, either case; `"0x"` is empty | No `0x`; an odd number of digits |
| `string` | Any JSON string, hashed as its UTF-8 bytes, unchanged | A string with half of a UTF-16 pair (`"\ud800"`) |
| `T[]`, `T[k]` | A JSON array, of exactly *k* elements for `T[k]` | An object, a string, another length |
| a struct | A JSON object with exactly its members | Anything else |

`null` is a value of no type. A request is valid in full or refused in full, and at most 1 MiB
(§2.6).

The digest is EIP-712's: `keccak256(0x19 ‖ 0x01 ‖ hashStruct(EIP712Domain, domain) ‖
hashStruct(primaryType, message))`, where `encodeType` lists a struct, then every struct it
references, each once, sorted by name; an array is encoded as the hash of its elements'
encodings, `string` and `bytes` as the hash of their contents. For every vector it equals what
viem's `hashTypedData`, ethers' `TypedDataEncoder.hash`, SignThis's core and Foundry's `cast`
compute.

### 10.4 · Messages

For `message` the digest is EIP-191's, version `0x45` (`personal_sign`): `keccak256("\x19Ethereum
Signed Message:\n" ‖ the length in decimal ‖ the bytes)`.

### 10.5 · What the person does

The phone and the wallet show **the digits to compare**: the first 4 bytes of `digest`, as 8
lowercase hex digits (`795ac3d2`). Elume, filming the same code, shows them too. The phone says
that it cannot read what the signature does, and that Elume reads this same code and must show
the same digits. Then:

| The request | On the phone |
|---|---|
| Any | The account that signs (index and address), the digits large, the whole digest under Details |
| A Safe transaction: the primary type's `encodeType` is exactly `SafeTx(address to,uint256 value,bytes data,uint8 operation,uint256 safeTxGas,uint256 baseGas,uint256 gasPrice,address gasToken,address refundReceiver,uint256 nonce)`, the domain's `EIP712Domain(uint256 chainId,address verifyingContract)` | "Safe transaction": the Safe (`verifyingContract`, whole), the network, `to` (whole), `value` in the chain's coin, `operation` (call; or delegatecall, marked and warned of), and the length of `data`, which the phone does not decode. A gas refund (`gasPrice` above 0) is warned of, and a call to the Safe itself named |
| Other typed data | "Typed data": `primaryType`, the domain's `name`, its `chainId` and `verifyingContract` (whole) |
| A message | "Message": its text when it is UTF-8 with no control character but a line break, a tab or a carriage return, every invisible character written out (`⟨U+200B⟩`); hex otherwise |

`chainId` is shown with the network's name when the registry lists it: "Ethereum · chain 1". The
phone warns of typed data whose domain names no chain (the signature may be accepted on every
chain) and of a chain it does not list, and labels a test network. A type named `SafeTx` that is
not Safe's type, or a `SafeTx` under an older Safe's domain (without `chainId`), is shown as typed
data.

The person compares the digits and holds to sign; the reply is shown as a code.

### 10.6 · What the phone checks before it shows a request

1. The JSON is valid under §2, §10.1 and §10.3.
2. `from.address` is the address the phone derives for `from.index`, spelled exactly as §3
   writes it.

### 10.7 · What a signature reveals

A signature reveals the public key of the account that makes it, as a transaction does: anyone
who has the reply can compute it. The phone says so before signing. An account kept only to own a
Safe holds nothing to lose by it; the Safe's funds stay behind its threshold.
