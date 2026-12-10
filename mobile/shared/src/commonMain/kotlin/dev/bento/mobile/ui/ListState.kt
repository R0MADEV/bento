package dev.bento.mobile.ui

/** What a list screen shows: still asking, the items, or why they could not be had. */
sealed interface ListState<out T> {
    data object Loading : ListState<Nothing>

    data class Listed<T>(val items: List<T>) : ListState<T>

    data class Failed(val problem: Problem) : ListState<Nothing>
}

/** Asks for a list and says how it went. */
internal suspend fun <T> listed(ask: suspend () -> List<T>): ListState<T> = attempt { ask() }.fold(
    onSuccess = { ListState.Listed(it) },
    onFailure = { ListState.Failed(problemOf(it)) },
)
