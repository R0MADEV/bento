package dev.bento.mobile.ui.jira

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.JiraComment
import dev.bento.mobile.domain.JiraIssueView
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.cancel
import dev.bento.mobile.resources.jira_assignee
import dev.bento.mobile.resources.jira_comment_hint
import dev.bento.mobile.resources.jira_comments
import dev.bento.mobile.resources.jira_description
import dev.bento.mobile.resources.jira_estimate
import dev.bento.mobile.resources.jira_move
import dev.bento.mobile.resources.jira_no_comments
import dev.bento.mobile.resources.jira_no_description
import dev.bento.mobile.resources.jira_priority
import dev.bento.mobile.resources.jira_reporter
import dev.bento.mobile.resources.jira_send
import dev.bento.mobile.resources.jira_sprint
import dev.bento.mobile.resources.retry
import dev.bento.mobile.resources.terminals_refresh
import dev.bento.mobile.ui.BackButton
import dev.bento.mobile.ui.ProblemText
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import dev.bento.mobile.ui.markdown
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

/** One issue, [key]: its fields, description and comments, moving it and commenting on it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun IssueScreen(model: IssueModel, key: String, onBack: () -> Unit) {
    val state by model.state.collectAsState()
    val isActing by model.isActing.collectAsState()
    LaunchedEffect(Unit) { model.refresh() }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { BackButton(onBack) },
                title = { Text(key) },
                actions = {
                    TextSizeButtons("jira.issue")
                    TextButton(onClick = model::refresh) { Text(stringResource(Res.string.terminals_refresh)) }
                },
            )
        },
        bottomBar = { if (state is IssueState.Shown) CommentBox(model, isActing) },
    ) { padding ->
        ScaledText("jira.issue") {
            Box(Modifier.padding(padding).fillMaxSize()) {
                when (val shown = state) {
                    IssueState.Loading -> CircularProgressIndicator(Modifier.align(Alignment.Center))
                    is IssueState.Failed -> Column(Modifier.align(Alignment.Center).padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        ProblemText(shown.problem)
                        Button(onClick = model::refresh) { Text(stringResource(Res.string.retry)) }
                    }
                    is IssueState.Shown -> Issue(shown.issue, model, isActing)
                }
            }
        }
    }
}

@Composable
private fun Issue(issue: JiraIssueView, model: IssueModel, isActing: Boolean) {
    val problem by model.actionProblem.collectAsState()
    var isMoving by rememberSaveable { mutableStateOf(false) }
    LazyColumn(Modifier.fillMaxSize().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { Text(issue.summary, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 8.dp)) }
        item {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Surface(shape = MaterialTheme.shapes.small, color = MaterialTheme.colorScheme.secondaryContainer) {
                    Text(issue.status, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp))
                }
                val canMove = !isActing && issue.transitions.isNotEmpty()
                OutlinedButton(onClick = { isMoving = true }, enabled = canMove) { Text(stringResource(Res.string.jira_move)) }
            }
        }
        problem?.let { item { ProblemText(it) } }
        item { Fields(issue) }
        item { Heading(Res.string.jira_description) }
        item {
            val description = issue.description.takeIf { it.isNotBlank() }?.let(::markdown) ?: AnnotatedString(stringResource(Res.string.jira_no_description))
            Text(description, style = MaterialTheme.typography.bodyMedium)
        }
        item { Heading(Res.string.jira_comments) }
        if (issue.comments.isEmpty()) item { Text(stringResource(Res.string.jira_no_comments), style = MaterialTheme.typography.bodyMedium) }
        items(issue.comments) { comment -> Comment(comment) }
    }
    if (isMoving) Moves(issue, onMove = { id -> isMoving = false; model.move(id) }, onDone = { isMoving = false })
}

/** The states the issue can move to, as Jira offers them. */
@Composable
private fun Moves(issue: JiraIssueView, onMove: (String) -> Unit, onDone: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text(stringResource(Res.string.jira_move)) },
        text = {
            Column {
                issue.transitions.forEach { transition ->
                    Text(
                        transition.toName,
                        style = MaterialTheme.typography.bodyLarge,
                        modifier = Modifier.fillMaxWidth().clickable { onMove(transition.id) }.padding(vertical = 12.dp),
                    )
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDone) { Text(stringResource(Res.string.cancel)) } },
    )
}

@Composable
private fun Fields(issue: JiraIssueView) {
    val fields = listOf(
        Res.string.jira_assignee to issue.assignee,
        Res.string.jira_reporter to issue.reporter,
        Res.string.jira_priority to issue.priority,
        Res.string.jira_sprint to issue.sprint,
        Res.string.jira_estimate to issue.estimate,
    ).filter { (_, value) -> value.isNotBlank() }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        fields.forEach { (label, value) ->
            Row {
                Text(stringResource(label), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(0.35f))
                Text(value, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(0.65f))
            }
        }
    }
}

@Composable
private fun Heading(text: StringResource) {
    Text(stringResource(text), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
}

@Composable
private fun Comment(comment: JiraComment) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text("${comment.author} · ${shortDate(comment.created)}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(markdown(comment.body), style = MaterialTheme.typography.bodyMedium)
    }
}

/** Jira's "2026-12-01T10:00:00.000+0100" as "2026-12-01 10:00". */
private fun shortDate(iso: String): String = iso.take(16).replace('T', ' ')

/** Where a comment is written; it empties once Jira has it, not before. */
@Composable
private fun CommentBox(model: IssueModel, isActing: Boolean) {
    var text by rememberSaveable { mutableStateOf("") }
    LaunchedEffect(model) { model.commented.collect { text = "" } }
    Surface(tonalElevation = 3.dp) {
        Row(Modifier.fillMaxWidth().imePadding().padding(8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(value = text, onValueChange = { text = it }, placeholder = { Text(stringResource(Res.string.jira_comment_hint)) }, modifier = Modifier.weight(1f), maxLines = 4)
            val canSend = !isActing && text.isNotBlank()
            Button(onClick = { model.comment(text) }, enabled = canSend) { Text(stringResource(Res.string.jira_send)) }
        }
    }
}
