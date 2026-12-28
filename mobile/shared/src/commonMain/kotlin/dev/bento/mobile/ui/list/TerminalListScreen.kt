package dev.bento.mobile.ui.list

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.terminals_empty
import dev.bento.mobile.resources.terminals_new
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.resources.terminals_title
import dev.bento.mobile.resources.terminals_unpair
import dev.bento.mobile.ui.ActivityText
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import org.jetbrains.compose.resources.stringResource

/** The Mac's general terminals, as a section of the app: tap one to go in, or open a new one. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TerminalListScreen(model: TerminalListModel, bar: @Composable () -> Unit, onOpen: (Terminal) -> Unit, onUnpair: () -> Unit) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(Res.string.terminals_title)) },
                actions = {
                    TextSizeButtons("terminals.list")
                    TextButton(onClick = model::refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                    TextButton(onClick = onUnpair) { Text(stringResource(Res.string.terminals_unpair)) }
                },
            )
        },
        bottomBar = bar,
        floatingActionButton = { NewTerminalButton(model) },
    ) { padding ->
        ScaledText("terminals.list") {
            Box(Modifier.padding(padding).fillMaxSize()) {
                TerminalList(model, stringResource(Res.string.terminals_empty), onOpen, onUnpair)
            }
        }
    }
}

@Composable
fun NewTerminalButton(model: TerminalListModel) {
    ExtendedFloatingActionButton(onClick = model::openNew) { Text("+ " + stringResource(Res.string.terminals_new)) }
}

/** [model]'s terminals, asked for each time they are shown (coming back from one included);
 *  a terminal just opened is gone into at once. */
@Composable
fun TerminalList(model: TerminalListModel, empty: String, onOpen: (Terminal) -> Unit, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()
    LaunchedEffect(Unit) { model.refresh() }
    LaunchedEffect(model) { model.opened.collect(onOpen) }

    ListBody(state, empty, onRetry = model::refresh, onUnpair = onUnpair) { terminals ->
        LazyColumn(Modifier.fillMaxSize()) {
            items(terminals, key = Terminal::id) { terminal ->
                TerminalRow(terminal, onOpen)
                HorizontalDivider()
            }
        }
    }
}

/** One terminal: its name, where it is, and what its agent is doing. */
@Composable
fun TerminalRow(terminal: Terminal, onOpen: (Terminal) -> Unit) {
    ListItem(
        modifier = Modifier.clickable { onOpen(terminal) },
        headlineContent = { Text(terminal.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = { Text(terminal.place, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        trailingContent = { ActivityText(terminal.agent, terminal.tone) },
    )
}
