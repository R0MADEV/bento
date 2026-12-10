package dev.bento.mobile.ui.list

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.domain.Terminals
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

/** The Mac's general terminals, or with [task] (its folder) the ones docked to that task,
 *  and opening a new one there. */
class TerminalListModel(private val terminals: Terminals, private val task: String? = null) : ViewModel() {
    private val current = MutableStateFlow<ListState<Terminal>>(ListState.Loading)
    val state: StateFlow<ListState<Terminal>> = current.asStateFlow()

    private val entering = Channel<Terminal>(Channel.BUFFERED)

    /** A terminal just opened, to go into. */
    val opened: Flow<Terminal> = entering.receiveAsFlow()

    /** Called each time the list is shown, so a terminal closed meanwhile is gone. */
    private val refreshing = Latest(viewModelScope)

    fun refresh() {
        refreshing.launch { current.value = listed { terminals.list(task) } }
    }

    fun openNew() {
        viewModelScope.launch {
            attempt { terminals.open(task) }
                .onSuccess { id -> entering.send(Terminal(id = id, title = "", cwd = "")) }
                .onFailure { current.value = ListState.Failed(problemOf(it)) }
        }
    }
}
