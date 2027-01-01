# Android release

The `Android` workflow builds the native app on every PR that touches it. Run by hand from `main`, it also signs the bundle and uploads it to a Play track. iOS is handled separately.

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

`node --test scripts/playstore-upload.test.mjs` covers the argument checks. The upload itself only runs against Play.
