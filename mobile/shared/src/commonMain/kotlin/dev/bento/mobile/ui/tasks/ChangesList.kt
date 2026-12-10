package dev.bento.mobile.ui.tasks

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.bento.mobile.domain.DiffLine
import dev.bento.mobile.domain.TaskChange
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.change_staged
import dev.bento.mobile.resources.change_staged_modified
import dev.bento.mobile.resources.change_unstaged
import dev.bento.mobile.resources.change_untracked
import dev.bento.mobile.resources.changes_empty
import dev.bento.mobile.ui.ListBody
import dev.bento.mobile.ui.ProblemText
import org.jetbrains.compose.resources.stringResource

private val ADDED = Color(0xFF4ADE80)
private val REMOVED = Color(0xFFF87171)
private val CODE = 11.sp
private val CODE_LINE = 15.sp

/** A task's changed files; tapping one unfolds its diff, in one column: two do not fit a phone. */
@Composable
fun ChangesList(model: ChangesModel, onUnpair: () -> Unit) {
    val state by model.state.collectAsState()
    val unfolded by model.unfolded.collectAsState()
    LaunchedEffect(Unit) { model.refresh() }

    ListBody(state, stringResource(Res.string.changes_empty), onRetry = model::refresh, onUnpair = onUnpair) { changes ->
        LazyColumn(Modifier.fillMaxSize()) {
            changes.forEach { change -> file(change, unfolded[change.path], onToggle = { model.toggle(change.path) }) }
        }
    }
}

private fun LazyListScope.file(change: TaskChange, diff: FileDiff?, onToggle: () -> Unit) {
    item(key = "file:" + change.path) {
        FileRow(change, isUnfolded = diff != null, onToggle)
        HorizontalDivider()
    }
    when (diff) {
        null -> Unit
        FileDiff.Loading -> item(key = "loading:" + change.path) { Loading() }
        is FileDiff.Failed -> item(key = "failed:" + change.path) { ProblemText(diff.problem, Modifier.padding(12.dp)) }
        is FileDiff.Shown -> items(diff.lines.withIndex().toList(), key = { (at, _) -> "line:${change.path}:$at" }) { (_, line) -> Line(line) }
    }
}

@Composable
private fun Loading() {
    Box(Modifier.fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator(Modifier.size(24.dp)) }
}

@Composable
private fun FileRow(change: TaskChange, isUnfolded: Boolean, onToggle: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onToggle).padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(if (isUnfolded) "▾" else "▸", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Column(Modifier.weight(1f)) {
            Text(change.path, style = MaterialTheme.typography.bodyMedium, fontFamily = FontFamily.Monospace, maxLines = 2)
            Text(stateText(change.state), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (change.added > 0) Text("+${change.added}", color = ADDED, style = MaterialTheme.typography.labelMedium)
        if (change.removed > 0) Text("−${change.removed}", color = REMOVED, style = MaterialTheme.typography.labelMedium)
    }
}

/** A line of the diff: its number in the file as it is now (or was, for a removed one),
 *  then the code, wrapped rather than cut. */
@Composable
private fun Line(line: DiffLine) {
    if (line.kind == "hunk") {
        Text(
            line.text,
            fontFamily = FontFamily.Monospace,
            fontSize = CODE,
            lineHeight = CODE_LINE,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 8.dp, vertical = 4.dp),
        )
        return
    }
    val (marker, behind) = marked(line.kind)
    Row(Modifier.fillMaxWidth().background(behind)) {
        Text(
            (line.newNo ?: line.oldNo)?.toString().orEmpty(),
            fontFamily = FontFamily.Monospace,
            fontSize = CODE,
            lineHeight = CODE_LINE,
            textAlign = TextAlign.End,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.width(36.dp).padding(end = 4.dp),
        )
        Text(coloured(marker, line), fontFamily = FontFamily.Monospace, fontSize = CODE,
            lineHeight = CODE_LINE, modifier = Modifier.weight(1f).padding(end = 8.dp))
    }
}

/** The line after its [marker], each piece in the desktop's colour for its kind. */
private fun coloured(marker: String, line: DiffLine): AnnotatedString = buildAnnotatedString {
    append(marker)
    if (line.tokens.isEmpty()) {
        append(line.text)
        return@buildAnnotatedString
    }
    line.tokens.forEach { token ->
        val style = CodeColors[token.kind]
        if (style == null) append(token.text) else withStyle(style) { append(token.text) }
    }
}

/** The desktop's diff colours (`.hljs-*` in its styles). */
private val CodeColors = mapOf(
    "keyword" to SpanStyle(color = Color(0xFFBB9AF7)),
    "string" to SpanStyle(color = Color(0xFF9ECE6A)),
    "comment" to SpanStyle(color = Color(0xFF565F89), fontStyle = FontStyle.Italic),
    "number" to SpanStyle(color = Color(0xFFFF9E64)),
    "title" to SpanStyle(color = Color(0xFF7AA2F7)),
)

/** The sign a line starts with and the colour behind it. */
private fun marked(kind: String): Pair<String, Color> = when (kind) {
    "added" -> "+ " to ADDED.copy(alpha = 0.12f)
    "removed" -> "- " to REMOVED.copy(alpha = 0.12f)
    else -> "  " to Color.Transparent
}

@Composable
private fun stateText(state: String): String = when (state) {
    "untracked" -> stringResource(Res.string.change_untracked)
    "staged + modified" -> stringResource(Res.string.change_staged_modified)
    "staged" -> stringResource(Res.string.change_staged)
    else -> stringResource(Res.string.change_unstaged)
}
