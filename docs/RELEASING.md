# Releasing

Airkeys ships as `airkeys-android.apk` on each GitHub release, signed with the Airkeys release
key, and is in no app store. A version tag starts `.github/workflows/release.yml`, which builds
the APK and the browser extension from that commit, signs the APK, and publishes both with their
SHA-256 and release notes from this repository's CHANGELOG. A step-by-step page to tick off is
[release-checklist.html](release-checklist.html).

## Once: the release key

1. Make the key on a computer you trust, and keep it, with its passwords, backed up offline:

   ```sh
   keytool -genkeypair -keystore airkeys-release.jks -alias airkeys \
     -keyalg RSA -keysize 4096 -validity 10000
   ```

   Android installs an update over the app only when it is signed with the same key. If the key
   is lost, a build signed with a new one installs only after the old app is uninstalled; Airkeys
   stores nothing, so that costs a step and no data. If the key leaks, anyone can sign an update
   that Android accepts: that is what the release key protects.
2. Give it to the release workflow as four repository secrets:

   ```sh
   base64 -i airkeys-release.jks | gh secret set AIRKEYS_KEYSTORE_BASE64
   gh secret set AIRKEYS_KEYSTORE_PASSWORD
   gh secret set AIRKEYS_KEY_ALIAS          # airkeys
   gh secret set AIRKEYS_KEY_PASSWORD
   ```

   This keeps the key in GitHub's secret store. To keep it only offline instead, build the
   release yourself (`./gradlew :app:assembleRelease` with the `airkeys*` Gradle properties, see
   [app-android/README.md](../app-android/README.md#build)) and attach the APK by hand.

## Each version

1. Set the version in `core/Cargo.toml`, `app-android/Airkeys/app/build.gradle.kts`
   (`versionName`, and `versionCode` + 1) and `app-web/airkeys.app/package.json`; CI checks
   that they agree, and the release workflow that the tag matches.
2. Move the CHANGELOG's Unreleased entries under the new version and date.
3. Commit, push, and wait for CI.
4. Tag that commit: `git tag -a v0.3.0 -m v0.3.0 && git push origin v0.3.0`.
5. Check what was published, as a user would: download the APK and its `.sha256`, run
   `sha256sum -c airkeys-android.apk.sha256` and `apksigner verify --print-certs
   airkeys-android.apk`, and install it on an offline test phone over USB.
6. Deploy airkeys.app from the same commit: `cd app-web/airkeys.app && bun run deploy`.

After the first release, copy the certificate digest from its release notes (or from `apksigner
verify --print-certs`) into `site.certificate` in `app-web/airkeys.app/src/lib/site/site.ts`
and into the README's Install section, then deploy. Until it is set, airkeys.app says the first
release is in preparation and offers no download. The digest never changes while the key stays
the same.

## Screenshots

`app-android/scripts/capture-screens.sh` takes the app's screenshots on an emulator, in English
and Chinese. airkeys.app shows `home`, `review` and `code` at 600 pixels wide
(`app-web/airkeys.app/static/screens/`); the README shows the four together (`docs/img/phone.jpg`).
