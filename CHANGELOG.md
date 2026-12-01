# Changelog

All notable changes to Airkeys. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/). The wire protocol has its own
version (`"airkeys": 1`, [docs/PROTOCOL.md](docs/PROTOCOL.md)), which changes only when a
message changes.

## [Unreleased]

### Added

- An EVM account can be an owner of a Safe multisig: it signs EIP-712 typed data and EIP-191
  personal messages for a wallet (PROTOCOL §10, two new message types in protocol version 1,
  `evm-sign` and `evm-signed`). This is blind signing, apart from transfers, and the phone says
  so: it computes the digest itself and shows its first 8 hex digits, which the wallet and Elume
  (elume.dev, filming the same code) show too, and what the data's own fields say. For exactly
  Safe's `SafeTx`: the Safe, the network, `to`, `value` and `operation`, a delegatecall marked as
  dangerous, and that it does not decode `data`; a message as text, its invisible characters
  written out, or as hex. Typed data is read strictly and refused whole when anything is off.
  Test vectors in `core/wallet/tests/data/evm-sign-vectors.json`, cross-checked with viem,
  ethers, SignThis's core and Foundry `cast`; `core/e2e/safe.mjs` runs a 2-of-3 Safe 1.4.1 on a
  mainnet fork with the phone as an owner.
- Web app: on an EVM account's page, **Sign a Safe transaction or a message**: paste typed data
  (from any Safe tool) or a message, see its digits, show the request to the phone as a code,
  scan the reply, and copy the signature once the page has checked it (the same request, the
  digest it computed itself, a signature that recovers to the account).
- The `sign` example of the core signs `evm-sign` requests too.

- Passkey mode: to a SignThis signing page the phone is a security key (PROTOCOL §9, two new
  message types in protocol version 1). Passkeys are computed from the phrase and a nickname
  of 1–32 letters a–z and digits 0–9 (SLIP-10 on P-256, ES256) and never stored. The phone shows the site, the passkey's mark and
  the start of the hash to compare with the page, and says that it signs what it cannot read.
- Scanning as in the Lumen Code app: a green frame locks onto the code (Lumen Code or QR) and
  follows it, held for 0.7 s when a frame misses it; under the camera, where the scan stands and
  a request's progress bar, which never goes back and is full only when the request is complete.
  The complete state shows for 0.35 s before the next screen.
- Three speeds for a code, chosen beside it on the phone and in the web app: Slow (up to 12
  frames a second: easiest to read), Fast (the default, up to 20) and Ultra (up to 30: needs a
  camera that films at least twice as fast). The rate follows the screen's refresh rate. Every
  speed has the same cells, the Lumen Code reference sender's low density, so any Lumen Code
  receiver reads them; the web app plays every message at it, as the reference sender does,
  and the phone keeps larger cells for a short reply, which a laptop's webcam films from across
  a desk. All are plain Lumen Code v1.
- The phone reads a laptop's code at the web app's default speed held upright, as the Lumen Code
  app reads: the camera films as large as it can at 30 frames a second (a Redmi K40: 4000×2250,
  about 9 camera pixels a cell, where 1280×960 gave 4), and only the part with the
  code is read, scaled to 6 pixels a cell; a frame already read costs a header read. While a
  code is in view the exposure is held at a sixteenth of the sender's frame, with the gain
  raised to make up for it, and the focus held on the code; both go back to the camera's own
  when the code leaves. Cameras that cannot do this keep their own exposure, as before.
- When a code is in view but reads badly, the scan screen says what helps: move closer or turn
  the phone on its side when its squares are too small, a slower speed when the camera misses
  too many of its frames.
- airkeys.app/passkey (and /zh/passkey): passkey mode for people, in a minute: one signing
  drawn, the nickname and its mark, and what to know before using it. The landing page links to
  it under Protections, in the FAQ and in the footer; a test keeps its words the phone's and
  its marks the test vectors'.

### Changed

- A passkey says that it is backed up, in the standard WebAuthn way, and names Airkeys: its
  `authenticatorData` flags are `5d` for `create` and `1d` for `get` (backup eligible and backed
  up, added to user present and verified; they were `45` and `05`), and `create` carries
  Airkeys' AAGUID, `64f0777a-f0b6-4091-890c-dfa2058e27b6`, where it carried zeros (PROTOCOL
  §9.3). The same phrase and nickname give the same passkey on any phone, so a wallet or site
  that reads the flags no longer takes it for a device-bound security key. "Backed up" is
  Airkeys' own statement, true only if the phrase is kept; the AAGUID is a name, not a proof.
  Lengths and messages are unchanged. A passkey registered with an earlier development build is
  reported with the new flags too; a relying party that compares backup eligibility with what it
  stored must have it registered again. The passkey test vectors' reply bytes are recomputed.
- The web app shows a request's code in the whole window, under one line of text and above one
  row of speeds and buttons, instead of a square of up to 820 px; the phone's speeds share the
  row with Done. Codes use 16 % parity at every speed (the phone used 22 %), and the phone's
  plays at up to 20 frames a second by default (it played 10). Both sides draw frames on the
  display's refresh, built ahead.
- While it reads a code the phone measures the code's brightness only on captures taken with
  the exposure and gain it last asked for (a camera takes new ones some frames late), so the
  gain no longer swings while the camera catches up; and it keeps the focus while a code's
  message arrives, where it focused again whenever a capture read under half of its
  codewords, as at Ultra a 30-frame camera's torn captures do. Both as the Lumen Code app does.
- The phone reads camera frames where the camera keeps them, without copying them (it copied
  every frame three times). Lumen Code (Rust) moves to its 1.0 commit, whose scanner reads
  camera frames about four times faster; the codes are unchanged.
- PROTOCOL §9 is the complete description of passkey mode, for either side: the key, both
  messages and their limits, exact bytes (`clientDataJSON`, `authenticatorData`, the COSE key,
  the signature), what the phone may assume about a SignThis page, how it differs from a browser
  passkey, and what to know before using one. It replaces SignThis's `AIRKEYS.md`. The passkey
  test vectors (`core/wallet/tests/data/signthis-airkeys-vectors.json`) are Airkeys' own;
  SignThis copies them. No vector value changed.
- The welcome screen says that Airkeys signs a transfer only after showing every recipient,
  amount and fee (it no longer says it signs transfers only), and the request scanner names
  SignThis pages too.
- Airkeys is free, and for Android only. Each GitHub release has the app as
  `airkeys-android.apk`, signed with the Airkeys release key, with its SHA-256; it installs and
  updates with the phone offline, over USB or adb. airkeys.app, the terms and the privacy
  policy say so, and show Android screenshots.
- Airkeys is made and run by Shelchin, an independent developer, instead of MONDAY LABS LTD:
  the terms, the privacy policy and the footers say so, the contact address is hi@shelchin.com,
  and the repository is github.com/atshelchin/airkeys.

### Removed

- The iOS app. An offline phone has to take its updates offline too, and an iPhone gets its
  apps over the network, from the App Store.
- The store listings, review notes and store screenshots (`store/`): Airkeys is in no app
  store. The screenshot script is now `app-android/scripts/capture-screens.sh`.

## [0.2.0] - 2026-10-30

### Added

- 23 EVM mainnets and 8 testnets, after Vela Wallet's list (Monad, Robinhood Chain, Arc, X
  Layer, Mantle, Gnosis, World Chain, Celo, Unichain, Ink, Soneium, Kaia, Stable, MegaETH,
  Plume, XRPL EVM and the testnets of the chains listed before), with their stablecoins,
  wrapped coins and best-known tokens; Chainlink prices for LINK, UNI, AAVE, stETH, CRV, MKR,
  COMP, PYUSD and EURC, and bridged stablecoins valued at par.
- About 300 tokens built in: on each network the tokens with the largest market caps (CoinGecko)
  whose address a second source (ethereum-data.getvela.app's token list, or Vela Wallet's)
  agrees on, symbol and decimals read from each contract.
- Tokens added by hand in Settings, found by name in ethereum-data.getvela.app's token list or
  by contract address; token and network logos from the same site.
- The web app reads balances again every minute while they are on screen, and when its page
  comes back into view.
- Bunker mode can be turned off in Settings, to use Airkeys as a plain cold wallet: a send moves
  only what is entered, receiving stays on one account, and Home asks nothing to move. With it
  on, Review shows what moving the rest adds to the fee.
- Accounts by page: the phone's wheel goes to #9999, and Connect shows the page of 100 that the
  wheel is on (#0 to #99, #100 to #199…), so a code still carries 100 accounts per network.
  Home asks for the next page, by number, before bunker mode runs out of unused accounts.
- Protocol: one Bitcoin output may return change to the paying account, named by its index or
  its address as §3 writes it; the phone names it as change back to this account. Any other
  spelling of the payer is still refused, and EVM transfers to the payer too. Phones before
  this refuse such a request; the message format is unchanged.
- Regression tests for each protection airkeys.app names, mapped in [docs/DESIGN.md](docs/DESIGN.md#the-protections-airkeysapp-names):
  the core's flows (`protection_*`) and wallet (no public or private key in an accounts code,
  no private key in a signed reply, transfers only); on iOS, unit tests of the keyboard refusal,
  the phrase field and the cover, and a search of the app's data for the phrase after the UI
  tests; on Android, `scripts/check-protections.sh` (no INTERNET permission, backups off, the
  private screens capture black, the keyboard flag, no file holding the phrase). CI runs the
  core's tests and the Android package checks; new workflows run the iOS tests and the Android
  checks on an emulator.

### Changed

- The web app's views are in the browser's history: Back and Forward move between them, and
  either network button leads to that network's Home.
- Balances are read through Multicall3, 1,000 per call and four calls at a time.
- A transfer request holds at most 16 transactions, as the phone requires; tokens past that
  stay for a second request, and Review says which.
- Home groups moves worth less than one unit of the currency; an account lists its assets by
  chain, most valuable first; Settings folds the other mode's networks away; on a computer the
  code fits the window with its buttons.
- Android debug builds block screenshots of the private screens too, as release builds do.
- airkeys.app: shorter; the protections say what their tests check; a table of who can do
  what, with your computer, your phone, a quantum computer, malware or your phrase.
- The phones' welcome says what crosses the gap: the web app gets addresses only, and an
  account's public key leaves the phone only in a transaction that account signs.

## [0.1.0] - 2026-10-27

### Added

- The phone apps (Android, iOS) on a shared Rust core: import a recovery phrase by typing or
  SeedQR, keep it in memory only, show addresses for accounts #0–#99, review and sign Bitcoin
  and EVM transfers (ETH and ERC-20), all behind an enforced air gap.
- The web app and browser extension: balances across Bitcoin and EVM chains, mainnet and
  testnet kept apart; transfer requests that move the rest to a fresh account (bunker mode) or
  leave it; broadcasting; networks added from ethereum-data.getvela.app.
- Full-screen Lumen Codes between the two; every message is readable JSON.
- Protocol v1, the design and threat model, and recovery without Airkeys ([docs/](docs/)).
- The web app opens on Home: the total, split into Bunker and Exposed; each exposed account's
  holdings per chain, with a Move button (everything on that chain to a fresh account, in one
  signing); every asset across accounts and chains, by worth. Prices from Chainlink feeds;
  other currencies through Vela's exchange-rate service.
- Before a first send on an EVM chain, the web app says what the account holds on the other
  EVM chains, where that send reveals the key too.
- airkeys.app, the landing page in English and Chinese: why addresses only, how it works,
  bunker mode, protections and threat model, networks, Android and iPhone, recovery, pricing,
  questions. Phone apps US$29.99 once on Google Play and the App Store, or free to build from
  source; the web companion free. Terms of Service and a Privacy Policy in both languages,
  linked from every page's footer.
- `store/`: the Google Play and App Store listings in English and Chinese, review notes,
  privacy and compliance answers, screenshots and graphics with the scripts that make them,
  and the release steps.
- A version tag makes a GitHub release with the browser extension attached; the site links to
  the latest one.

### Changed

- The Android status and navigation bars keep light icons on a phone in light mode, where they
  were dark on Airkeys' dark background.

- Every derivation path starts with Airkeys' own step `65738275'`
  (`m/65738275'/84'/0'/0'/0'/i'`, `m/65738275'/44'/60'/0'/0'/i'`), so no extended public key a
  standard wallet exported for the same phrase is an ancestor of an Airkeys account. Addresses
  derived earlier are on the old paths: move their funds first.

[Unreleased]: https://github.com/atshelchin/airkeys/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/atshelchin/airkeys/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/atshelchin/airkeys/releases/tag/v0.1.0
