package dev.bento.mobile.ui.terminal

import dev.bento.mobile.domain.TerminalSize
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** What the terminal page (xterm.js in a web view, `files/terminal.html`) tells the app. */
sealed interface PageMessage {
    /** The page is loaded and can be written to. */
    data object Ready : PageMessage

    data class Typed(val text: String) : PageMessage

    /** How many rows and columns fit on the phone. */
    data class Fitted(val size: TerminalSize) : PageMessage

    /** A pinch ended, leaving the letters at [fontSize] pixels. */
    data class Zoomed(val fontSize: Int) : PageMessage

    companion object {
        fun read(text: String): PageMessage? = runCatching {
            val message = Json.parseToJsonElement(text).jsonObject
            when (message.text("kind")) {
                "ready" -> Ready
                "typed" -> Typed(message.text("text"))
                "fitted" -> Fitted(TerminalSize(rows = message.number("rows"), cols = message.number("cols")))
                "zoomed" -> Zoomed(message.number("fontSize"))
                else -> null
            }
        }.getOrNull()

        private fun JsonObject.text(name: String): String = getValue(name).jsonPrimitive.content

        private fun JsonObject.number(name: String): Int = getValue(name).jsonPrimitive.int
    }
}

/** The calls the app makes into the terminal page. */
object Page {
    const val DEFAULT_FONT_SIZE = 11

    fun script(painting: Painting): String = when (painting) {
        is Painting.Write -> "bento.write(${literal(painting.text)});"
        Painting.Reset -> "bento.reset();"
    }

    /** Draw at the terminal's shared size. */
    fun drawAt(size: TerminalSize): String = "bento.drawAt(${size.rows},${size.cols});"

    /** The page drawing its letters [fontSize] pixels high from the start (the page keeps
     *  them within its limits). */
    fun atFontSize(page: String, fontSize: Int): String = page.replace("var FONT_SIZE = 11;", "var FONT_SIZE = $fontSize;")

    /** [text] as one JavaScript string literal: whatever the terminal prints stays data. */
    private fun literal(text: String): String =
        // JSON is JavaScript, but older engines end a line on these two even inside a string.
        Json.encodeToString(text).replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
}
