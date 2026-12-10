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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.task_tab_agents
import dev.bento.mobile.resources.task_tab_changes
import dev.bento.mobile.resources.task_tab_terminals
import dev.bento.mobile.resources.task_terminals_empty
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.ui.BackButton
import dev.bento.mobile.ui.list.NewTerminalButton
import dev.bento.mobile.ui.list.TerminalList
import dev.bento.mobile.ui.list.TerminalListModel
import org.jetbrains.compose.resources.stringResource

/** What a task's screen shows: its terminals, its uncommitted changes, or its agents' sessions. */
enum class TaskTab { Terminals, Changes, Agents }

/** One task, called [title]: its terminals (and opening one in it), its changes, or the
 *  sessions its agents left (and resuming one). */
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
        TaskTab.Terminals -> terminals::refresh
        TaskTab.Changes -> changes::refresh
        TaskTab.Agents -> agents::refresh
    }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { BackButton(onBack) },
                title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                actions = { TextButton(onClick = refresh) { Text(stringResource(Res.string.terminals_refresh)) } },
            )
        },
        floatingActionButton = { if (tab == TaskTab.Terminals) NewTerminalButton(terminals) },
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxSize()) {
            PrimaryTabRow(selectedTabIndex = tab.ordinal) {
                Tab(selected = tab == TaskTab.Terminals, onClick = { tab = TaskTab.Terminals }, text = { Text(stringResource(Res.string.task_tab_terminals)) })
                Tab(selected = tab == TaskTab.Changes, onClick = { tab = TaskTab.Changes }, text = { Text(stringResource(Res.string.task_tab_changes)) })
                Tab(selected = tab == TaskTab.Agents, onClick = { tab = TaskTab.Agents }, text = { Text(stringResource(Res.string.task_tab_agents)) })
            }
            Box(Modifier.fillMaxSize()) {
                when (tab) {
                    TaskTab.Terminals -> TerminalList(terminals, stringResource(Res.string.task_terminals_empty), onOpen, onUnpair)
                    TaskTab.Changes -> ChangesList(changes, onUnpair)
                    TaskTab.Agents -> AgentsList(agents, onOpen, onUnpair)
                }
            }
        }
    }
}
