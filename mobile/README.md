# Bento mobile

The phone app for Android and iOS: Kotlin Multiplatform + Compose Multiplatform.
The Mac's daemon is its only backend. The phone runs none of Bento's core; it
asks the daemon, over Tailscale, and paints what it answers.

## Layout

```
contract/     Examples of what travels between daemon and app. The daemon's
              tests (bento-daemon/src/remote/wire.rs) and the app's
              (ContractTest) check the same files.
shared/       Everything but the platforms' entry points:
  domain/       Models, the socket protocol, pure rules, and the ports the
                rest depends on (Terminals, TerminalConnector, PairingStore).
  data/         The ports over Ktor: the daemon's HTTP API and its sockets.
  ui/           View models (tested) and Compose screens. The terminal is
                xterm.js in a web view (files/terminal.html); the app owns
                its socket.
androidApp/   Entry point + the pairing in the Android Keystore.
iosApp/       Entry point + the pairing in the Keychain (Swift).
```

## Commands

```
./gradlew :shared:jvmTest                        # the shared tests (signal: mobile_test)
./gradlew :androidApp:assembleDebug              # Android APK
open iosApp/iosApp.xcodeproj                     # iOS (builds the shared framework itself)
```

Pairing: paste the link the desktop's Remote control shows
(`http://<mac>:<port>/?token=…`).
