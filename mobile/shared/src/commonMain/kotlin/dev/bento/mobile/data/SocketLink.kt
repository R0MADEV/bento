package dev.bento.mobile.data

import dev.bento.mobile.domain.TerminalLink
import io.ktor.client.plugins.websocket.DefaultClientWebSocketSession
import io.ktor.websocket.Frame
import io.ktor.websocket.close
import io.ktor.websocket.readText
import kotlinx.coroutines.channels.consumeEach
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow

/** A terminal's socket over Ktor. The daemon sends text; binary frames are decoded too. */
internal class SocketLink(private val session: DefaultClientWebSocketSession) : TerminalLink {
    override val incoming: Flow<String> = flow {
        session.incoming.consumeEach { frame ->
            when (frame) {
                is Frame.Text -> emit(frame.readText())
                is Frame.Binary -> emit(frame.data.decodeToString())
                else -> Unit
            }
        }
    }

    override suspend fun send(text: String) = session.send(Frame.Text(text))

    override suspend fun close() = session.close()
}
