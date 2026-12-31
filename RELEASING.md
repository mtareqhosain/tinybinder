# Releasing

1. Move the "Unreleased" notes in `CHANGELOG.md` under the new version.
2. Set the same version in `Cargo.toml` (`[workspace.package]`). Run `cargo check` to update `Cargo.lock`.
3. Run `just check`.
4. Commit, then tag and push: `git tag v0.2.0 && git push origin main v0.2.0`.

The `release` workflow builds installers for macOS, Windows and Linux and attaches them to a draft GitHub release. Review it, then publish.

The build is ad-hoc signed and not notarised, so macOS warns on first start. Removing the warning needs an Apple Developer ID.

## Notarizing

Needed once to share the app without macOS warnings. Apple Silicon build only.

### One-time setup

1. Get a **Developer ID Application** certificate from your Apple Developer Program account (the Account Holder can create it) and note the 10-character Team ID. It must be in your login Keychain with its private key: create the certificate request on this Mac (Keychain Access, Certificate Assistant), or import a `.p12` from whoever holds it.
2. Check it is there. The output is the exact signing name used below:

   ```sh
   security find-identity -v -p codesigning
   ```

3. Create an app-specific password at <https://account.apple.com> (Sign-In and Security).
4. Save the notary login in your Keychain. It prompts for that password; never put it in a file, a script or this repo:

   ```sh
   xcrun notarytool store-credentials tinybinder --apple-id <your-apple-id> --team-id <TEAMID>
   ```

### Every release

1. Build signed with your certificate:

   ```sh
   export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
   APPLE_SIGNING_IDENTITY="Developer ID Application: <name> (<TEAMID>)" cargo tauri build
   ```

2. Send it to Apple and wait for `status: Accepted`:

   ```sh
   DMG=target/release/bundle/dmg/TinyBinder_0.1.0_aarch64.dmg   # version from Cargo.toml
   xcrun notarytool submit "$DMG" --keychain-profile tinybinder --wait
   ```

3. Attach the ticket and check it:

   ```sh
   xcrun stapler staple "$DMG"
   xcrun stapler validate "$DMG"
   spctl -a -t open --context context:primary-signature -v "$DMG"   # expect: accepted
   ```

If the status is `Invalid`, read the reasons with the submission ID that `submit` printed:

```sh
xcrun notarytool log <submission-id> --keychain-profile tinybinder
```
