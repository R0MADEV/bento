package dev.bento.mobile.ui.terminal

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.UIKitView
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.channels.ReceiveChannel
import platform.CoreGraphics.CGRectMake
import platform.WebKit.WKScriptMessage
import platform.WebKit.WKScriptMessageHandlerProtocol
import platform.WebKit.WKUserContentController
import platform.WebKit.WKWebView
import platform.WebKit.WKWebViewConfiguration
import platform.darwin.NSObject

/** The page reaches the app through `window.webkit.messageHandlers.bento`. */
private const val BRIDGE = "bento"

@OptIn(ExperimentalForeignApi::class)
@Composable
internal actual fun WebPage(html: String, scripts: ReceiveChannel<String>, onMessage: (String) -> Unit, modifier: Modifier) {
    val latest by rememberUpdatedState(onMessage)
    val page = remember {
        val configuration = WKWebViewConfiguration()
        configuration.userContentController.addScriptMessageHandler(MessageHandler { latest(it) }, BRIDGE)
        WKWebView(frame = CGRectMake(0.0, 0.0, 0.0, 0.0), configuration = configuration).apply {
            loadHTMLString(html, baseURL = null)
        }
    }
    // The controller holds its handler strongly: let go of it with the page.
    DisposableEffect(page) {
        onDispose { page.configuration.userContentController.removeScriptMessageHandlerForName(BRIDGE) }
    }

    UIKitView(factory = { page }, modifier = modifier)

    LaunchedEffect(page) {
        for (script in scripts) page.evaluateJavaScript(script, completionHandler = null)
    }
}

private class MessageHandler(private val onMessage: (String) -> Unit) : NSObject(), WKScriptMessageHandlerProtocol {
    override fun userContentController(userContentController: WKUserContentController, didReceiveScriptMessage: WKScriptMessage) {
        val text = didReceiveScriptMessage.body as? String ?: return
        onMessage(text)
    }
}
