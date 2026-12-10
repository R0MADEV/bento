package dev.bento.mobile.ui.terminal

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.channels.ReceiveChannel

/** The page reaches the app through `window.BentoBridge.post`. */
private const val BRIDGE = "BentoBridge"

@SuppressLint("SetJavaScriptEnabled")
@Composable
internal actual fun WebPage(html: String, scripts: ReceiveChannel<String>, onMessage: (String) -> Unit, modifier: Modifier) {
    val latest by rememberUpdatedState(onMessage)
    var page by remember { mutableStateOf<WebView?>(null) }

    AndroidView(
        modifier = modifier,
        factory = { context ->
            WebView(context).apply {
                // AndroidView's default WRAP_CONTENT makes the page's viewport as tall as its
                // content: zero, and xterm fits a single row.
                layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                settings.javaScriptEnabled = true
                // Only the page the app brings: nothing to read from the phone, nowhere to go.
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean = true
                }
                val main = Handler(Looper.getMainLooper())
                addJavascriptInterface(
                    object {
                        @JavascriptInterface
                        fun post(text: String) {
                            main.post { latest(text) }
                        }
                    },
                    BRIDGE,
                )
                loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
                page = this
            }
        },
        onRelease = WebView::destroy,
    )

    LaunchedEffect(page) {
        val shown = page ?: return@LaunchedEffect
        for (script in scripts) shown.evaluateJavascript(script, null)
    }
}
