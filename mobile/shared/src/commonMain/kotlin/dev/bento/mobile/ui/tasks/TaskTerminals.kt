package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.agents_resume
import dev.bento.mobile.resources.ago_days
import dev.bento.mobile.resources.ago_hours
import dev.bento.mobile.resources.ago_minutes
import dev.bento.mobile.resources.task_to_resume
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.list.TerminalListModel
import dev.bento.mobile.ui.list.TerminalRow
import kotlin.time.Clock
import kotlin.time.ExperimentalTime
import org.jetbrains.compose.resources.pluralStringResource
import org.jetbrains.compose.resources.stringResource

/** One line of a task's terminals list. */
sealed interface TaskLine {
    /** A terminal open now in the task. */
    data class Open(val terminal: Terminal) : TaskLine

    /** The heading over the sessions to resume. */
    data object ToResume : TaskLine

    /** A session an agent left in the task, to resume. */
    data class Saved(val session: AgentSession) : TaskLine
}

/** The task's open terminals, then (when there are any) the sessions its agents left to resume.
 *  The terminals say how the list stands; sessions that could not be read are just left out. */
fun taskRows(terminals: ListState<Terminal>, sessions: ListState<AgentSession>): ListState<TaskLine> {
    if (terminals is ListState.Loading) return ListState.Loading
    if (terminals is ListState.Failed) return ListState.Failed(terminals.problem)
    if (terminals !is ListState.Listed) return ListState.Loading
    val lines = mutableListOf<TaskLine>()
    for (terminal in terminals.items) lines += TaskLine.Open(terminal)
    val saved = (sessions as? ListState.Listed)?.items.orEmpty()
    if (saved.isEmpty()) return ListState.Listed(lines)
    lines += TaskLine.ToResume
    for (session in saved) lines += TaskLine.Saved(session)
    return ListState.Listed(lines)
}

/** How long ago something was, in its biggest whole unit. */
sealed interface Ago {
    data class Minutes(val count: Int) : Ago

    data class Hours(val count: Int) : Ago

    data class Days(val count: Int) : Ago
}

fun agoOf(updatedAt: Long, now: Long): Ago {
    val minutes = ((now - updatedAt).coerceAtLeast(0) / 60_000).toInt()
    if (minutes < 60) return Ago.Minutes(minutes)
    val hours = minutes / 60
    if (hours < 24) return Ago.Hours(hours)
    return Ago.Days(hours / 24)
}

/** A task's terminals, open ones first and then the sessions its agents left: tapping a session
 *  resumes it in a terminal of the task, which is gone into at once. */
@Composable
fun TaskTerminals(terminals: TerminalListModel, agents: AgentsModel, empty: String, onOpen: (Terminal) -> Unit, onUnpair: () -> Unit) {
    val open by terminals.state.collectAsState()
    val saved by agents.state.collectAsState()
    LaunchedEffect(Unit) {
        terminals.refresh()
        agents.refresh()
    }
    LaunchedEffect(terminals) { terminals.opened.collect(onOpen) }
    LaunchedEffect(agents) { agents.opened.collect(onOpen) }

    ListBody(taskRows(open, saved), empty, onRetry = terminals::refresh, onUnpair = onUnpair) { lines ->
        LazyColumn(Modifier.fillMaxSize()) {
            for (line in lines) {
                when (line) {
                    is TaskLine.Open -> item(key = "open:" + line.terminal.id) {
                        TerminalRow(line.terminal, onOpen)
                        HorizontalDivider()
                    }
                    TaskLine.ToResume -> item(key = "to-resume") { ResumeHeading() }
                    is TaskLine.Saved -> item(key = "saved:" + line.session.agent + ":" + line.session.id) {
                        SavedRow(line.session, onResume = { agents.resume(line.session) })
                        HorizontalDivider()
                    }
                }
            }
        }
    }
}

@Composable
private fun ResumeHeading() {
    Text(
        stringResource(Res.string.task_to_resume),
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
    )
}

@OptIn(ExperimentalTime::class)
@Composable
private fun SavedRow(session: AgentSession, onResume: () -> Unit) {
    val ago = agoOf(session.updatedAt, Clock.System.now().toEpochMilliseconds())
    ListItem(
        modifier = Modifier.clickable(onClick = onResume),
        headlineContent = { Text(session.agent, maxLines = 1) },
        supportingContent = { Text(agoText(ago), maxLines = 1) },
        trailingContent = { Text(stringResource(Res.string.agents_resume), color = MaterialTheme.colorScheme.primary) },
    )
}

@Composable
private fun agoText(ago: Ago): String = when (ago) {
    is Ago.Minutes -> pluralStringResource(Res.plurals.ago_minutes, ago.count, ago.count)
    is Ago.Hours -> pluralStringResource(Res.plurals.ago_hours, ago.count, ago.count)
    is Ago.Days -> pluralStringResource(Res.plurals.ago_days, ago.count, ago.count)
}
