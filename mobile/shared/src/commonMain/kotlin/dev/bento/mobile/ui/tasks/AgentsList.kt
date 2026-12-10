package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.agents_empty
import dev.bento.mobile.resources.agents_resume
import dev.bento.mobile.ui.ListBody
import org.jetbrains.compose.resources.stringResource

/** The sessions agents left in the task, newest first; one tapped is resumed in a terminal
 *  of the task, which is gone into at once. */
@Composable
fun AgentsList(model: AgentsModel, onOpen: (Terminal) -> Unit, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()
    LaunchedEffect(Unit) { model.refresh() }
    LaunchedEffect(model) { model.opened.collect(onOpen) }

    ListBody(state, stringResource(Res.string.agents_empty), onRetry = model::refresh, onUnpair = onUnpair) { sessions ->
        LazyColumn(Modifier.fillMaxSize()) {
            items(sessions, key = { "${it.agent}:${it.id}" }) { session ->
                ListItem(
                    modifier = Modifier.clickable { model.resume(session) },
                    headlineContent = { Text(session.agent, maxLines = 1) },
                    supportingContent = { Text(session.id, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    trailingContent = { Text(stringResource(Res.string.agents_resume), color = MaterialTheme.colorScheme.primary) },
                )
                HorizontalDivider()
            }
        }
    }
}
