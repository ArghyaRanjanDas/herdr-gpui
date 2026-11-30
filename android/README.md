# Sheprd for Android

Native Android client for Sheprd's remote control (`sheprd-remote-control`), built with Jetpack Compose, Material 3 Expressive (Material You dynamic color), and a modular Kotlin/JVM core verified against the repository's Rust test vectors and v2 JSON fixtures.

## Highlights (À la Android)

- **Material 3 Expressive + Dynamic Color:** Adapts to the device wallpaper on Android 12+, supports Light / Dark / System appearance (terminals always stay dark), edge-to-edge drawing, and predictive back gestures.
- **Adaptive Phone, Foldable & Tablet UI:** Material 3 `NavigationBar` on compact phones; `NavigationRail` + split List/Detail layout on foldables, tablets, and desktop windows (`>= 600dp`).
- **End-to-End Trust Model:** Pins each computer's self-signed CA certificate by SHA-256 (`PinnedTrustManager`), refuses cleartext HTTP and redirects, and keeps a hardware-backed EC P-256 `DeviceKey` in Android Keystore (StrongBox when available, TEE fallback).
- **Relay & Post-Quantum Tunnel:** `Noise_IKpsk2_25519_ChaChaPoly_SHA256` + `ML-KEM-768` (FIPS 203) over Sheprd WebSocket relays with a local `127.0.0.1` loopback TLS proxy.
- **Pairing:** CameraX + ZXing QR scanner, paste pairing link, LAN mDNS (`_herdr-remote._tcp.`) via `NsdManager`, and Bluetooth LE (`DD750B9A-9568-4FC3-B357-B7515AE46DED`) with SAS commitment verification.
- **Home, Chats & Rich Effects:** Attention-first sorting, inline `AnswerCard` approvals (`BiometricPrompt` for `allow_always`), Document-style turns, Markdown + `:big[...]` text sizes, bubble effects (`slam`, `loud`, `gentle`, `ink`), full-screen Compose `Canvas` effects (`confetti`, `fireworks`, `lasers`, `balloons`, `love`, `spotlight`, `echo`, `celebration`, `wizz`, `zap`), Agent Activity panel, Session Settings sheet, slash commands, text shortcuts, and photo attachments.
- **Always-Dark Terminal:** High-FPS ANSI cell renderer with pinch-to-zoom, swipe history scroll, customizable 2-row sticky Ctrl/Alt/Esc/Arrow key bar, pane chips, clipboard paste, photo/file upload, and Sheprd actions (Split, Zoom, Move Agent into Chat, Close).
- **Workspaces, Changes & GitHub PRs:** Collapsible computer cards with CPU/MEM gauges and tags, Herdr session groups, repository worktrees, Uncommitted/Branch diff viewer, PR checks with "Send failing log to agent", New Project / New Workspace / New Chat sheets, and direct GitHub GraphQL/REST Pull Requests tab.
- **Voice Commands & TTS:** Android `SpeechRecognizer` live transcription + real-time rule-based `VoiceParser`, `VoicePlan` confirmation card, and on-device `TextToSpeech` / cloud voice provider settings.
- **Android System Integrations:**
  - **Zero-Knowledge Sealed Push Notifications (FCM HTTP v1 + `sheprd-push-relay`):** Hardware-attested Android Keystore P-256 credentials (`POST /v1/attest/android`), locally sealed FCM handles (`platform: "fcm"`), per-computer P-256 `NotifyKeyStore` (ECDH + HKDF-SHA256 + AES-256-GCM verified byte-for-byte against Rust fixtures), data-only FCM decryption (`SheprdFirebaseMessagingService`), inline Question Answer buttons, Direct Reply, Open PR actions, Wizz vibration, clear/dedup handling, Self-Test Push, and Computer Test Push.
  - **Ongoing Live Progress Notifications** (all 5 styles: Private, Minimal, Standard, Complete, Geek) with inline permission actions and `RemoteInput` Direct Reply.
  - **Jetpack Glance Widget** ("Needs You") for the home screen.
  - **Quick Settings Tile** ("Talk to Sheprd").
  - **Android Share Target** (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) for text, URLs, and up to 4 images.
  - **App Shortcuts** for Talk to Sheprd and New Workspace.
  - **Biometric App Lock** (`BiometricPrompt` + `FLAG_SECURE` recents privacy).
  - **Demo Mode:** Explore Studio & MacBook Air sample chats, effects, diffs, PRs, and terminals without pairing a computer.

## Modules

| Path | Responsibility |
| --- | --- |
| `core-tunnel/` | Hybrid `Noise_IKpsk2_25519_ChaChaPoly_SHA256` + `ML-KEM-768` tunnel, padded rekeyed transport records, and stream framing. Verified byte-for-byte against `ios/SheprdRemoteCore/Tests/SheprdTunnelTests/Fixtures/tunnel/`. |
| `core-model/` | Complete v2 JSON API & live WebSocket models, `Transcript` + `Change` reducer, `ChatCommand`, `AgentMessage` rich effects & Markdown parser, `PairingLink`, `Fingerprint`, `SessionMessage`, `AgentSort`, `HomeRow`, `DemoData`. Verified against `Fixtures/v2/` & `Fixtures/v2/reducer/`. |
| `core-nearby/` | Nearby pairing SAS commitment protocol (ECDH P-256 + HKDF-SHA256 + AES-256-GCM), BLE chunk framing, and mDNS TXT parsing. Verified against `Fixtures/nearby/`. |
| `core-relay/` | Relay protocol (P-256 dial/listen/pairing proofs, u16 framing) and local loopback `RelayProxy`. Verified against `crates/sheprd-relay/vectors/`. |
| `core-terminal/` | Terminal key encoder (Herdr syntax), customizable 2-row key layout, cell selection, and grid metrics. |
| `core-github/` | Direct GitHub GraphQL/REST client, Device Flow sign-in, leased token support, PR filtering/sorting/search. |
| `core-voice/` | Real-time rule-based `VoiceParser`, `VoicePlan`, and speech provider configuration. |
| `core-fleet-log/` | Kotlin/JNI bridge to `crates/sheprd-fleet-ffi` (`tools/build-fleet-ffi.sh`). |
| `app/` | Jetpack Compose Material 3 Android application, Pinned TLS, Android Keystore, Glance widget, Quick Settings tile, Share target, and Live Progress notifications. |

## Build & Test

Requires JDK 21 and Android SDK 35 (`ANDROID_HOME` or `android/local.properties`).

```sh
# Run all pure-JVM unit tests (verifies against Rust fixtures, no emulator needed)
just android-test

# Assemble debug APK (android/app/build/outputs/apk/debug/app-debug.apk)
just android-build

# Optional: build Rust sheprd-fleet-ffi shared libraries for Android ABIs (needs Android NDK + cargo-ndk)
just android-fleet-ffi
```

## Push Relay Setup (Dual APNs + FCM)

`crates/sheprd-push-relay` supports APNs (iOS), FCM HTTP v1 (Android), or both simultaneously from the same `--secrets DIR`:

- `apns/config.json` + `apns/AuthKey.p8` (iOS)
- `fcm/config.json` (`package_name`, `signature_digests`, `sandbox`, optional `allow_software_attestation`), `fcm/service-account.json` (Google Cloud / Firebase service account JSON), and `fcm/attestation-roots.pem` (Android hardware attestation root CAs)
- `relay-key.pem`, optional `relay-key-previous.pem`, and `credential-secret`

To enable live FCM delivery in a release APK, place your Firebase `google-services.json` in `android/app/` (debug and CI builds compile cleanly without it).

## Installing & CI Releases

`.github/workflows/android.yml` builds and tests Android on pull requests and publishes installable GitHub prereleases (`android-v<YYYYMMDD>.<run>`) from `main`:

- **Direct install:** Open the latest `Sheprd Android` prerelease on GitHub Releases from your Android device, tap the `.apk` asset, and install it (or track the repo in Obtainium).
- **Signed release builds & Play Store `.aab`:** Configure these secrets in the repository's `android` GitHub Environment:
  - `ANDROID_KEYSTORE_BASE64` — base64-encoded PKCS12/JKS upload/release keystore (`base64 -i release.keystore | tr -d '\n'`)
  - `ANDROID_KEYSTORE_PASSWORD` — keystore password
  - `ANDROID_KEY_ALIAS` — signing key alias
  - `ANDROID_KEY_PASSWORD` — signing key password
  - `ANDROID_GOOGLE_SERVICES_JSON_BASE64` (optional) — base64-encoded `android/app/google-services.json` for FCM push notifications

Once the keystore secrets are configured, CI signs both `Sheprd-android-<version>.apk` (sideloading) and `Sheprd-android-<version>.aab` (Google Play Console), verifies the APK signature with `apksigner`, prints the signing certificate's SHA-256 digest (for `sheprd-push-relay`'s `fcm/config.json` `signature_digests`), and attaches GitHub build provenance attestations.
