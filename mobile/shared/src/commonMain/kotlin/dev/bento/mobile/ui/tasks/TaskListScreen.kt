package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.Task
import dev.bento.mobile.domain.TaskAgent
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.task_main
import dev.bento.mobile.resources.task_no_branch
import dev.bento.mobile.resources.task_running
import dev.bento.mobile.resources.tasks_empty
import dev.bento.mobile.resources.tasks_project_empty
import dev.bento.mobile.resources.tasks_title
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.resources.terminals_unpair
import dev.bento.mobile.ui.ActivityText
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import org.jetbrains.compose.resources.stringResource

private val RUNNING = Color(0xFF4ADE80)

/** Each project's tasks, as the desktop's Tasks panel lists them: tap one for its terminals. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TaskListScreen(model: TaskListModel, bar: @Composable () -> Unit, onOpen: (Task) -> Unit, onAgent: (TaskAgent) -> Unit, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()

    // Each time the list is shown, coming back from a task included.
    LaunchedEffect(Unit) { model.refresh() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(Res.string.tasks_title)) },
                actions = {
                    TextSizeButtons("tasks.list")
                    TextButton(onClick = model::refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                    TextButton(onClick = onUnpair) { Text(stringResource(Res.string.terminals_unpair)) }
                },
            )
        },
        bottomBar = bar,
    ) { padding ->
        ScaledText("tasks.list") {
            Box(Modifier.padding(padding).fillMaxSize()) {
                ListBody(state, stringResource(Res.string.tasks_empty), onRetry = model::refresh, onUnpair = onUnpair) { projects ->
                    val noTasks = stringResource(Res.string.tasks_project_empty)
                    LazyColumn(Modifier.fillMaxSize()) {
                        projects.forEach { project -> project(project, noTasks, onOpen, onAgent) }
                    }
                }
            }
        }
    }
}

private fun LazyListScope.project(project: TaskProject, noTasks: String, onOpen: (Task) -> Unit, onAgent: (TaskAgent) -> Unit) {
    // The main task's folder is the project's: each kind of row keys its own way.
    stickyHeader(key = "project:" + project.repo) { Heading(project.name) }
    if (project.tasks.isEmpty()) {
        item(key = "empty:" + project.repo) { Text(noTasks, modifier = Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
        return
    }
    items(project.tasks, key = { task -> "task:" + task.path }) { task ->
        TaskRow(task, onOpen)
        for (agent in task.agents) AgentRow(agent, onAgent)
        HorizontalDivider()
    }
}

@Composable
private fun Heading(name: String) {
    Text(
        name,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 16.dp, vertical = 8.dp),
    )
}

@Composable
private fun TaskRow(task: Task, onOpen: (Task) -> Unit) {
    ListItem(
        modifier = Modifier.clickable { onOpen(task) },
        headlineContent = { Title(task) },
        supportingContent = { TaskBadges(task.badges) },
        trailingContent = if (task.isMain) ({ Text(stringResource(Res.string.task_main), style = MaterialTheme.typography.labelSmall) }) else null,
    )
}

/** An agent at work in the task, under it: tapped, straight into its terminal. */
@Composable
private fun AgentRow(agent: TaskAgent, onAgent: (TaskAgent) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().clickable { onAgent(agent) }.padding(start = 32.dp, end = 16.dp, top = 4.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ActivityText(agent.agent, agent.tone, Modifier.weight(1f))
        Text("›", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Title(task: Task) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (task.running) Running()
        Text(taskName(task.branch), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A task is called by its branch, as in the app and the CLI; one on none says so. */
@Composable
fun taskName(branch: String?): String = branch ?: stringResource(Res.string.task_no_branch)

@Composable
private fun Running() {
    val spoken = stringResource(Res.string.task_running)
    Box(Modifier.size(8.dp).clip(CircleShape).background(RUNNING).semantics { contentDescription = spoken })
}
