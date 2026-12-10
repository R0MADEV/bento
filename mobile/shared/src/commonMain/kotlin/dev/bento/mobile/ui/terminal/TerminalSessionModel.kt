package dev.bento.mobile.ui.terminal

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.Backoff
import dev.bento.mobile.domain.FromDaemon
import dev.bento.mobile.domain.TerminalConnector
import dev.bento.mobile.domain.TerminalLink
import dev.bento.mobile.domain.TerminalSize
import dev.bento.mobile.domain.Terminals
import dev.bento.mobile.domain.ToDaemon
import dev.bento.mobile.ui.attempt
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the terminal view is told to do. */
sealed interface Painting {
    data class Write(val text: String) : Painting

    /** Clear the screen: the daemon is about to replay it. */
    data object Reset : Painting
}

data class SessionState(
    val title: String,
    val isConnected: Boolean = false,
    val hasExited: Boolean = false,
    /** The terminal's one shared size, which every client draws at. */
    val size: TerminalSize? = null,
)

/** One terminal on the Mac, kept connected while its screen is open: its output goes to
 *  the view, what is typed goes to the daemon. Like the web client, it draws at the size
 *  the daemon says and asks for its own when it is the one being used. */
class TerminalSessionModel(
    private val id: String,
    title: String,
    private val connector: TerminalConnector,
    private val terminals: Terminals,
) : ViewModel() {
    private val current = MutableStateFlow(SessionState(title))
    val state: StateFlow<SessionState> = current.asStateFlow()

    private val painting = Channel<Painting>(Channel.UNLIMITED)
    val paintings: Flow<Painting> = painting.receiveAsFlow()

    private val outgoing = Channel<String>(Channel.UNLIMITED)
    private var ownSize: TerminalSize? = null

    init {
        viewModelScope.launch { stayConnected() }
    }

    /** The view measured how many rows and columns fit on the phone. */
    fun fitted(size: TerminalSize) {
        // A resize reaches the shell as a SIGWINCH and prompts repaint on it: only real changes.
        if (size == ownSize) return
        ownSize = size
        if (current.value.isConnected) outgoing.trySend(ToDaemon.resize(size))
    }

    /** Typing makes this the client in use, so it takes the size back first. */
    fun type(text: String) {
        if (!current.value.isConnected) return
        val own = ownSize
        val isOtherSize = own != null && own != current.value.size
        if (isOtherSize) outgoing.trySend(ToDaemon.resize(own))
        outgoing.trySend(text)
    }

    fun closeTerminal() {
        viewModelScope.launch {
            attempt { terminals.close(id) }
            current.update { it.copy(hasExited = true, isConnected = false) }
        }
    }

    private suspend fun stayConnected() {
        var pause = Backoff.FIRST
        var hasPainted = false
        while (!current.value.hasExited) {
            val link = attempt { connector.connect(id) }.getOrNull()
            if (link != null) {
                // A reconnection replays the scrollback: on a clean screen, not on top.
                if (hasPainted) painting.send(Painting.Reset)
                hasPainted = true
                pause = Backoff.FIRST
                attempt { converse(link) }
                dropUnsent()
                current.update { it.copy(isConnected = false) }
            }
            if (current.value.hasExited) return
            delay(pause)
            pause = Backoff.next(pause)
        }
    }

    /** Talks over [link] until it closes. */
    private suspend fun converse(link: TerminalLink) = try {
        coroutineScope {
            current.update { it.copy(isConnected = true) }
            ownSize?.let { link.send(ToDaemon.resize(it)) }
            val sending = launch { for (text in outgoing) link.send(text) }
            link.incoming.collect(::receive)
            sending.cancel()
        }
    } finally {
        withContext(NonCancellable) { attempt { link.close() } }
    }

    private suspend fun receive(text: String) {
        when (val message = FromDaemon.read(text)) {
            is FromDaemon.Output -> painting.send(Painting.Write(message.text))
            is FromDaemon.Size -> current.update { it.copy(size = message.size) }
            is FromDaemon.Title -> current.update { it.copy(title = message.value) }
            FromDaemon.Exit -> current.update { it.copy(hasExited = true) }
        }
    }

    /** What was typed for a socket that closed is not sent to the next one. */
    private fun dropUnsent() {
        do {
            val dropped = outgoing.tryReceive()
        } while (dropped.isSuccess)
    }
}
