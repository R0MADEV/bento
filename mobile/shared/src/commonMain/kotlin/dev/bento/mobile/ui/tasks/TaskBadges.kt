package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.TaskBadge
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.badge_backup
import dev.bento.mobile.resources.badge_changes
import dev.bento.mobile.resources.badge_clean
import dev.bento.mobile.resources.badge_remote_ahead
import dev.bento.mobile.resources.badge_pr_closed
import dev.bento.mobile.resources.badge_pr_draft
import dev.bento.mobile.resources.badge_pr_failed
import dev.bento.mobile.resources.badge_pr_merged
import dev.bento.mobile.resources.badge_pr_pending
import dev.bento.mobile.resources.badge_rebase_paused
import dev.bento.mobile.resources.badge_rebase_step
import dev.bento.mobile.resources.badge_rewritten
import dev.bento.mobile.resources.badge_unpublished
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource

private val RED = Color(0xFFF87171)
private val ORANGE = Color(0xFFFB923C)
private val GREY = Color(0xFF9CA3AF)
private val GREEN = Color(0xFF9ECE6A)
private val PURPLE = Color(0xFFA78BFA)

/** A task's badges, worded and coloured as the CLI's rail does. */
@Composable
fun TaskBadges(badges: List<TaskBadge>) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        badges.forEach { badge -> Chip(badge) }
    }
}

@Composable
private fun Chip(badge: TaskBadge) {
    val (text, colour) = worded(badge) ?: return
    Surface(shape = RoundedCornerShape(6.dp), color = colour.copy(alpha = 0.15f), contentColor = colour) {
        Text(text, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp))
    }
}

/** What a badge says and its colour; null for a kind this app does not know yet. */
@Composable
private fun worded(badge: TaskBadge): Pair<String, Color>? = when (badge.kind) {
    "aheadBehind" -> arrows(badge.ahead, badge.behind) to GREY
    "pr" -> prWords(badge) to prColour(badge)
    "rebase" -> rebaseStep(badge) to ORANGE
    "rewrittenHistory" -> stringResource(Res.string.badge_rewritten) to RED
    "remoteAhead" -> stringResource(Res.string.badge_remote_ahead, badge.count) to ORANGE
    "unpublished" -> stringResource(Res.string.badge_unpublished) to GREY
    "backup" -> stringResource(Res.string.badge_backup) to GREY
    "changes" -> pluralStringResource(Res.plurals.badge_changes, badge.count, badge.count) to RED
    "clean" -> stringResource(Res.string.badge_clean) to GREY
    else -> null
}

/** What the pull request's badge says, by what the core headlines (failing checks, pending
 *  ones or its state); as the desktop and the CLI word it. */
@Composable
private fun prWords(badge: TaskBadge): String {
    // What it says first is the core's (`PrHeadline`).
    if (badge.headline == "failed") return pluralStringResource(Res.plurals.badge_pr_failed, badge.failed, badge.failed)
    if (badge.headline == "pending") return pluralStringResource(Res.plurals.badge_pr_pending, badge.pending, badge.pending)
    return when (badge.state) {
        "DRAFT" -> stringResource(Res.string.badge_pr_draft)
        "MERGED" -> stringResource(Res.string.badge_pr_merged)
        "CLOSED" -> stringResource(Res.string.badge_pr_closed)
        else -> "PR"
    }
}

/** Red when something asks for the user; otherwise by its state. */
private fun prColour(badge: TaskBadge): Color {
    if (badge.attention) return RED
    return when (badge.state) {
        "MERGED" -> PURPLE
        "CLOSED" -> RED
        "DRAFT" -> GREY
        else -> GREEN
    }
}

/** "rebase 2/5", or paused when git does not say how far it went. */
@Composable
private fun rebaseStep(badge: TaskBadge): String {
    val total = badge.total ?: return stringResource(Res.string.badge_rebase_paused)
    return stringResource(Res.string.badge_rebase_step, badge.current ?: 0, total)
}

/** "↑2 ↓1", leaving out a direction with nothing in it. */
private fun arrows(ahead: Int, behind: Int): String {
    val parts = mutableListOf<String>()
    if (ahead > 0) parts += "↑$ahead"
    if (behind > 0) parts += "↓$behind"
    return parts.joinToString(" ")
}
