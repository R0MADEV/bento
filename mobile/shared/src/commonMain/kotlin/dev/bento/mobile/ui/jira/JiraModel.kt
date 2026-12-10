package dev.bento.mobile.ui.jira

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.Jira
import dev.bento.mobile.domain.JiraAccount
import dev.bento.mobile.domain.JiraBoard
import dev.bento.mobile.domain.JiraLane
import dev.bento.mobile.domain.JiraPerson
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.listed
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Whose issues are shown: the account's own open ones, or a board's. */
sealed interface JiraSource {
    data object Mine : JiraSource

    data class Board(val id: Long, val name: String) : JiraSource
}

data class JiraState(
    val accounts: List<JiraAccount> = emptyList(),
    /** None when the Mac has no Jira account saved. */
    val account: JiraAccount? = null,
    val source: JiraSource = JiraSource.Mine,
    /** On a board, the person whose issues are shown; none is everyone. */
    val assignee: String? = null,
    val lanes: ListState<JiraLane> = ListState.Loading,
    /** The people with issues on the board, and which of them is the account's user. */
    val people: List<JiraPerson> = emptyList(),
    val me: String? = null,
)

/** Jira's board, as the desktop's panel shows it: an account, whose issues, and their lanes.
 *  It opens where the last client left it (`bento_jira::choice`) and keeps what is chosen
 *  here for the others. */
class JiraModel(private val jira: Jira) : ViewModel() {
    private val current = MutableStateFlow(JiraState())
    val state: StateFlow<JiraState> = current.asStateFlow()

    private val boardList = MutableStateFlow<ListState<JiraBoard>>(ListState.Loading)

    /** The account's boards, to choose one from. */
    val boards: StateFlow<ListState<JiraBoard>> = boardList.asStateFlow()

    private val loading = Latest(viewModelScope)

    /** Called each time the board is shown: the accounts, then the lanes, read again. */
    fun refresh() {
        loading.launch {
            val accounts = attempt { jira.accounts() }.getOrElse { failure ->
                current.update { it.copy(lanes = ListState.Failed(problemOf(failure))) }
                return@launch
            }
            val shown = current.value.account?.id?.let { id -> accounts.firstOrNull { it.id == id } }
            // Which one is the core's (`bento_jira::choice::opening`), as for every client.
            val opening = shown ?: accounts.firstOrNull { it.opening }
            current.update { it.copy(accounts = accounts, account = opening) }
            if (opening == null) {
                current.update { it.copy(lanes = ListState.Listed(emptyList())) }
                return@launch
            }
            if (shown == null) current.update { it.copy(source = sourceOf(opening.board), assignee = null) }
            readLanes()
        }
    }

    /** Another account, on the board the daemon says it shows (the list read earlier may be
     *  old: chosen since, here or in another client), and from now on the one in use. */
    fun pick(account: JiraAccount) {
        loading.launch {
            val accounts = attempt { jira.accounts() }.getOrNull()
            val opening = accounts?.firstOrNull { it.id == account.id } ?: account
            current.update { it.copy(accounts = accounts ?: it.accounts, account = opening, source = sourceOf(opening.board), assignee = null) }
            keep()
            readLanes()
        }
    }

    /** Another board, or the open issues, kept for every client; it starts with everyone. */
    fun show(source: JiraSource) {
        current.update { it.copy(source = source, assignee = null) }
        keep()
        load()
    }

    /** Only [assignee]'s issues on the board; none is everyone. */
    fun filter(assignee: String?) {
        current.update { it.copy(assignee = assignee) }
        load()
    }

    private val searching = Latest(viewModelScope)

    /** The boards whose name has [filter]; an answer to an older search is dropped. */
    fun loadBoards(filter: String = "") {
        val account = current.value.account ?: return
        searching.launch { boardList.value = listed { jira.boards(account.id, filter.trim()) } }
    }

    private fun sourceOf(board: JiraBoard?): JiraSource = board?.let { JiraSource.Board(it.id, it.name) } ?: JiraSource.Mine

    /** Best effort: a choice not kept only means another client opens elsewhere. */
    private fun keep() {
        val chosen = current.value
        val account = chosen.account ?: return
        val board = (chosen.source as? JiraSource.Board)?.let { JiraBoard(it.id, it.name) }
        viewModelScope.launch { attempt { jira.choose(account.id, board) } }
    }

    /** The lanes of what is chosen now; an answer to an older choice is dropped. */
    private fun load() {
        loading.launch { readLanes() }
    }

    private suspend fun readLanes() {
        val chosen = current.value
        val account = chosen.account ?: return
        val board = (chosen.source as? JiraSource.Board)?.id
        current.update { it.copy(lanes = ListState.Loading) }
        attempt { jira.board(account.id, board, chosen.assignee) }.fold(
            onSuccess = { view -> current.update { it.copy(lanes = ListState.Listed(view.lanes), people = view.people, me = view.me) } },
            onFailure = { failure -> current.update { it.copy(lanes = ListState.Failed(problemOf(failure))) } },
        )
    }
}
