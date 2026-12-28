package dev.bento.mobile.ui.review

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.ReviewAction
import dev.bento.mobile.domain.ReviewDestination
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.domain.ReviewSummary
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.review_empty
import dev.bento.mobile.resources.review_new
import dev.bento.mobile.resources.review_no_projects
import dev.bento.mobile.resources.review_relaunch
import dev.bento.mobile.resources.review_remove
import dev.bento.mobile.resources.review_stop
import dev.bento.mobile.resources.review_summary
import dev.bento.mobile.resources.review_terminal
import dev.bento.mobile.resources.review_title
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.resources.terminals_unpair
import dev.bento.mobile.ui.ActivityText
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ProblemText
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import kotlinx.coroutines.awaitCancellation
import org.jetbrains.compose.resources.stringResource

/** Every project's reviews, as Tasks lists the tasks: under each project, running, waiting
 *  or finished, with what each one allows. Tapping one opens it where the daemon says it is
 *  ([ReviewRun.destination]): its agent's terminal or its report. Under the list, its sums as
 *  the daemon counts them. The chips pick the project a new review goes to. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReviewScreen(model: ReviewModel, bar: @Composable () -> Unit, onOpen: (ReviewDestination) -> Unit, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()
    var launching by remember { mutableStateOf(false) }

    // Read again while it is on screen, and only then.
    LaunchedEffect(Unit) {
        model.refresh()
        val watching = model.watch()
        try {
            awaitCancellation()
        } finally {
            watching.cancel()
        }
    }

    val project = state.project
    var folded by remember { mutableStateOf(setOf<String>()) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(Res.string.review_title)) },
                actions = {
                    TextSizeButtons("review.runs")
                    TextButton(onClick = model::refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                    TextButton(onClick = onUnpair) { Text(stringResource(Res.string.terminals_unpair)) }
                },
            )
        },
        bottomBar = bar,
        floatingActionButton = {
            if (project != null) ExtendedFloatingActionButton(onClick = { launching = true }) { Text(stringResource(Res.string.review_new)) }
        },
    ) { padding ->
        ScaledText("review.runs") {
            Column(Modifier.padding(padding).fillMaxSize()) {
                Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (each in state.projects) {
                        FilterChip(selected = each.repo == project?.repo, onClick = { model.pick(each) }, label = { Text(each.name) })
                    }
                }
                state.problem?.let { ProblemText(it) }
                state.refused?.let { Text(it, Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.error) }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    val empty = if (project == null) stringResource(Res.string.review_no_projects) else stringResource(Res.string.review_empty)
                    ListBody(state.groups, empty, onRetry = model::refresh, onUnpair = onUnpair) { groups ->
                        LazyColumn(Modifier.fillMaxSize()) {
                            for (group in groups) {
                                val isFolded = group.project in folded
                                val fold = { folded = if (isFolded) folded - group.project else folded + group.project }
                                group(group, isFolded, fold) { run ->
                                    RunRow(run, onOpen, onStop = { model.cancel(run) }, onRelaunch = { model.relaunch(run, onOpen) }, onRemove = { model.dismiss(run) })
                                }
                            }
                        }
                    }
                }
                state.summary?.let { SummaryText(it) }
            }
        }
    }
    if (launching) {
        NewReviewDialog(
            branches = state.branches,
            agents = state.agents,
            onLaunch = { branch, agent ->
                launching = false
                model.start(branch, agent, onOpen)
            },
            onDismiss = { launching = false },
        )
    }
}

/** A project's head, tapped to fold its reviews away, and its reviews under it. */
private fun LazyListScope.group(group: ReviewGroup, isFolded: Boolean, onFold: () -> Unit, row: @Composable (ReviewRun) -> Unit) {
    stickyHeader(key = "project:" + group.project) { Heading(group, isFolded, onFold) }
    if (isFolded) return
    items(group.rows, key = { "run:" + it.id }) { run ->
        row(run)
        HorizontalDivider()
    }
}

@Composable
private fun Heading(group: ReviewGroup, isFolded: Boolean, onFold: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).clickable(onClick = onFold).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(if (isFolded) "▸" else "▾", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(group.name, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.weight(1f))
        Text(group.rows.size.toString(), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun RunRow(run: ReviewRun, open: (ReviewDestination) -> Unit, onStop: () -> Unit, onRelaunch: () -> Unit, onRemove: () -> Unit) {
    ListItem(
        modifier = Modifier.clickable(onClick = { open(run.destination) }),
        headlineContent = { Text(reviewedText(run.branch), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = {
            Column {
                Text("${progressText(run.progress)} · ${agentsText(run)}", style = MaterialTheme.typography.bodySmall)
                run.activity?.let { ActivityText(null, it) }
                run.folder?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                run.error?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error) }
                TerminalButtons(run, open)
            }
        },
        trailingContent = { RunActions(run, onStop, onRelaunch, onRemove) },
    )
}

/** Its agents' terminals, which stay open after it: one button each, unless the row itself
 *  already opens the only one. */
@Composable
private fun TerminalButtons(run: ReviewRun, open: (ReviewDestination) -> Unit) {
    val isTheRowsOwn = run.destination is ReviewDestination.Terminal && run.terminals.size == 1
    if (run.terminals.isEmpty() || isTheRowsOwn) return
    Row {
        run.terminals.forEachIndexed { index, terminal ->
            TextButton(onClick = { open(ReviewDestination.Terminal(terminal)) }) { Text(stringResource(Res.string.review_terminal, index + 1)) }
        }
    }
}

/** What the daemon lets be done with it now, in its order: this only paints it. */
@Composable
private fun RunActions(run: ReviewRun, onStop: () -> Unit, onRelaunch: () -> Unit, onRemove: () -> Unit) {
    Row {
        for (action in run.rowActions) {
            when (action) {
                ReviewAction.Stop -> TextButton(onClick = onStop) { Text(stringResource(Res.string.review_stop)) }
                ReviewAction.Relaunch -> TextButton(onClick = onRelaunch) { Text(stringResource(Res.string.review_relaunch)) }
                ReviewAction.Dismiss -> TextButton(onClick = onRemove) { Text(stringResource(Res.string.review_remove)) }
            }
        }
    }
}

/** The list's sums at its foot, as the daemon counts them. */
@Composable
private fun SummaryText(summary: ReviewSummary) {
    Text(
        stringResource(Res.string.review_summary, summary.done, summary.total, summary.live),
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}
