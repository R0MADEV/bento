package dev.bento.mobile.ui.review

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewDestination
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.domain.ReviewStarted
import dev.bento.mobile.domain.ReviewSummary
import dev.bento.mobile.domain.Reviews
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.domain.Tasks
import dev.bento.mobile.ui.Latest
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** How often the list is read again while it is on screen: the daemon moves the reviews on
 *  by itself (stages, the end), and the list should follow. */
private const val READ_EVERY_MS = 2_000L

data class ReviewListState(
    /** The projects shared with the desktop, to launch a review in one of them. */
    val projects: List<TaskProject> = emptyList(),
    /** The one a new review goes to. */
    val project: TaskProject? = null,
    /** Every project's reviews, as Tasks lists the tasks. */
    val groups: ListState<ReviewGroup> = ListState.Loading,
    /** The list's sums, as the daemon counts them; none until it is read. */
    val summary: ReviewSummary? = null,
    /** The agents the daemon offers a new review; none until it says, and none while it cannot. */
    val agents: List<ReviewAgent> = emptyList(),
    /** The project's branches, to launch a review of one. */
    val branches: List<String> = emptyList(),
    /** Why the last thing asked of a review could not be done. */
    val problem: Problem? = null,
    /** Why the daemon could not start the last review asked, in its words. */
    val refused: String? = null,
)

/** Every project's reviews, as the desktop's, the CLI's and the phone page's list them: the
 *  daemon runs and groups them, so this only asks it and paints what it says. */
class ReviewModel(private val tasks: Tasks, private val reviews: Reviews) : ViewModel() {
    private val current = MutableStateFlow(ReviewListState())
    val state: StateFlow<ReviewListState> = current.asStateFlow()

    private val loading = Latest(viewModelScope)

    /** Called each time the screen is shown: every project's reviews, and the projects a new
     *  one can go to. */
    fun refresh() {
        loading.launch {
            readGroups()
            readAgents()
            val projects = attempt { tasks.projects() }.getOrElse { return@launch }
            val kept = current.value.project?.let { open -> projects.firstOrNull { it.repo == open.repo } }
            val project = kept ?: projects.firstOrNull()
            current.update { it.copy(projects = projects, project = project) }
            if (project != null) readBranches(project)
        }
    }

    /** Where the next review goes: the list already has every project's. */
    fun pick(project: TaskProject) {
        current.update { it.copy(project = project, branches = emptyList()) }
        loading.launch { readBranches(project) }
    }

    /** Reads the list again every [READ_EVERY_MS] until the job is cancelled: the screen
     *  does, when it leaves. */
    fun watch(): Job = viewModelScope.launch {
        while (isActive) {
            delay(READ_EVERY_MS)
            readGroups()
        }
    }

    /** Launches a review of [branch] (none: the uncommitted changes) in terminals of its task
     *  and gives where to open it: new, or the same one already running. */
    fun start(branch: String?, agents: String, onStarted: (ReviewDestination) -> Unit) {
        val project = current.value.project ?: return
        act { opened(reviews.start(project.repo, branch, agents), onStarted) }
    }

    fun cancel(run: ReviewRun) = act { reviews.cancel(run.id) }

    fun relaunch(run: ReviewRun, onStarted: (ReviewDestination) -> Unit) = act { opened(reviews.relaunch(run.id), onStarted) }

    /** Opens what the daemon started, or keeps why it could not. */
    private fun opened(started: ReviewStarted, onStarted: (ReviewDestination) -> Unit) {
        current.update { it.copy(refused = started.error) }
        started.destination?.let(onStarted)
    }

    fun dismiss(run: ReviewRun) = act { reviews.dismiss(run.id) }

    /** Asks the daemon for [action], then reads the list it changed. */
    private fun act(action: suspend () -> Unit) {
        viewModelScope.launch {
            val failure = attempt { action() }.exceptionOrNull()
            current.update { it.copy(problem = failure?.let(::problemOf)) }
            readGroups()
        }
    }

    private suspend fun readGroups() {
        val read = attempt { reviews.overview() }
        val failure = read.exceptionOrNull()
        if (failure != null) {
            current.update { it.copy(groups = ListState.Failed(problemOf(failure))) }
            return
        }
        val overview = read.getOrThrow()
        current.update { it.copy(groups = ListState.Listed(overview.groups), summary = overview.summary) }
    }

    /** Kept as they were when they cannot be read again. */
    private suspend fun readAgents() {
        val agents = attempt { reviews.agents() }.getOrNull() ?: return
        current.update { it.copy(agents = agents) }
    }

    private suspend fun readBranches(project: TaskProject) {
        val branches = attempt { reviews.branches(project.repo) }.getOrDefault(emptyList())
        current.update { it.copy(branches = branches) }
    }
}
