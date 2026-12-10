package dev.bento.mobile.domain

import io.ktor.http.encodeURLParameter
import io.ktor.http.parseUrl
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The daemon on the Mac the app talks to, and the token it asked for. */
@Serializable
data class Pairing(val baseUrl: String, val token: String) {

    /** As the platform's secure store keeps it. */
    fun encode(): String = Json.encodeToString(this)

    /** The socket a terminal's bytes travel through. */
    fun socketUrl(terminalId: String): String {
        val scheme = if (baseUrl.startsWith("https://")) "wss" else "ws"
        return "$scheme://${baseUrl.substringAfter("://")}/ws/${terminalId.encodeURLParameter()}?token=${token.encodeURLParameter()}"
    }

    companion object {
        private val SCHEMES = setOf("http", "https")

        /** What [encode] kept, or null when it is not that. */
        fun decode(text: String): Pairing? = runCatching { Json.decodeFromString<Pairing>(text) }.getOrNull()


        /** The link the desktop's remote control shows (`http://<ip>:<port>/?token=…`), or null
         *  when [text] is not one. It is typed or pasted by hand, so nothing is assumed. */
        fun parse(text: String): Pairing? {
            val url = parseUrl(text.trim()) ?: return null
            val token = url.parameters["token"].orEmpty()
            val isUsable = url.protocol.name in SCHEMES && url.host.isNotBlank() && token.isNotBlank()
            if (!isUsable) return null
            val hasOwnPort = url.specifiedPort != 0 && url.specifiedPort != url.protocol.defaultPort
            val port = if (hasOwnPort) ":${url.specifiedPort}" else ""
            return Pairing(baseUrl = "${url.protocol.name}://${url.host}$port", token = token)
        }
    }
}
