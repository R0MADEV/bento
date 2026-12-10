package dev.bento.mobile.domain

import kotlinx.serialization.Serializable

/** A terminal open on the Mac, as the daemon lists it (`mobile/contract/terminals.json`). */
@Serializable
data class Terminal(
    val id: String,
    val title: String,
    val cwd: String,
    val branch: String? = null,
    val agent: String? = null,
    val scope: String? = null,
    /** `working`, `waiting` or `idle`, as the core works it out (`bento_core::activity`). */
    val activity: String = "idle",
    /** Why it calls for the user: `bell` (it rang) or `waiting` (it went quiet mid-work). */
    val attention: String? = null,
    /** How loud its row is: `calling`, `waiting`, `working` or `quiet` (`bento_core::activity::tone`). */
    val tone: String = "quiet",
) {
    /** Where it is: its folder's name and its branch. */
    val place: String
        get() {
            val folder = cwd.trimEnd('/').substringAfterLast('/')
            return listOfNotNull(folder.ifEmpty { null }, branch).joinToString(" · ")
        }
}

/** How long to wait before reconnecting a socket: twice as long each time, up to a limit. */
object Backoff {
    const val FIRST = 1_000L
    private const val LAST = 16_000L

    fun next(delay: Long): Long = (delay * 2).coerceAtMost(LAST)
}
