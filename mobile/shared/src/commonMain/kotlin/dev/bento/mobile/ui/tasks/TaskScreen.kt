package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.task_tab_changes
import dev.bento.mobile.resources.task_tab_terminals
import dev.bento.mobile.resources.task_terminals_empty
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.ui.BackButton
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import dev.bento.mobile.ui.list.NewTerminalButton
import dev.bento.mobile.ui.list.TerminalListModel
import org.jetbrains.compose.resources.stringResource

/** What a task's screen shows: its terminals (with the sessions to resume) or its changes. */
enum class TaskTab(val textSection: String) { Terminals("tasks.terminals"), Changes("tasks.changes") }

/** One task, called [title]: its terminals (opening one, or resuming a session its agents
 *  left) or its uncommitted changes. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TaskScreen(
    title: String,
    terminals: TerminalListModel,
    changes: ChangesModel,
    agents: AgentsModel,
    onBack: () -> Unit,
    onOpen: (Terminal) -> Unit,
    onUnpair: () -> Unit,
) {
    var tab by rememberSaveable { mutableStateOf(TaskTab.Terminals) }
    val refresh = when (tab) {
        TaskTab.Terminals -> { ->
            terminals.refresh()
            agents.refresh()
        }
        TaskTab.Changes -> changes::refresh
    }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { BackButton(onBack) },
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                actions = {
                    TextSizeButtons(tab.textSection)
                    TextButton(onClick = refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                },
            )
        },
        floatingActionButton = { if (tab == TaskTab.Terminals) NewTerminalButton(terminals) },
    ) { padding ->
        ScaledText(tab.textSection) {
            Column(Modifier.padding(padding).fillMaxSize()) {
                PrimaryTabRow(selectedTabIndex = tab.ordinal) {
                    Tab(selected = tab == TaskTab.Terminals, onClick = { tab = TaskTab.Terminals }, text = { Text(stringResource(Res.string.task_tab_terminals)) })
                    Tab(selected = tab == TaskTab.Changes, onClick = { tab = TaskTab.Changes }, text = { Text(stringResource(Res.string.task_tab_changes)) })
                }
                Box(Modifier.fillMaxSize()) {
                    when (tab) {
                        TaskTab.Terminals -> TaskTerminals(terminals, agents, stringResource(Res.string.task_terminals_empty), onOpen, onUnpair)
                        TaskTab.Changes -> ChangesList(changes, onUnpair)
                    }
                }
            }
        }
    }
}
