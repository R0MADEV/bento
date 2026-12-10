package dev.bento.mobile.ui.tasks

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.Agents
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.listed
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

/** The sessions agents left in the task at [task], and resuming one in a terminal of the task. */
class AgentsModel(private val agents: Agents, private val task: String) : ViewModel() {
    private val current = MutableStateFlow<ListState<AgentSession>>(ListState.Loading)
    val state: StateFlow<ListState<AgentSession>> = current.asStateFlow()

    private val entering = Channel<Terminal>(Channel.BUFFERED)

    /** The terminal a resumed session opened, to go into. */
    val opened: Flow<Terminal> = entering.receiveAsFlow()

    private val refreshing = Latest(viewModelScope)

    fun refresh() {
        refreshing.launch { current.value = listed { agents.sessions(task) } }
    }

    fun resume(session: AgentSession) {
        viewModelScope.launch {
            attempt { agents.resume(task, session.agent, session.id) }
                .onSuccess { id -> entering.send(Terminal(id = id, title = session.agent, cwd = "")) }
                .onFailure { current.value = ListState.Failed(problemOf(it)) }
        }
    }
}
