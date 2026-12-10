package dev.bento.mobile.domain

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/** A terminal's grid. */
data class TerminalSize(val rows: Int, val cols: Int)

/** What comes down a terminal's socket: a control message (`mobile/contract/socket.json`)
 *  or, for anything else, the terminal's own output. */
sealed interface FromDaemon {
    data class Output(val text: String) : FromDaemon

    /** The terminal's one shared size: every client draws at it. */
    data class Size(val size: TerminalSize) : FromDaemon

    data class Title(val value: String) : FromDaemon

    data object Exit : FromDaemon

    companion object {
        fun read(text: String): FromDaemon {
            // Cheap check first: almost everything is output.
            if (!text.startsWith("{")) return Output(text)
            val message = runCatching { Json.parseToJsonElement(text).jsonObject }.getOrNull() ?: return Output(text)
            return control(message) ?: Output(text)
        }

        private fun control(message: JsonObject): FromDaemon? = runCatching {
            when (message["type"]?.jsonPrimitive?.content) {
                "size" -> Size(TerminalSize(rows = message.int("rows"), cols = message.int("cols")))
                "title" -> Title(message.getValue("value").jsonPrimitive.content)
                "exit" -> Exit
                else -> null
            }
        }.getOrNull()

        private fun JsonObject.int(name: String): Int = getValue(name).jsonPrimitive.int
    }
}

/** What goes up a terminal's socket besides what is typed. */
object ToDaemon {
    fun resize(size: TerminalSize): String = buildJsonObject {
        put("type", "resize")
        put("rows", size.rows)
        put("cols", size.cols)
    }.toString()
}
