package dev.bento.mobile.ui.review

import androidx.compose.runtime.Composable
import dev.bento.mobile.domain.ReviewProgress
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.review_cancelled
import dev.bento.mobile.resources.review_done
import dev.bento.mobile.resources.review_failed
import dev.bento.mobile.resources.review_interrupted
import dev.bento.mobile.resources.review_queued
import dev.bento.mobile.resources.review_stage
import dev.bento.mobile.resources.review_starting
import dev.bento.mobile.resources.review_uncommitted
import dev.bento.mobile.resources.review_verifying
import org.jetbrains.compose.resources.stringResource

/** The agents a review can be launched with, the first the default, as on the desktop. */
val REVIEW_AGENTS = listOf("claude", "codex", "opencode")

/** What a review is doing, worded: the daemon says it, this only says it in words. */
@Composable
fun progressText(progress: ReviewProgress): String = when (progress) {
    ReviewProgress.Queued -> stringResource(Res.string.review_queued)
    ReviewProgress.Starting -> stringResource(Res.string.review_starting)
    is ReviewProgress.Stage -> stringResource(Res.string.review_stage, progress.index, progress.total, progress.agent)
    ReviewProgress.Verifying -> stringResource(Res.string.review_verifying)
    ReviewProgress.Done -> stringResource(Res.string.review_done)
    ReviewProgress.Failed -> stringResource(Res.string.review_failed)
    ReviewProgress.Cancelled -> stringResource(Res.string.review_cancelled)
    ReviewProgress.Interrupted -> stringResource(Res.string.review_interrupted)
    is ReviewProgress.Other -> progress.state
}

/** What a review looks at: its branch, or the changes not committed yet. */
@Composable
fun reviewedText(branch: String?): String = branch ?: stringResource(Res.string.review_uncommitted)

/** Its agents as a row says them, `claude + codex`. */
fun agentsText(run: ReviewRun): String {
    val agents = mutableListOf<String>()
    for (agent in run.agents.split(',')) {
        if (agent.isBlank()) continue
        agents += agent.trim()
    }
    return agents.joinToString(" + ")
}
