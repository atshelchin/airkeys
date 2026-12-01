# Airkeys design

Why Airkeys works as it does, and what is and is not verified. The wire format is in
[PROTOCOL.md](PROTOCOL.md); recovery without Airkeys is in [RECOVERY.md](RECOVERY.md).

## Goal and threat model

Airkeys protects Bitcoin and Ethereum-family funds held for the long term ("bunker mode")
against:

| Adversary | What Airkeys does |
|---|---|
| A **future quantum computer** that derives private keys from public keys | Reveals no public key before an account spends; keeps account keys independent (hardened derivation); by default moves what stays behind to a fresh account. |
| A **compromised online computer** (the web app, its browser, its endpoints) | It sees only addresses and can only propose transfers: the phone builds and checks every byte, and shows recipient, amount, chain and fee before you hold to sign. It can also ask an EVM account to sign typed data or a message, which the phone signs only on a screen of its own that says it cannot read them. |
| A **thief of the phone** | Nothing is stored. While the wallet is open, in the background too, the phrase is in memory, guarded only by the lock screen: close the wallet when done. |
| **Network exposure of the signing phone** | The app refuses to work while Wi-Fi, Bluetooth or mobile data is on. The Android app has no internet permission. |
| **A false SignThis page** asking a passkey to sign ([Passkeys](#passkeys-for-a-signthis-page)) | Little: the phone signs a hash it cannot read, for whatever site the page names. It keeps the key offline and shows the site and the start of the hash, as the true page does, and the passkey's mark. |
| **A false wallet** asking an EVM account to sign typed data or a message ([Typed data and messages](#typed-data-and-messages-signed-blind)) | Little more than a SignThis page can: the phone signs what it cannot read. It computes the digest itself and shows its first 8 hex digits, which Elume shows for the same code, and the data's own fields: a Safe transaction's Safe, `to`, `value` and `operation`, a delegatecall marked. |

Out of scope: a compromised phone operating system (it sees the phrase as it is typed); signing
without reading the review; a quantum attack on a transaction in the mempool (its key is public
once broadcast); privacy from the web app's endpoints ([Many accounts](#many-accounts-in-the-web-app));
what a SignThis page asks a passkey to sign; what typed data or a message signed blind does.

## Decisions

### Two networks
Bitcoin (native SegWit) and EVM chains with ERC-20 tokens: on both, the design relies on an
address being a hash of a public key. An account has one address on every EVM chain. The
registry lists 23 EVM mainnets (Ethereum, Base, Arbitrum One, OP Mainnet, Polygon, BNB Smart
Chain, Avalanche C-Chain, Monad and others) and 8 testnets, with about 300 tokens: on each
network its stablecoins and wrapped coin, and the tokens with the largest market caps whose
address two sources agree on. Other networks can be [added](#adding-a-network), and other
tokens in Settings, by name or address (read from the contract, never priced, and shown by the
phone as not listed).

### Addresses only
The phone shares `{ network, index, address }` and nothing else
([PROTOCOL §4](PROTOCOL.md#4--accounts--phone--web)): no public key, extended key or path. A
reply names new accounts the same way ([§6](PROTOCOL.md#6--signed--phone--web)). Other cold
wallets hand out public keys when they connect ([§1](PROTOCOL.md#1--why-this-protocol-exists)).
The one exception is a passkey: creating one gives the SignThis page that passkey's public key,
which is no account's key ([Passkeys](#passkeys-for-a-signthis-page)). A signature of typed data
or a message reveals the signing account's public key, as a transaction does, and the phone says
so ([Typed data and messages](#typed-data-and-messages-signed-blind)).

### Every derivation step hardened
`m/65738275'/84'/0'/0'/0'/i'` and `m/65738275'/44'/60'/0'/0'/i'`. With non-hardened steps, a
child private key plus its parent's extended public key gives the parent private key, so one
key broken through its public key could open every sibling; hardened steps confine the damage
to that account. The cost is that these are not other wallets' default paths, though standard
tools still recover them ([RECOVERY.md](RECOVERY.md)).

### A path of its own
Hardening does not protect descendants from an ancestor: a node's private key and chain code
derive everything below it. Standard wallets hand out extended public keys for `m/44'/60'/0'`
(Keystone) and `m/84'/0'/0'` (any Bitcoin watch-only wallet), ancestors of
`m/44'/60'/0'/0'/i'` and `m/84'/0'/0'/0'/i'`. Had the phrase ever been in such a wallet, one
quantum break of that key would reach every account.

Every path therefore starts with `65738275'` ("AIRK" in ASCII decimal codes, as BIP-85 writes
"SEED" as `83696968'`). No standard wallet derives under it, so no key another wallet exported
for the same phrase is an ancestor of an Airkeys account, and a phrase also used elsewhere
needs no warning. Only a tool that exports the root's extended public key (depth 0) exposes
every path, which is why RECOVERY.md's root-key script is meant for an offline computer.

### Transactions built by the phone
A request carries readable transfer fields, never transaction bytes, calldata or scripts
([PROTOCOL §5](PROTOCOL.md#5--sign--web--phone)). The phone builds every byte of every transaction
it signs, so its Bitcoin and EVM keys sign only the transfer it shows: BTC, a chain's native coin,
or an ERC-20 `transfer`. No other contract calls or NFTs, and nothing signed as given: no raw
transaction, no bare hash. Unknown fields, versions and types are refused. Two kinds of signing
are apart, and the phone says so: passkeys, on keys of their own, and typed data and messages,
signed blind (both below).

### Typed data and messages, signed blind
An EVM account signs EIP-712 typed data and EIP-191 personal messages
([PROTOCOL §10](PROTOCOL.md#10--typed-data-and-messages--wallet--phone)), so an Airkeys account
can be an owner of a Safe multisig: an owner approves a Safe transaction by signing its `SafeTx`.
An offline owner among M of N is worth having, where a 1-of-n account was not (the revision of
2026-11-27 in [BUNKER-MODE-NOTES.zh-CN.md](BUNKER-MODE-NOTES.zh-CN.md)).
- **Blind, and said so.** The phone cannot tell what such a signature does (the call in a Safe
  transaction's `data`, a permit's spender, a login). As passkey mode leaves understanding to the
  SignThis page, this leaves it to [Elume](https://elume.dev), which films the same code and
  explains it. The phone says so, and shows what the data's own fields say: the account, the
  kind, the domain's name, chain and contract; for exactly Safe's `SafeTx` (its whole type, not its
  name) the Safe, `to`, `value` and `operation`, a delegatecall marked as dangerous, and that it
  does not decode `data`; a message as text, its invisible characters written out, or as hex.
- **The phone's own digest.** The phone computes the digest from the data and signs only that;
  the request never names it, and there is no `eth_sign` of a bare hash. The first 8 hex digits
  of the digest are shown on the phone, the wallet and Elume: the same digits mean the same data,
  hashed three times.
- **Strict reading.** Typed data is read one way or refused whole: a type that does not resolve,
  a member missing or extra, a value out of range or in another spelling, an object with a member
  twice (JSON readers disagree on which one counts), a recursive type, more than 16 levels.
  `EIP712Domain` must list EIP-712's members in EIP-712's order, so every implementation computes
  the same domain type; an address in capitals, which viem refuses, is refused.
- **What it reveals.** The signature reveals the account's public key, as a transaction does; the
  phone says so. An account kept only to own a Safe holds nothing to lose by it.
- **Without another wallet.** The web app's account page has a page that takes typed data (from
  any Safe tool) or a message, shows its digits, shows the request as a code, and checks the
  phone's reply (the same id, the digest it computed itself, a signature that recovers to the
  account) before it gives the signature out.

### Passkeys for a SignThis page
To a SignThis signing page the phone is a security key, like a YubiKey
([PROTOCOL §9](PROTOCOL.md#9--passkeys--signthis-page--phone)). The page is the browser's part:
it builds the WebAuthn client data, shows the person what it means and sends only its hash. The
phone builds `authenticatorData` and signs. **It signs a hash it cannot read**, so this is the
one place where what the phone shows is not what it signs: the site, the passkey's mark and the
first 8 hex digits of the hash, to compare with the page, and a sentence saying that it trusts
the page. A false page can get a signature for any site it names. Use a SignThis page you
trust (its own DEPLOY.md says how to check one).
- A passkey is computed from the phrase and a nickname (SLIP-10 on P-256, `m/65738275'/8075'/…`,
  every step hardened) and never stored, keeping "nothing stored". The credential id holds the
  path, so a request naming one needs nothing typed; otherwise the person types the nickname,
  twice to create one.
- Because the phrase gives the same passkey on any phone, a passkey says it is backed up
  (WebAuthn's BE and BS flags) and names Airkeys by its AAGUID. That is Airkeys' word, true only
  if the phrase is kept, and the AAGUID proves nothing: the attestation is self attestation.
- Its keys are P-256, on a branch of their own: none can sign a Bitcoin or EVM transaction, and
  none reveals anything about an account or another passkey. Creating a passkey gives the page
  its public key.
- One nickname is one key on every site (the site is not in the path), and a mistyped nickname
  gives another valid key. The phone refuses a nickname that gives none of the passkeys a
  request names, and asks for it twice when creating.
- A nickname is 1–32 characters `a`–`z` and `0`–`9`, and nothing is normalised: it is spelled
  one way on every keyboard and hides no invisible or look-alike character, so the phone, and
  any later tool, compute the same key from it. The core turns typed `A`–`Z` into `a`–`z` and
  refuses anything else; it never strips or maps a character.

### Bunker mode, by default
Sending reveals the sending account's key, so by default what stays behind moves to a fresh
account:
- **EVM**: the request (up to 16 transactions) follows the payment with every other token and
  the remaining native coin on that chain, in one signing and one scan each way. "Leave it
  here" sends only the amount entered.
- **Bitcoin**: a transaction spends whole coins, so the web app spends all of the account's
  coins and sends the change to the fresh account. Any amount can be sent.
- The phone refuses any output to the paying address, in any form of its key (PROTOCOL §6,
  check 4), with one exception: one Bitcoin output may return change to it, written by index or
  exactly as §3 spells the address. This is Airkeys' rule, not Bitcoin's: Bitcoin itself lets
  change return to any address. Bunker mode never uses the exception; a plain cold wallet does.
- Review shows what moving the rest adds to the fee, apart. Bunker mode can be turned off in
  Settings, for those who keep Airkeys as a plain cold wallet: a send then leaves the rest in
  place, receiving stays on the lowest account, and Home shows no Bunker / Exposed split, To
  move list or exposure marks, and Bitcoin change comes back to the paying account, so the coins
  stay on one account. Exposure is still read from the chain on every refresh, so turning
  bunker mode back on shows it at once; no account counts as hidden again for a switch.
- The fresh account is the lowest connected account, other than the payer, that the web app
  has read and found unused. The phone derives accounts named by number (`{ "index": 1 }`)
  itself, so the web app cannot redirect "your account #1".
- Every move uses up a fresh account. The phone shares accounts a page at a time (#0 to #99,
  #100 to #199, up to #9999: the page the home screen's wheel is on), so a code stays one page
  of 200 addresses. Home asks for the next page when fewer than five unused accounts are
  connected, and names it.
- Reserved but unused EVM gas is refunded to the old account and stays there as dust.
- **Other EVM chains** are reported, not swept. A first send on one reveals the key on all of
  them, but a request covers one chain, and sweeping every chain in one signing would make a
  long, unusual request. Before a first send the web app says what the account holds on other
  chains; afterwards Home lists each chain under **To move**. A move pays no one: every token,
  then the coin minus fees, to a fresh account (`moveAll`; on Bitcoin, every coin to one
  output).

### Bitcoin inputs prove their amounts
Each input carries its whole previous transaction, which the phone checks
([PROTOCOL §5.1](PROTOCOL.md#51--bitcoin)). Otherwise a malicious web app could lie about input
amounts across two signings and build a transaction with a huge hidden fee (the segwit-v0 fee
attack).

### Names and amounts the phone can trust
Chain names, native coins and well-known tokens come from [`registry/networks.json`](../registry/networks.json),
compiled into the phone (symbols and decimals checked against the chains). How listed and
unlisted tokens and chains are treated is in [PROTOCOL §5.3](PROTOCOL.md#53--tokens). Amounts
are exact integers end to end.

### Nothing created, nothing stored
Airkeys never generates a recovery phrase, so the phone needs no randomness and is not
responsible for one. The phrase (typed, or from a SeedQR, CompactSeedQR or text QR) and the
optional passphrase stay in the core's memory, in the background too, until the wallet or the
app is closed; nothing is written to storage, backups or the keychain. Rust holds secrets in
zeroizing buffers; platform text fields and FFI copies are ordinary memory, freed but not
wiped.

### Air gap, enforced
Until Wi-Fi, Bluetooth, mobile data and every network connection are off, the core shows only a
"take this phone offline" screen. When a radio comes back, everything pauses (camera off, codes
hidden, a phrase protected) and the open wallet waits.

A switch is not proof, so a radio switched off but seen working counts as "still active":
- **Any network** (Wi-Fi, cellular, USB or Bluetooth tethering, Ethernet, VPN) must be absent.
- **Bluetooth** is off only when the adapter, its state and the system setting all say so and
  no Bluetooth Low Energy scanner exists (one exists only while the radio is powered). The
  adapter API alone said "off" while Bluetooth was on in MIUI's "half-on" mode.
- **Mobile data**: Airplane mode, and no cellular signal (visible to apps from Android 10; on 8
  and 9, Airplane mode alone).
- **Wi-Fi**: off, and not scanning in the background ("Wi-Fi scanning" with Location on keeps
  the radio searching).

Each row that is not off opens the system screen that turns it off; for "still
active", the Location scanning screen, which holds both scanning switches. None of this needs a
permission; reading scan results or nearby Bluetooth devices would need "Nearby devices",
whose prompt (find and locate nearby devices) has no place in a cold wallet.

### Typing a phrase
The phrase is typed into one field. Finished words are completed from their first letters (each
BIP-39 word is unique by its first four): `aban␣` becomes `abandon␣`. Completion happens only on
a space or Continue, never mid-word or while deleting, and the field takes the core's text back
within the same edit, so fast typing cannot race it. A numbered grid mirrors the paper and marks
unknown words; tapping one selects it for retyping. No autocorrect or keyboard learning; Android
blocks screenshots while a phrase is shown.

### Choosing an account
On the home screen a wheel picks the account within a page of 100 (#0 to #99, #100 to #199, up
to #9999), with a haptic tick per number passed; the account is chosen when the wheel rests. It
is a drum drawn in Compose, ticking with `SEGMENT_FREQUENT_TICK` (Android 14+) or `CLOCK_TICK`.
The core owns the range and ignores anything outside it. Connect shows one account or, by
default, the wheel's page of 100 (200 addresses across both networks).

### One core, a thin shell
`core/app` is a [Crux](https://github.com/redbadger/crux) app: events in, a view model and
requests out, no I/O. Every decision (which screen, what is allowed, what may be signed) and all
text about the wallet, requests and checks come from it; the Android shell adds only fixed
labels and explanations. Lumen Code (sending and
receiving) and QR decoding run in Rust, and every call is answered synchronously, without
callbacks or threads. Platform requests (camera on, keep screen on, block screenshots, haptics)
are notifications derived by one function from the current screen, so no path can leave the
camera on or a phrase unprotected. The shell is about 2,000 lines of Kotlin.

### Android only, as an APK
An offline phone has to take its updates offline too. Android installs a signed APK from a file
or over USB with every radio off, and installs an update over the app only when it carries the
same signing certificate, so the release key decides what may replace Airkeys. An iPhone gets
its apps over the network, from the App Store; it has no general way to install one from a
file. Airkeys is therefore an Android app only, attached to each GitHub release as a signed APK
with its SHA-256, and is in no app store. The certificate's digest is published in the README
and on airkeys.app, so the first install can be checked; Android enforces it for every update.

### The channel
[Lumen Code](https://github.com/atshelchin/lumen-code) (fountain-coded colour codes, MIT, pinned
by commit in both Rust and JavaScript). Messages are compact JSON that any Lumen Code reader can
read, so anyone can check that a code from the phone holds no key.

A code plays at one of three speeds, chosen beside it on either side and kept (on the phone
until the app is closed, in the web app in this browser). All are plain Lumen Code v1 in four
colours with 16 % parity at the Lumen Code reference sender's low density (about one cell per
0.75 mm across the short side, held to 52–150 cells, × 0.72), so every reader reads them; they
differ in frame rate only:

| Speed | Frames a second, at most | |
|---|---|---|
| Slow | 12 | easiest to read: for a camera that misses frames |
| Fast (default) | 20 | |
| Ultra | 30 | needs a camera that films at least twice as fast |

Every speed has the same cells because the reference's medium and high densities (× 1 and × 1.3,
which Fast and Ultra had at first) gave a laptop's code cells that neither the Lumen Code app nor
Airkeys read on a Redmi K40 held upright: a code any receiver reads matters more than more data a
frame.

The rate is the screen's refresh rate divided by a whole number, the largest not above the
speed's (Fast: 20 at 60 or 120 Hz, 18 at 90 or 144 Hz), so every frame stays up as long, and
frames flip on the refresh nearest their time.

A code fills its area in the area's shape (Lumen codes take any shape up to 2.4 : 1). On a phone
it runs edge to edge from the title to the row of speeds and buttons; in the web app it takes the
whole window but a line of text above and that row below. The web app always plays the full
density, as the reference sender does, while the phone keeps larger cells for a short message,
because a phone's camera reads small cells close to a computer's screen and a laptop's webcam
films the phone from across a desk. The phone takes 44, 52 or 60 across, the first with which a
reader catching every frame has the message within four frames (counted by playing the sender's
own schedule into a receiver); a simulated 720p webcam (blur, sensor noise) read codes 44 and 52
across at 200–260 px wide in its image, while 72 and 84 across needed 340 px. Only a larger
message takes the full density there: a signed reply takes 44 across and two or three frames; a
page of 100 accounts (8.8 KB compressed), on a 1080 × 2400 phone, 65 across.

### Reading a code on the phone
The phone reads codes as the Lumen Code app does (its Android camera and receiving loop). A
laptop's code is 234 × 112 cells on a 1440 × 800 window at every speed; held upright, the phone
puts its width on the camera picture's short side, and a Redmi K40 reads most codewords from
about 6 camera pixels a cell (its colour is weak: Lumen Code measured next to nothing at 5.4 in
Chrome). So:

- **Frame size.** The largest the camera gives in Y′CbCr at 30 frames a second, from 4:3 to
  16:9 and up to about nine megapixels, the longest short side first (`Camera.kt`). The K40's main
  camera offers 4000×2250, 3840×2160, 1920×1440 and 1920×1080 at 30 (4000×3000 only at 15)
  and takes 4000×2250 (it holds 30 frames a second there, measured); the preview takes the
  same shape, so the outline lies on the code.

  | Camera pixels a cell for 234 × 112, upright / on its side | the code across the whole width | across 70 % |
  |---|---|---|
  | 1280×960 (before) | 4.0 / 5.4 | 2.8 / 3.8 |
  | 1920×1440 | 6.1 / 8.1 | 4.2 / 5.6 |
  | 4000×2250 (K40) | 9.5 / 16.8 | 6.6 / 11.8 |

  1920×1440 would cost less, but gives 6 pixels a cell only with the code exactly across the
  picture; 4000×2250 keeps 6 down to two thirds of it. Its frames are scaled down to 6 pixels
  a cell before they are scanned (below), so the larger frame costs the camera more, and the
  scanner little.
- **Cost.** Frames are read where the camera keeps them (their buffers' addresses), never
  copied. Only the code's region is scanned, scaled to 6 pixels a cell when its cells are
  larger; searching reads the frame scaled to about 1100 pixels on its short side (every third
  search half as large again); a frame already read costs a header read, a frame read whole
  twice only its missing codewords (`core/app/src/reading.rs`). On an M-series Mac a tracked
  4000×2250 frame costs 4–7 ms, a search 10–47 ms; on the K40, searches took 16 ms on average
  (27 at most) and the camera's 30 frames a second all arrived.
- **Exposure.** Facing a screen, automatic exposure lasts a whole frame (about 30 ms on a
  K40), blending two of the sender's frames. Once a code is located three times within a
  second, the core holds the exposure at a sixteenth of the sender's frame (2 ms at Fast;
  2.5 ms until its rate is known) and raises the sensitivity to keep the code's brightest just
  under clipping, and holds the focus on the code; three seconds after the code leaves (a
  second, for the focus) the camera has its own back. A camera without manual exposure, or
  that does not take it, keeps its own, half a stop under while a code is in view
  (`core/app/src/camera.rs`). A K40 takes a held exposure within a second and keeps it (0.5,
  1 and 2 ms at ISO 800 to 6400, for half a minute, at 30 frames a second); it reports the
  new settings some frames after they are asked for, so what it reports is held against what
  was asked only ten frames after a change, and only a second of mismatch counts as a refusal.
  For the same reason the brightness is measured only on captures that report the exposure
  and the sensitivity last asked for (within 4 %; the shell matches each frame to its own
  capture result by timestamp), as the Lumen Code app does: measured on the captures before,
  a camera six frames late kept the gain swinging between ISO 900 and 1700 for good
  (`the_gain_is_metered_on_captures_taken_with_it`). A camera that never reports them is
  measured once a second.
- **Focus.** Set on the code when it appears and held. It runs again only when the code has
  read badly for two seconds: under half of a frame's codewords *and* nothing new of the
  message, as the Lumen Code app judges it. A code at Ultra on a 30-frame camera has each of
  its frames in one capture, torn by the frame change, and reads under half of some captures
  while it arrives; every new run sweeps the lens through a blur.
- **Frame rate.** Steady at 30 where the camera has a fixed range; 60 while the sender plays
  16 frames a second or more, where the camera offers it at that size (the K40 does not).
- **Tips.** When a code is located but reads badly, the scan screen says what helps. Cells
  under 6 pixels: move closer (unless the code fills the picture) or turn the phone (a wide
  code in a tall picture); every speed has the same cells, so not a slower one. Cells large
  enough: a slower speed (Fast for Ultra, Slow for Fast) when the frames arriving whole, the
  share seen times the share of their codewords decoded times the sender's rate, are under
  nine tenths of the slower rate, as the Lumen Code receiver advises; or when nothing decodes
  and no frame number can be read (blended captures).

### The web app
A static site with no backend ([README](../app-web/airkeys.app/README.md)). It reads chains
from the browser through endpoints configurable per chain and keeps only addresses and settings
in `localStorage`. Dependencies: Svelte, paulmillr's audited `@noble`/`@scure` primitives,
Lumen Code and a small QR encoder.

### Many accounts in the web app
Public endpoints limit how fast one visitor may ask, so balances are read in bulk:
- **EVM**: Multicall3 reads 1,000 coin and token balances per `eth_call`, four calls at a time
  (halved where an endpoint refuses the size), and one JSON-RPC batch the nonces of 50
  addresses (fewer where an endpoint asks, batches 300 ms apart); 100 accounts and 60 tokens
  take about 3 s per chain. A nonce above zero, on any chain the
  registry lists, testnets included, marks the key exposed on every EVM chain.
- What is on screen is read again every minute while the page is in view, and when it comes
  back into view; a background read that misses a chain keeps the last complete figures.
- **Bitcoin**: Esplora answers one address per request, so accounts are read in order, three
  at a time, stopping after 10 unused in a row (the usual gap limit; bunker mode fills the
  lowest unused account). The rest show "not checked", with a button to check them.
- HTTP 429 is retried after 1, 3 and 9 s. Bitcoin falls back from mempool.space to
  Blockstream's Esplora when the first does not answer, unless Settings name an endpoint.
- Accounts that hold nothing fold into one line; the first account always shows.

The endpoints can link addresses asked about together. Your own nodes in Settings prevent that;
connecting one account at a time reduces it.

### Home: what is held, and what should move
The web app opens on a total split into **Bunker** (behind keys never revealed) and **Exposed**
(behind keys that have signed). Under To move, each chain of each exposed account has a Move
button. Below is every asset across accounts and chains, by worth and filterable by chain; each
opens to the accounts holding it, and the accounts fold away under the list. As in Vela, a
figure is never confidently wrong: what is not yet read shows a placeholder, not "$0"; a chain
that did not answer, or an asset without a price, is named and not counted.

### Prices
Chainlink price feeds, read through the chain endpoints in Settings: ETH, BTC, USDC, USDT, DAI,
POL and AVAX on Ethereum, BNB on BNB Smart Chain. An answer older than a day counts as no price.
Only what Airkeys lists is priced (a listed mainnet's coin, or a token at a listed address; WETH
and WBTC as their coins), so a token calling itself "USDC", or a hand-added chain calling its
coin "ETH", shows no value. Other display currencies use Vela's exchange-rate service
(`vela-currency.getvela.app`, rates from USD; the endpoint is a setting). Neither request
carries an address. Test networks are never priced.

### Mainnet and testnet kept apart
The web app shows either the real or the test networks (Sepolia and any added), never both.
Balances, sends and totals follow the switch; test mode shows an amber strip and leaves out
Bitcoin (mainnet only). The phone labels a listed test network "Testnet" on its review. Key
exposure counts every chain in both modes, since a signature on a test network reveals the same
key.

### Adding a network
Settings searches the 2,897 chains of [ethereum-data.getvela.app](https://ethereum-data.getvela.app).
Picking one fills in its name, coin and explorer, offers its stablecoins and marks a test
network. Nothing from the list is trusted: the endpoint must answer with the chain id asked for,
and token decimals are read from the chain. Chains can also be entered by hand.

### Fees on layer 2
On OP-stack chains (Base, OP Mainnet) every transaction also pays a layer-1 data fee from the
same balance (on Base about six times its gas); on Arbitrum a plain transfer needs more than
21 000 gas. The web app reads both from the chain (the fee oracle's upper bound plus 50 %, and
the gas estimate) so the last transfer of a bunker sweep is not refused for lack of fees.

## What is verified

| Claim | How |
|---|---|
| BIP-39 and BIP-32 (hardened) | Official vectors (`core/wallet/src/keys.rs`) |
| Typed data and messages: EIP-712, EIP-191 | Sixteen requests and seventy-two refusals (`core/wallet/tests/data/evm-sign-vectors.json`, PROTOCOL §10): every digest computed by viem 2.58.8, ethers 6.17.0, SignThis's core (commit e7bd69c) and Foundry `cast` 1.5.1, which agree, EIP-712's own example among them; every signature made by viem and by `cast`, the same bytes, and recovered by viem and ethers. The core reproduces each byte for byte and recovers it with k256 (`core/wallet/src/evm_sign_vectors.rs`); the web app's own reader gives the same digests and refusals (`src/lib/evmSign.test.ts`); the phone's flows (`evm_sign_*` in `core/app/tests/flows.rs`). On an anvil fork of Ethereum mainnet, a 2-of-3 Safe 1.4.1 (the real singleton and factory) with the phone's account #0 as an owner: the phone's digest is the Safe's own `getTransactionHash`, its signature alone is refused (GS020), and with a second owner's the Safe executes a call and a delegatecall to MultiSend (`e2e/safe.mjs`) |
| Passkeys: SLIP-10 `nist256p1`, ES256 | SLIP-0010's hardened steps (both vectors, the seed retry and the derivation retry) and RFC 6979 §A.2.5 (`core/wallet/src/passkey.rs`); every value of the passkey test vectors (PROTOCOL §9, `core/wallet/tests/data/signthis-airkeys-vectors.json`, which SignThis copies) byte for byte — six nicknames' paths, keys, SPKI and COSE keys, nineteen texts that are not nicknames, and four whole exchanges with the signing page (`core/wallet/src/passkey_vectors.rs`); the phone's flows (`passkey_*` in `core/app/tests/flows.rs`) |
| Addresses on the Airkeys paths | Foundry `cast`, @scure/bip32, Bitcoin Core descriptors (`core/wallet/tests/derivation.rs`, `core/e2e/recovery.mjs`) |
| EVM signing | EIP-155 example byte for byte; a mainnet fork executes USDC, USDT (non-standard), ETH, EIP-1559 and legacy transactions (`e2e/evm.mjs`) |
| Bitcoin signing | Bitcoin Core 31.1 regtest accepts and mines a 3-input spend to P2TR, P2PKH, P2SH and change (`e2e/bitcoin.mjs`) |
| Recovery without Airkeys | Each RECOVERY.md recipe (Bitcoin Core 31.1, `cast` 1.5, the root-key script as printed) derives the phone's addresses for three accounts per network, with and without a passphrase; a Bitcoin Core wallet from the descriptor sweeps coins on regtest (`e2e/recovery.mjs`) |
| Every refusal in PROTOCOL §7 | One check each across the e2e scripts and unit tests (wrong wallet, checksum, dust, fee attack, nonce gap, token metadata, …) |
| A separate review pass | Not a third-party audit: a second, adversarial review of the core, the protocol and the web app's parser and builders: signing re-verified with libsecp256k1 and alloy; no panic in 229,000 mutated camera frames or 3,000 crafted code packets. Findings, each fixed with a test (`wallet/tests/adversarial.rs`, `scripts/chains/bitcoin.ts`, `web.test.ts`): a crash and a minutes-long hang from crafted addresses, paying `from` back under another spelling, fee warnings weighed against change, an underpaying Bitcoin build, a decimal comma read as a thousands separator, layer-2 fees |
| A real camera, both ways | A Redmi K40 read a request from a MacBook's screen in about 3 s (15 frames/s, ~11 ms per frame), exactly as sent. In the web app, the MacBook's 1080p FaceTime HD camera read all 100 accounts (200 addresses) from the K40's full-screen code, hand-held under glare, a second after first seeing it. |
| The air gap on real phones | Redmi K40: MIUI's half-on Bluetooth (the API alone said off) and Wi-Fi scanning detected; every row off with Airplane mode, Bluetooth and Location off. Samsung Galaxy S22 (Android 15): Wi-Fi, Bluetooth, mobile data and a network each shown as on; every row off with Airplane mode, Wi-Fi and Bluetooth off |
| App flows | The real FFI object through import (fixing a word mid-phrase), SeedQR/CompactSeedQR images, passphrases, radios and "still active", the account range, connect (one and all 100, read back from the code), review and signing (`core/app/tests/flows.rs`) |
| Codes on screen are readable | Full-screen code screenshots on the Android emulator decode to exactly the JSON shown: a page of 100 accounts (17 KB) from 11 screenshots, the signed reply from 2 |
| Reading a laptop's code | Simulated only (`core/app/tests/support/camera.rs`: a real sender frame placed with perspective in a camera-size picture, blur, noise, a K40's weak colour, a rolling shutter, two frames blended): the code reads upright at 4000×2250 across two thirds of the picture; at 1280×960 across 60 % it does not and the tip says closer or turn; Ultra blended by a 30 ms exposure brings the slower-speed tip (`a_laptops_code_reads_upright_at_the_new_camera_size`, `cells_too_small_to_read_bring_a_tip`, `frames_lost_bring_a_slower_speed_tip`); `examples/camera_sim.rs` prints every size, speed and way of holding. Not yet on a phone |
| Code sizes | A simulated 720p webcam (blur, sensor noise) and the real scanner, codes 200–420 px wide in its image: which grids read, in how many frames (`core/app/examples/capacity.rs` counts frames for real messages); `core/app/tests/flows.rs` checks the code's shape for an area |
| The account wheel | Android emulator: a slow drag and a fling settle on the number in the band, the addresses follow, the vibration log shows one tick per number |
| The web app's Bitcoin client | Against Bitcoin Core regtest behind an Esplora shim: balances, exposure, fee as shown, change to a fresh account, send-all, four refusals, and the phone refusing a forged input (`scripts/chains/bitcoin.ts`) |
| The whole system | Headless Chrome runs the web app, its webcam a video of the phone core's screen: all 200 addresses read through the camera; a request read from the page's pixels, signed, reply scanned, broadcast to a mainnet fork and executed; in a desktop window and a phone-sized browser (`app-web/airkeys.app/scripts/e2e.mjs`, `PHONE=1`) |
| Many accounts against public endpoints | Measured, not a test: 200 addresses in 72 s with 125 requests on the default endpoints, every account resolved (most of the time is Arbitrum's public node answering 429) |
| Speed on a phone | Xiaomi Snapdragon 870: open a wallet 2.7 ms, an address about 0.19 ms (all 200 for Connect: about 40 ms), check a 16-transaction request 3.3 ms, sign it 3.3 ms; scan a 1280×960 camera frame 2.3–13.5 ms. Measured with four networks, before two were dropped; the work per address and request is unchanged |

### The protections airkeys.app names

The core's tests and the Android package checks run in CI on every change; the Android checks
on an emulator run on pull requests that touch the app or the core.

| Protection | What is checked | Where |
|---|---|---|
| Enforced air gap | With any radio on, still active or unknown: Begin and Scan do nothing; with a review open, Sign, Connect, the accounts, Scan and Account do nothing, the camera and keep-awake are off, no code is drawn; offline again, the review is back unsigned | `protection_enforced_air_gap` in `core/app/tests/flows.rs`. How each phone reads its radios was checked by hand (above) |
| Nothing stored | Close leaves nothing: every action lands on Welcome, the phrase field is empty, a new core starts on Welcome. Android: no INTERNET permission, backups off, and after typing the test phrase no file in the app's data holds it | `protection_nothing_stored`; `app-android/scripts/check-protections.sh` |
| Clear signing | Sign does nothing outside a review; the review shows each recipient, amount, the transfer to an own account and the fee cap; the signed JSON is what the wallet library signs for the same request | `protection_clear_signing` |
| Transactions built by the phone | Transfer requests with `data`, `input` or `value`, and request types for messages, typed data, `eth_sign`, approvals, raw transactions and PSBTs, are refused; an ERC-20 transaction is `transfer` (`a9059cbb`) with the recipient and amount asked, never `approve`. Typed data and messages come only as `evm-sign`, which refuses a hash, a digest or a transaction to sign as given, and whose digest is the phone's own: the same data with one value changed gives another | `protection_transactions_built_by_the_phone`; `transactions_are_built_by_the_phone`, `nothing_is_signed_as_given` in `core/wallet/src/protections.rs` |
| Readable codes | The code read by a camera is the JSON on screen; an account is exactly address, index and network; no public key (compressed or not), private key, seed, phrase word or extended key in 100 accounts on each network; no private key, and no public key of an account that did not sign, in a signed reply; an `evm-signed` reply holds the id, the address, the digest and the signature, and no key | `protection_readable_codes`; `an_accounts_code_carries_no_key_public_or_private`, `a_signed_reply_carries_no_private_key`, `an_evm_signed_reply_carries_no_private_key` |
| Private screens | The core marks the phrase, SeedQR and passphrase screens private, and no others. Those screens capture black (FLAG_SECURE) where Welcome and Home do not; the phrase field asks keyboards not to learn (`IME_FLAG_NO_PERSONALIZED_LEARNING`) | `protection_private_screens`; `check-protections.sh` |

Passkey mode is outside "Clear signing" and "Transactions built by the phone": a passkey signs a
hash the phone cannot read, with a P-256 key no account uses (see [Passkeys](#passkeys-for-a-signthis-page)).
Typed data and messages are outside "Clear signing" too: an EVM account signs them blind, on a
screen of their own that says so and shows the digits to compare (`evm_sign_a_safe_transaction`).
They keep the air gap (`an_evm_sign_request_waits_for_the_phone_to_be_offline`).
Its flows keep the air gap (`a_passkey_request_waits_for_the_phone_to_be_offline`), and a
passkey reply carries no private key and nothing of an account (`a_passkey_reply_carries_no_secret`).
What the passkey page ([airkeys.app/passkey](https://airkeys.app/passkey/)) says the phone does
is kept to tests the same way: `src/lib/site/passkey.test.ts` names, for each claim, the core
test that checks it, quotes the phone's passkey screen from the core letter for letter, and takes
its marks from the test vectors.

Not checked by these: whether a keyboard honours Android's request not to learn; memory after the wallet is closed (the core wipes its copies of the
phrase, but nothing reads the process's memory to prove it).

## Limits

- Cameras are tested on few devices, listed above. Try your own phone and computer before
  trusting them with funds.
- Phones: Redmi K40 (Android 13) and Samsung Galaxy S22 (Android 15). The full flow (import,
  addresses, review, signing, the Connect code) ran on both over adb.
- Haptics were checked in the Android emulator's vibration log; their feel on a real phone was
  not judged.
- Bitcoin: native SegWit and mainnet only. Spending is all-coins (no coin control), so an
  account's inscriptions or runes would be spent as plain coins.
- The layer-2 fee reserve comes from live chain data but has not executed a sweep on a real
  layer-2 chain (a local fork charges no layer-1 fees).
- Passkey mode was checked against its test vectors (made with SignThis's simulator and signing
  page), and once end to end with SignThis's development signing page and requester in
  headless Chrome (the page's code read from its
  canvas, the reply filmed into its fake webcam, every signature verified by the requester) by
  a one-off script that is not in this repository; on the Android emulator with the message
  handed over by the debug hook. Not yet with a phone's camera.
- Typed data and messages were checked against their test vectors, in the core's flows, with
  the web app's own reader, and by a Safe on a mainnet fork; not yet with a phone's camera, nor
  with Vela's or Elume's code, nor a Safe on a live chain. A message's signature was checked by
  recovering it, not by a contract (EIP-1271).
- Releases: the APK is built and signed by the release workflow from the tagged commit, not
  minified. Whether a build from source matches it byte for byte has not been checked.
