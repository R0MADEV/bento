package dev.bento.mobile

import androidx.compose.ui.window.ComposeUIViewController
import dev.bento.mobile.domain.PairingStore
import dev.bento.mobile.ui.BentoApp

/** What the iOS app shows; it brings where the pairing is kept (the Keychain). */
fun MainViewController(store: PairingStore) = ComposeUIViewController { BentoApp(store, UserDefaultsPreferences) }
