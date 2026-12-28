package dev.bento.mobile.ui.review

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.ReviewFrame
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.domain.Reviews
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** One review as it is being heard. */
data class RunView(
    /** The daemon's report: its document, once it sends it; empty until then. */
    val text: String = "",
    val stage: ReviewFrame.Batch? = null,
    val synthesis: Boolean = false,
    /** What the agent is looking at now. */
    val tool: String? = null,
    val errors: List<String> = emptyList(),
    val ended: Boolean = false,
    /** The review as the daemon lists it: what it compares and how it is doing. */
    val run: ReviewRun? = null,
    val problem: Problem? = null,
)

/** Review [id], followed from its first line. The review is the
 *  daemon's: leaving the screen only stops following it, and only [cancel] stops it. */
class RunModel(private val reviews: Reviews, private val id: String) : ViewModel() {
    private val current = MutableStateFlow(RunView())
    val state: StateFlow<RunView> = current.asStateFlow()

    private val following = Latest(viewModelScope)

    /** Hears it from the start: called again, it starts over rather than doubling it. */
    fun follow() {
        viewModelScope.launch { readRun() }
        following.launch {
            current.update { RunView(run = it.run) }
            val failure = attempt { reviews.follow(id).collect(::hear) }.exceptionOrNull()
            if (failure != null) current.update { it.copy(problem = problemOf(failure)) }
        }
    }

    fun cancel() {
        viewModelScope.launch {
            val failure = attempt { reviews.cancel(id) }.exceptionOrNull()
            current.update { it.copy(problem = failure?.let(::problemOf)) }
            readRun()
        }
    }

    private suspend fun hear(frame: ReviewFrame) {
        when (frame) {
            is ReviewFrame.Document -> current.update { it.copy(text = frame.text) }
            is ReviewFrame.Batch -> current.update { it.copy(stage = frame, tool = null) }
            is ReviewFrame.Synthesis -> current.update { it.copy(synthesis = true, tool = null) }
            is ReviewFrame.Tool -> current.update { it.copy(tool = frame.text) }
            is ReviewFrame.Error -> current.update { it.copy(errors = it.errors + frame.text) }
            is ReviewFrame.Done -> ended()
            // Only the daemon's document is the report: its pieces are not put together here.
            is ReviewFrame.Run, is ReviewFrame.Session, is ReviewFrame.Text -> {}
        }
    }

    private suspend fun ended() {
        current.update { it.copy(ended = true, tool = null) }
        readRun()
    }

    /** Its row as the daemon lists it. The daemon has no single-review read, so the whole
     *  overview is asked and the row picked out of it. */
    private suspend fun readRun() {
        val overview = attempt { reviews.overview() }.getOrNull() ?: return
        val run = rowOf(overview.groups) ?: return
        current.update { it.copy(run = run) }
    }

    private fun rowOf(groups: List<ReviewGroup>): ReviewRun? {
        for (group in groups) {
            val row = group.rows.firstOrNull { it.id == id }
            if (row != null) return row
        }
        return null
    }
}
