package dev.bento.mobile.ui.terminal

import androidx.compose.runtime.Composable

// The jvm target only runs the shared tests: there are no phone bars to hide.
@Composable
internal actual fun FullScreen(isOn: Boolean) = Unit
