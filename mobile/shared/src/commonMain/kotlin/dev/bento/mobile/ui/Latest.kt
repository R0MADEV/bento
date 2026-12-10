package dev.bento.mobile.ui

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** One request at a time: starting another drops the one on its way, so an older answer
 *  that arrives late can never land over a newer one. */
internal class Latest(private val scope: CoroutineScope) {
    private var running: Job? = null

    fun launch(block: suspend CoroutineScope.() -> Unit) {
        running?.cancel()
        running = scope.launch(block = block)
    }
}
