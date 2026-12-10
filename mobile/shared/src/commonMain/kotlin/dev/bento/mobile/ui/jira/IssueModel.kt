package dev.bento.mobile.ui.jira

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.Jira
import dev.bento.mobile.domain.JiraIssueView
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

sealed interface IssueState {
    data object Loading : IssueState

    data class Shown(val issue: JiraIssueView) : IssueState

    data class Failed(val problem: Problem) : IssueState
}

/** One issue, [key] of [account]: read, moved and commented on through Jira. */
class IssueModel(private val jira: Jira, private val account: String, private val key: String) : ViewModel() {
    private val current = MutableStateFlow<IssueState>(IssueState.Loading)
    val state: StateFlow<IssueState> = current.asStateFlow()

    private val acting = MutableStateFlow(false)

    /** A move or a comment is on its way: the actions wait for it. */
    val isActing: StateFlow<Boolean> = acting.asStateFlow()

    private val refusal = MutableStateFlow<Problem?>(null)

    /** Why the last move or comment did not happen; the issue stays shown. */
    val actionProblem: StateFlow<Problem?> = refusal.asStateFlow()

    fun refresh() {
        viewModelScope.launch { read() }
    }

    private val saved = Channel<Unit>(Channel.BUFFERED)

    /** A comment got through: what was written can go. Until then it stays, so a refused
     *  one is not lost. */
    val commented: Flow<Unit> = saved.receiveAsFlow()

    fun move(transition: String) = act({ jira.move(account, key, transition) })

    fun comment(text: String) {
        if (text.isBlank()) return
        act({ jira.comment(account, key, text) }, then = { saved.send(Unit) })
    }

    /** Does [change], says so ([then]) and shows the issue as it is now. */
    private fun act(change: suspend () -> Unit, then: suspend () -> Unit = {}) {
        viewModelScope.launch {
            acting.value = true
            refusal.value = null
            attempt { change() }
                .onSuccess { then(); read() }
                .onFailure { refusal.value = problemOf(it) }
            acting.value = false
        }
    }

    /** The issue as Jira has it; what was shown stays until the answer arrives. */
    private suspend fun read() {
        current.value = attempt { jira.issue(account, key) }.fold(
            onSuccess = { IssueState.Shown(it) },
            onFailure = { IssueState.Failed(problemOf(it)) },
        )
    }
}
