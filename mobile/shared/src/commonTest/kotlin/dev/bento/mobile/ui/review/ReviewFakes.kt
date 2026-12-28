package dev.bento.mobile.ui.review

import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewFrame
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewOverview
import dev.bento.mobile.domain.ReviewStarted
import dev.bento.mobile.domain.ReviewSummary
import dev.bento.mobile.domain.Reviews
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow

/** The daemon's reviews, as the tests set them; each follow is a stream the test feeds. */
class FakeReviews(var listed: List<ReviewGroup> = emptyList(), var branchList: List<String> = emptyList()) : Reviews {
    var failure: Exception? = null
    /** The agents the daemon offers. */
    var agentList = listOf(ReviewAgent("claude", "Claude"), ReviewAgent("codex", "Codex"))
    /** The list's sums, as the daemon gives them with it. */
    var summary = ReviewSummary(done = 0, total = 0, live = 0)
    /** How many times the list was asked for. */
    var askedGroups = 0
    val started = mutableListOf<Triple<String, String?, String>>()
    val cancelled = mutableListOf<String>()
    val relaunched = mutableListOf<String>()
    val dismissed = mutableListOf<String>()
    val followed = mutableListOf<String>()
    var answer = ReviewStarted(runId = "new", fresh = true)

    /** The frames of the follow under way, fed by the test. */
    var frames = Channel<ReviewFrame>(Channel.UNLIMITED)

    override suspend fun overview(): ReviewOverview {
        askedGroups += 1
        failure?.let { throw it }
        return ReviewOverview(listed, summary)
    }

    override suspend fun agents(): List<ReviewAgent> {
        failure?.let { throw it }
        return agentList
    }

    override suspend fun branches(cwd: String): List<String> {
        failure?.let { throw it }
        return branchList
    }

    override suspend fun start(cwd: String, branch: String?, agents: String): ReviewStarted {
        started += Triple(cwd, branch, agents)
        failure?.let { throw it }
        return answer
    }

    override fun follow(id: String): Flow<ReviewFrame> {
        followed += id
        return frames.receiveAsFlow()
    }

    override suspend fun cancel(id: String) {
        cancelled += id
    }

    override suspend fun relaunch(id: String): ReviewStarted {
        relaunched += id
        return answer
    }

    override suspend fun dismiss(id: String) {
        dismissed += id
    }
}
