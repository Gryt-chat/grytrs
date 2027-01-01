# Android release

The `Android` workflow builds the native app on every PR that touches it. Run by hand from `main`, it also signs the bundle and uploads it to a Play track. `Release iOS` does the same for TestFlight. Its signing is described at the end.

## Releasing

Dispatch `Android` on `main`, pick a track (internal, alpha or beta) and type `upgrade test passed` in the confirm box. Production isn't an option, and the upload script refuses it too.

The confirm phrase is a promise that you installed the new build over the one from the React Native app on a real phone and it opened with the account still signed in. The workflow can't check that. It only checks that you typed the phrase and that the run is on the latest commit of `main`. Anything else fails before it builds. The sign-and-upload job refuses a re-run, since a re-run would ship the old commit under a newer number. Dispatch a new run instead.

The build job is unsigned and holds no secrets. A separate job downloads the bundle, signs it with the upload key, checks the signature and uploads it. A failed upload deletes its Play edit, so nothing half-done is left in the Console.

## Numbering

versionCode is 1,000,000 plus the minutes since 2027-01-01 00:00 UTC. The React Native app can't reach a number that high, so the native app always counts as an upgrade, and every run gets a higher number than the last. It stays under Play's 2,100,000,000 limit for about 4,000 years.

versionName is the `version` in `crates/gryt-desktop/Cargo.toml`.

## Secrets

Set these as repository secrets. The release job is the only one that reads them.

- `GRYT_ANDROID_KEYSTORE_BASE64`: the upload keystore, base64 encoded.
- `GRYT_ANDROID_KEYSTORE_PASSWORD`
- `GRYT_ANDROID_KEY_ALIAS`
- `GRYT_ANDROID_KEY_PASSWORD`
- `GRYT_PLAY_SERVICE_ACCOUNT`: the service account JSON, with release access to the app in Play.
- `GRYT_ANDROID_UPLOAD_SHA256` (optional): the certificate fingerprint the bundle must be signed with. Set it, so the wrong keystore fails the run instead of Play.

## Push

Store builds have push. The Firebase config is in `android/app/src/main/res/values/push.xml`: the same app id, API key, sender id and project as the React Native app's `google-services.json`, under the resource names the Google services plugin would generate. Firebase reads them when the app starts, so there's no plugin and no secret. A build without them skips push instead of crashing.

## Checking the script

`node --test scripts/playstore-upload.test.mjs` covers the argument checks and what happens when a commit fails, against a fake Play. The upload itself only runs against Play.

The commit isn't retried blindly. If it fails, the script opens a new edit and reads the tracks. If the versionCode is already there as a completed release, the commit went through and its answer got lost, so the run passes.

## iOS signing

`Release iOS` archives unsigned and signs at export, manually, against App Store profiles. Gryt's App Store Connect key has the App Manager role, and automatic signing with it fails on cloud signing. It also makes a new development certificate every run.

`scripts/ios-profiles.mjs` makes or reuses a profile for the app and each extension over the App Store Connect API, for the distribution certificate in the .p12. It reads the bundle ids from the Xcode project. The profiles are named `Gryt CI App Store <bundle id>`, the same names the React Native app's CI uses, so both share them. An unsigned archive carries no entitlements, so each bundle is signed again afterwards with what its `.entitlements` file asks for (`scripts/ios-entitlements.mjs`).

The secrets have the same names as in the React Native repository:

- `GRYT_IOS_ASC_KEY_P8`: the whole .p8 file.
- `GRYT_IOS_ASC_KEY_ID`
- `GRYT_IOS_ASC_ISSUER_ID`
- `GRYT_IOS_DIST_CERT_P12`: the Apple Distribution certificate with its private key, base64 encoded.
- `GRYT_IOS_DIST_CERT_PASSWORD`

`node --test scripts/ios-signing.test.mjs` covers the bundle ids and the entitlements. The rest only runs on a release.
