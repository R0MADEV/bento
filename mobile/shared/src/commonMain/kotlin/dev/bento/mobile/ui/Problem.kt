package dev.bento.mobile.ui

import dev.bento.mobile.domain.DaemonError
import kotlin.coroutines.cancellation.CancellationException

/** What went wrong, as the screens tell it. */
enum class Problem {
    InvalidLink,
    WrongToken,
    Unreachable,
    Failed,

    /** A service the Mac asks for us (Jira) refused or did not answer: the Mac is fine. */
    ServiceFailed,
}

/** What the daemon answers when the service behind it failed. */
private const val BAD_GATEWAY = 502

internal fun problemOf(failure: Throwable): Problem {
    val isServiceDown = failure is DaemonError.Failed && failure.status == BAD_GATEWAY
    return when {
        failure is DaemonError.Unauthorized -> Problem.WrongToken
        failure is DaemonError.Unreachable -> Problem.Unreachable
        isServiceDown -> Problem.ServiceFailed
        else -> Problem.Failed
    }
}

/** [block]'s result, or its failure; a cancellation is let through, never caught. */
internal suspend fun <T> attempt(block: suspend () -> T): Result<T> = try {
    Result.success(block())
} catch (cancelled: CancellationException) {
    throw cancelled
} catch (failure: Exception) {
    Result.failure(failure)
}
