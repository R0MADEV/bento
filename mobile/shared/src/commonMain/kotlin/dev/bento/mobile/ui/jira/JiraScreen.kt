package dev.bento.mobile.ui.jira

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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.JiraIssue
import dev.bento.mobile.domain.JiraLane
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.cancel
import dev.bento.mobile.resources.jira_boards_empty
import dev.bento.mobile.resources.jira_everyone
import dev.bento.mobile.resources.jira_lane_done
import dev.bento.mobile.resources.jira_lane_empty
import dev.bento.mobile.resources.jira_lane_in_progress
import dev.bento.mobile.resources.jira_lane_todo
import dev.bento.mobile.resources.jira_me
import dev.bento.mobile.resources.jira_mine_open
import dev.bento.mobile.resources.jira_no_accounts
import dev.bento.mobile.resources.jira_no_issues
import dev.bento.mobile.resources.jira_search_board
import dev.bento.mobile.resources.jira_show
import dev.bento.mobile.resources.jira_unassigned
import dev.bento.mobile.resources.section_jira
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.resources.terminals_unpair
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.stringResource

/** Jira's board: an account, whose issues, and their lanes. Tap an issue to open it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun JiraScreen(model: JiraModel, bar: @Composable () -> Unit, onOpen: (account: String, key: String) -> Unit, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()
    LaunchedEffect(Unit) { model.refresh() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(Res.string.section_jira)) },
                actions = {
                    TextSizeButtons("jira.board")
                    TextButton(onClick = model::refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                    TextButton(onClick = onUnpair) { Text(stringResource(Res.string.terminals_unpair)) }
                },
            )
        },
        bottomBar = bar,
    ) { padding ->
        ScaledText("jira.board") {
            Column(Modifier.padding(padding).fillMaxSize()) {
                if (state.account != null) Controls(model, state)
                val account = state.account?.id
                val empty = stringResource(if (account == null) Res.string.jira_no_accounts else Res.string.jira_no_issues)
                Box(Modifier.fillMaxSize()) {
                    ListBody(state.lanes, empty, onRetry = model::refresh, onUnpair = onUnpair) { lanes ->
                        Lanes(lanes, onOpen = { key -> account?.let { onOpen(it, key) } })
                    }
                }
            }
        }
    }
}

/** The account (when there are several), what is shown and, on a board, whose. */
@Composable
private fun Controls(model: JiraModel, state: JiraState) {
    var isChoosing by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        state.accounts.takeIf { it.size > 1 }?.forEach { account ->
            FilterChip(selected = account == state.account, onClick = { model.pick(account) }, label = { Text(siteName(account.site)) })
        }
        AssistChip(onClick = { isChoosing = true }, label = { Text(sourceName(state.source)) })
    }
    val isBoard = state.source is JiraSource.Board
    if (isBoard && state.people.isNotEmpty()) People(model, state)
    if (isChoosing) SourcePicker(model, onDone = { isChoosing = false })
}

/** Whose issues the board shows: everyone's, or one person's, in the daemon's order (the user first). */
@Composable
private fun People(model: JiraModel, state: JiraState) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FilterChip(selected = state.assignee == null, onClick = { model.filter(null) }, label = { Text(stringResource(Res.string.jira_everyone)) })
        state.people.forEach { person ->
            val name = if (person.id == state.me) stringResource(Res.string.jira_me, person.name) else person.name
            FilterChip(selected = state.assignee == person.id, onClick = { model.filter(person.id) }, label = { Text(name) })
        }
    }
}

@Composable
private fun SourcePicker(model: JiraModel, onDone: () -> Unit) {
    val boards by model.boards.collectAsState()
    var search by remember { mutableStateOf("") }
    // Asked as typing pauses, not at every letter.
    LaunchedEffect(search) {
        delay(SEARCH_PAUSE_MS)
        model.loadBoards(search)
    }
    val choose = { source: JiraSource -> model.show(source); onDone() }
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text(stringResource(Res.string.jira_show)) },
        text = {
            Column {
            OutlinedTextField(
                value = search,
                onValueChange = { search = it },
                placeholder = { Text(stringResource(Res.string.jira_search_board)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            LazyColumn {
                item { Choice(stringResource(Res.string.jira_mine_open)) { choose(JiraSource.Mine) } }
                val listed = (boards as? ListState.Listed)?.items.orEmpty()
                val hasNoBoards = boards is ListState.Listed && listed.isEmpty()
                items(listed, key = { it.id }) { board -> Choice(board.name) { choose(JiraSource.Board(board.id, board.name)) } }
                if (hasNoBoards) item { Text(stringResource(Res.string.jira_boards_empty)) }
            }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(Res.string.cancel)) } },
    )
}

@Composable
private fun Choice(name: String, onClick: () -> Unit) {
    Text(name, modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 12.dp))
}

/** The lanes as the desktop shows them, one column at a time: a tab each, with how many
 *  issues it has (the empty ones too), swiped between. */
@Composable
private fun Lanes(lanes: List<JiraLane>, onOpen: (String) -> Unit) {
    val pages = rememberPagerState(pageCount = { lanes.size })
    val scope = rememberCoroutineScope()
    val selected = pages.currentPage.coerceAtMost(lanes.lastIndex).coerceAtLeast(0)
    Column(Modifier.fillMaxSize()) {
        PrimaryScrollableTabRow(selectedTabIndex = selected, edgePadding = 12.dp) {
            lanes.forEachIndexed { at, lane ->
                Tab(
                    selected = selected == at,
                    onClick = { scope.launch { pages.animateScrollToPage(at) } },
                    text = { Text("${laneName(lane)} · ${lane.issues.size}") },
                )
            }
        }
        HorizontalPager(pages, Modifier.fillMaxSize()) { at -> Lane(lanes[at], onOpen) }
    }
}

@Composable
private fun Lane(lane: JiraLane, onOpen: (String) -> Unit) {
    if (lane.issues.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
            Text(stringResource(Res.string.jira_lane_empty), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        return
    }
    LazyColumn(Modifier.fillMaxSize()) {
        items(lane.issues, key = { it.key }) { issue ->
            IssueRow(issue, onOpen)
            HorizontalDivider()
        }
    }
}

@Composable
private fun IssueRow(issue: JiraIssue, onOpen: (String) -> Unit) {
    ListItem(
        modifier = Modifier.clickable { onOpen(issue.key) },
        overlineContent = { Text("${issue.key} · ${issue.kind}", color = MaterialTheme.colorScheme.primary) },
        headlineContent = { Text(issue.summary, maxLines = 2, overflow = TextOverflow.Ellipsis) },
        supportingContent = { Text("${issue.status} · ${issue.assignee.ifEmpty { stringResource(Res.string.jira_unassigned) }}") },
    )
}

/** A board's column by its name; a status category in the app's words. */
@Composable
private fun laneName(lane: JiraLane): String = when (lane.category) {
    null -> lane.name
    "inProgress" -> stringResource(Res.string.jira_lane_in_progress)
    "done" -> stringResource(Res.string.jira_lane_done)
    else -> stringResource(Res.string.jira_lane_todo)
}

@Composable
private fun sourceName(source: JiraSource): String = when (source) {
    JiraSource.Mine -> stringResource(Res.string.jira_mine_open)
    is JiraSource.Board -> source.name
}

private const val SEARCH_PAUSE_MS = 300L

/** "https://acme.atlassian.net" → "acme". */
private fun siteName(site: String): String = site.substringAfter("://").substringBefore('.')
