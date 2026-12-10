package dev.bento.mobile.ui.terminal

import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import kotlinx.coroutines.channels.ReceiveChannel

/** The JVM target only runs the shared tests: it has no web view to show. */
@Composable
internal actual fun WebPage(html: String, scripts: ReceiveChannel<String>, onMessage: (String) -> Unit, modifier: Modifier) {
    Box(modifier)
}
