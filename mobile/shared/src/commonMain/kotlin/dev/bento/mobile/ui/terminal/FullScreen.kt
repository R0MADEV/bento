package dev.bento.mobile.ui.terminal

import androidx.compose.runtime.Composable

/** While [isOn], the phone's own bars (status, navigation) are hidden; a swipe from the
 *  edge shows them for a moment, and they come back when this leaves the screen. */
@Composable
internal expect fun FullScreen(isOn: Boolean)
