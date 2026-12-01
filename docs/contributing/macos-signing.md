# Signing the macOS build

The release workflow signs the macOS app with a Developer ID certificate, under the hardened runtime, and has Apple notarize it. Local builds without a signing identity stay unsigned.

## One-time setup

1. **Certificate.** In Keychain Access, choose Certificate Assistant, Request a Certificate From a Certificate Authority, saved to disk. In the developer account's Certificates, IDs & Profiles, create a **Developer ID Application** certificate from that request (only the Account Holder can), then download and open it. In Keychain Access, My Certificates, export it with its private key as a `.p12` with a password, then run `openssl base64 -A -in Wis.p12 -out Wis.p12.txt`.
2. **Notarization key.** In App Store Connect, Users and Access, Integrations, add a key with Developer access. Note the Issuer ID above the table and the key's Key ID, and download the `.p8` (Apple offers it only once).
3. **Repository secrets** (Settings, Secrets and variables, Actions):

   | Secret | Value |
   | --- | --- |
   | `APPLE_CERTIFICATE` | the contents of `Wis.p12.txt` |
   | `APPLE_CERTIFICATE_PASSWORD` | the `.p12` password |
   | `APPLE_API_ISSUER` | the Issuer ID |
   | `APPLE_API_KEY` | the Key ID |
   | `APPLE_API_PRIVATE_KEY` | the contents of the `.p8` file |

   Then remove the `.p12`, `Wis.p12.txt` and the `.p8` from disk, or keep them only in a password manager.

The release's "Prepare macOS signing" step fails when any secret is missing, then writes the key to a temporary file for Tauri. Tauri imports the certificate into a keychain of its own, signs, notarizes and staples the app, and signs the `.dmg`. Tauri does not notarize the `.dmg` ([tauri#7533](https://github.com/tauri-apps/tauri/issues/7533)), so "Notarize the macOS disk image" does, staples it and replaces the uploaded copy, after checking that the app carries a Developer ID signature and a stapled ticket. The Windows and Linux legs get none of the secrets.

## Entitlements

`crates/shell/src-tauri/wis.entitlements` (`bundle.macOS.entitlements`) grants the camera and microphone, which the hardened runtime blocks otherwise. Nothing else needs one: WebKit's JIT runs in WebKit's own processes, the Swift bridge is linked in, and the document, deck and table helpers run the app's own binary. Sites get no location today; offering it would need `com.apple.security.personal-information.location` and an `NSLocationUsageDescription`.

## The first signed build

A signed app is a new code identity to macOS, so it asks again for the camera, microphone and speech recognition, and asks once to use the vault's Keychain item (choose Always Allow).

## Passkeys

Passkeys need the managed entitlement `com.apple.developer.web-browser.public-key-credential` (macOS 13.3+). Apple grants it to the Account Holder of an organisation's account through the [macOS Browsers Passkeys request form](https://developer.apple.com/contact/request/macos-browsers-passkeys/), reviewing each app against its browser criteria. Once granted, in one change:

1. Enable it on the `app.myk.wis` App ID and create a Developer ID provisioning profile for that App ID.
2. Embed the profile with `bundle.macOS.files`: `{"embedded.provisionprofile": "<path>"}`. The build fails when the file is missing, so CI writes it from a secret.
3. Add the key to `wis.entitlements`, with `com.apple.application-identifier` (`<team id>.app.myk.wis`) and `com.apple.developer.team-identifier` (`<team id>`).

A restricted entitlement without a matching embedded profile stops the app launching.
