# TestFlight builds

`.github/workflows/ios-testflight.yml` uploads the iPhone app to TestFlight every night that has something new.

## Set up Apple once

1. In App Store Connect, open Users and Access, Integrations, App Store Connect API, Team Keys. Make a key with the role **Admin**. Apple signs the app only for an Admin key.
2. In GitHub, open Settings, Environments, `ios-testflight` and add three secrets:
   - `ASC_KEY_ID`: the Key ID.
   - `ASC_ISSUER_ID`: the Issuer ID above the list of keys.
   - `ASC_KEY_P8`: the whole text of the downloaded `.p8` file.
3. Run a release once. It registers the bundle id `dev.usetroupe.ios` and stops, because the app record is still missing.
4. In App Store Connect, open Apps, +, New App. Choose iOS, the bundle id `dev.usetroupe.ios`, the SKU `dev.usetroupe.ios` and full access. Apple has no API for this step.
5. Run the check. It only reads, and it is green when nothing is missing.

`APPLE_TEAM_ID` is already a repository secret.

When Apple refuses the key, the check says which secret does not look right, without printing it. It also asks Apple once more with the [token of an individual key](https://developer.apple.com/documentation/appstoreconnectapi/generating-tokens-for-api-requests). If Apple takes that one, the key is not a Team Key. Apple never says which part of a refused key is wrong, so otherwise the check lists what is left.

## Run it

```sh
gh workflow run ios-testflight.yml --ref feat/ios -f mode=check     # what is missing
gh workflow run ios-testflight.yml --ref feat/ios -f mode=release   # the nightly
gh workflow run ios-testflight.yml --ref <branch> -f mode=archive   # build only, no Apple keys
```

GitHub runs `schedule` only from the default branch, so a timer outside GitHub starts the nightly.

## What a release does

1. **Plan.** It uploads when files in `apps/ios` or `apps/android` changed since the last build, or when that build is 30 days old. TestFlight builds stop working after 90 days.
2. **Archive.** It builds the app without a signature and without Apple keys. An automatic signature here would make a new development certificate on every fresh runner. It stops when `Info.plist` has no `ITSAppUsesNonExemptEncryption`, or when an entitlement uses a build setting it does not know. The job also stops, before the archive is kept for the upload, when the app has no `PrivacyInfo.xcprivacy` or makes a call that Apple wants a reason for and the file gives none (`apps/ios/ci/privacy.py`).
3. **Upload.** `xcodebuild -exportArchive` signs with the team's cloud-managed distribution certificate. Apple keeps that certificate, so no run makes, stores or revokes one. The first export stays on the runner. A second one uploads the same archive, only when the entitlements in the first match what the project declares.
4. **Distribute.** It waits for Apple, writes "What to Test" from the commits, and adds the build to the internal group `Team`. The first time it makes that group and invites the Account Holder. After that its testers are yours to manage. This step runs every night and only does what is not done yet.

The build number is `<run number>.<attempt>` of the workflow, so it always goes up and leads back to the run and its commit. Renaming the workflow file restarts the run number, and the plan step then stops with an error.

## Testers outside the team

Make an external group named `Nightly` in TestFlight and create its public link there. The workflow then sends builds to Apple's review and adds them to the group. It never switches the public link on or off. When Apple rejects a build, the runs are red until a newer build is approved.

Apple asks for this first, in TestFlight, Test Information:

| Field | In the API |
| --- | --- |
| Beta app description | `betaAppLocalizations.description` |
| Feedback email | `betaAppLocalizations.feedbackEmail` |
| Contact first name, last name, phone, email | `betaAppReviewDetails.contact*` |
| Whether the reviewer must sign in, with name and password | `betaAppReviewDetails.demoAccount*` |
| Review notes | `betaAppReviewDetails.notes` |

The API can write all of them. The workflow does not, because they are personal details and promises to Apple. It names the ones that are empty. The app is of little use without a computer that runs Troupe, so the review notes must tell the reviewer how to reach a demo one.

## Encryption

`ITSAppUsesNonExemptEncryption` should be `false` in the app's `Info.plist`. **This is the owner's declaration to Apple. The owner confirms it.**

The app encrypts its relay traffic end to end with P-256, AES-256-GCM and SHA-256 from CryptoKit, stores secrets with the Security framework, and uses the system's TLS. Apple asks for no documents when encryption is ["limited to that within the Apple operating system"](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/), and [the key is `NO`](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations) for encryption that is exempt from documents. Apple adds that such an app may still need a yearly self-classification report to the US government.

The answer changes if the app ever bundles its own encryption, such as OpenSSL or an encrypted database.

## Tests

```sh
cd apps/ios/testflight && node --test
```
