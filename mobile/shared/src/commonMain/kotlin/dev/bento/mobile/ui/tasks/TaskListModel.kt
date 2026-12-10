package dev.bento.mobile.ui.tasks

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.domain.Tasks
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.listed
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Each project's tasks, as the desktop's Tasks panel lists them. */
class TaskListModel(private val tasks: Tasks) : ViewModel() {
    private val current = MutableStateFlow<ListState<TaskProject>>(ListState.Loading)
    val state: StateFlow<ListState<TaskProject>> = current.asStateFlow()

    /** Called each time the list is shown, so what changed meanwhile shows up. */
    private val refreshing = Latest(viewModelScope)

    fun refresh() {
        refreshing.launch { current.value = listed { tasks.projects() } }
    }
}
