package dev.bento.mobile.ui.terminal

import androidx.compose.runtime.Composable

// iOS hides the status bar in landscape on its own; the home indicator stays.
@Composable
internal actual fun FullScreen(isOn: Boolean) = Unit
