# Security

Report privately anything that could cost someone their funds or privacy, and give us time to
fix it before it is made public.

## Reporting a vulnerability

Email **hi@shelchin.com** with "Airkeys security" in the subject, or use GitHub's private
reporting: **Security → Report a vulnerability** on
[atshelchin/airkeys](https://github.com/atshelchin/airkeys/security/advisories/new),
not a public issue. Airkeys is made by Shelchin ([github.com/atshelchin](https://github.com/atshelchin)), an independent developer.

Include what you found, how to reproduce it (a request message, a code screenshot, the steps on
the phone) and what an attacker gains. **Never send a recovery phrase that holds funds.** Use
the standard test phrase (`abandon` eleven times, then `about`) or a fresh one.

You will get an answer within a week. Fixes ship when ready, followed by an advisory that
credits you unless you prefer otherwise.

## What counts

Anything that breaks a promise in [docs/DESIGN.md](docs/DESIGN.md), for example:

- a key, the recovery phrase or a public key leaving the phone through a code, a screenshot, a
  log or storage;
- the phone signing anything other than the transfers it showed, or showing them wrongly
  (recipient, amount, fee, network);
- a request that passes [PROTOCOL §7](docs/PROTOCOL.md#7--what-the-phone-checks-before-it-shows-a-request) when it should not;
- the phone running while a radio is on;
- the web app preparing or broadcasting something other than what its review showed;
- a recipe in [docs/RECOVERY.md](docs/RECOVERY.md) that does not find the same accounts.

Out of scope: a phone or computer already controlled by an attacker, physical access to an
unlocked phone with the wallet open, and approving a request without reading it.

## Status

Airkeys is young (0.x) and has had no third-party audit; its own review and tests are in
[docs/DESIGN.md § What is verified](docs/DESIGN.md#what-is-verified). Only the latest release
is supported.
