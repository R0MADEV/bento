package dev.bento.mobile.ui.tasks

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.DiffLine
import dev.bento.mobile.domain.TaskChange
import dev.bento.mobile.domain.Tasks
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.listed
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** An unfolded file's diff: still coming, its lines, or why they could not be had. */
sealed interface FileDiff {
    data object Loading : FileDiff

    data class Shown(val lines: List<DiffLine>) : FileDiff

    data class Failed(val problem: Problem) : FileDiff
}

/** What the task at [task] (its folder) has not committed, file by file; a file's lines are
 *  asked for when it is unfolded, not before: all of them at once weighed megabytes. */
class ChangesModel(private val tasks: Tasks, private val task: String) : ViewModel() {
    private val current = MutableStateFlow<ListState<TaskChange>>(ListState.Loading)
    val state: StateFlow<ListState<TaskChange>> = current.asStateFlow()

    private val diffs = MutableStateFlow<Map<String, FileDiff>>(emptyMap())

    /** The unfolded files, by path. */
    val unfolded: StateFlow<Map<String, FileDiff>> = diffs.asStateFlow()

    /** Called each time the changes are shown, so an edit made meanwhile shows up. */
    private val refreshing = Latest(viewModelScope)

    fun refresh() {
        diffs.value = emptyMap()
        refreshing.launch { current.value = listed { tasks.changes(task) } }
    }

    /** Unfolds the file at [path], asking for its lines, or folds it again. */
    fun toggle(path: String) {
        val isUnfolded = path in diffs.value
        if (isUnfolded) {
            diffs.update { it - path }
            return
        }
        diffs.update { it + (path to FileDiff.Loading) }
        viewModelScope.launch {
            val diff = attempt { tasks.fileDiff(task, path) }.fold(
                onSuccess = { FileDiff.Shown(it) },
                onFailure = { FileDiff.Failed(problemOf(it)) },
            )
            // Folded while it was coming: it stays folded.
            diffs.update { shown -> if (path in shown) shown + (path to diff) else shown }
        }
    }
}
