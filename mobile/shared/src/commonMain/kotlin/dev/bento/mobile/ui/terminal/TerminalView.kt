package dev.bento.mobile.ui.terminal

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import dev.bento.mobile.domain.TerminalSize
import dev.bento.mobile.resources.Res
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.ReceiveChannel
import kotlinx.coroutines.flow.Flow

/** A web view showing [html] that runs the scripts sent down [scripts] and hands what the
 *  page posts to [onMessage]. Each platform brings its own. */
@Composable
internal expect fun WebPage(html: String, scripts: ReceiveChannel<String>, onMessage: (String) -> Unit, modifier: Modifier)

/** The terminal's screen: xterm.js in a [WebPage], written to as [paintings] arrive and
 *  drawn at [size], the terminal's shared one, with letters [fontSize] pixels high until a
 *  pinch changes them ([onZoomed]). Nothing is written before the page is ready. */
@Composable
internal fun TerminalView(
    paintings: Flow<Painting>,
    size: TerminalSize?,
    fontSize: Int,
    onFitted: (TerminalSize) -> Unit,
    onTyped: (String) -> Unit,
    onZoomed: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    // Read once: the page itself follows the pinches after that.
    val page by produceState<String?>(null) { value = Page.atFontSize(terminalPage(), fontSize) }
    val scripts = remember { Channel<String>(Channel.UNLIMITED) }
    val ready = remember { CompletableDeferred<Unit>() }
    val fitted by rememberUpdatedState(onFitted)
    val typed by rememberUpdatedState(onTyped)
    val zoomed by rememberUpdatedState(onZoomed)

    LaunchedEffect(paintings) {
        ready.await()
        paintings.collect { scripts.send(Page.script(it)) }
    }
    LaunchedEffect(size) {
        val shared = size ?: return@LaunchedEffect
        ready.await()
        scripts.send(Page.drawAt(shared))
    }

    val html = page ?: return
    WebPage(html = html, scripts = scripts, modifier = modifier, onMessage = { text ->
        when (val message = PageMessage.read(text)) {
            PageMessage.Ready -> ready.complete(Unit)
            is PageMessage.Typed -> typed(message.text)
            is PageMessage.Fitted -> fitted(message.size)
            is PageMessage.Zoomed -> zoomed(message.fontSize)
            null -> Unit
        }
    })
}

/** The page with xterm.js inside it: it loads nothing from anywhere. */
private suspend fun terminalPage(): String {
    suspend fun file(path: String) = Res.readBytes("files/$path").decodeToString()
    return file("terminal.html")
        .replace("/*XTERM_CSS*/", file("xterm/xterm.css"))
        .replace("/*XTERM_JS*/", file("xterm/xterm.js"))
        .replace("/*FIT_JS*/", file("xterm/xterm-addon-fit.js"))
}
