package dev.bento.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.back
import dev.bento.mobile.resources.pair_again
import dev.bento.mobile.resources.retry
import dev.bento.mobile.resources.section_jira
import dev.bento.mobile.resources.section_review
import dev.bento.mobile.resources.section_tasks
import dev.bento.mobile.resources.section_terminals
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

/** The app's sections, switched from the bar at the bottom. */
enum class Section(val label: StringResource, val glyph: String) {
    Terminals(Res.string.section_terminals, ">_"),
    Tasks(Res.string.section_tasks, "⎇"),
    Review(Res.string.section_review, "◫"),
    Jira(Res.string.section_jira, "◆"),
}

@Composable
fun SectionBar(current: Section, onSelect: (Section) -> Unit) {
    NavigationBar {
        Section.entries.forEach { section ->
            NavigationBarItem(
                selected = section == current,
                onClick = { onSelect(section) },
                // The label says it: the glyph is decoration.
                icon = { Text(section.glyph, modifier = Modifier.clearAndSetSemantics {}) },
                label = { Text(stringResource(section.label)) },
            )
        }
    }
}

@Composable
fun BackButton(onBack: () -> Unit) {
    val spoken = stringResource(Res.string.back)
    TextButton(onClick = onBack, modifier = Modifier.semantics { contentDescription = spoken }) { Text("←") }
}

/** A list's body: a spinner while asking, why it failed, the empty message or the items. */
@Composable
fun <T> ListBody(state: ListState<T>, empty: String, onRetry: () -> Unit, onUnpair: () -> Unit, items: @Composable (List<T>) -> Unit) {
    when (state) {
        ListState.Loading -> Box(Modifier.fillMaxSize()) { CircularProgressIndicator(Modifier.align(Alignment.Center)) }
        is ListState.Failed -> Failure(state.problem, onRetry, onUnpair)
        is ListState.Listed -> if (state.items.isEmpty()) Message(empty) else items(state.items)
    }
}

@Composable
private fun Failure(problem: Problem, onRetry: () -> Unit, onUnpair: () -> Unit) {
    Column(Modifier.fillMaxSize().padding(24.dp), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
        ProblemText(problem)
        if (problem == Problem.WrongToken) {
            Button(onClick = onUnpair) { Text(stringResource(Res.string.pair_again)) }
            return@Column
        }
        Button(onClick = onRetry) { Text(stringResource(Res.string.retry)) }
    }
}

@Composable
private fun Message(text: String) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
        Text(text, style = MaterialTheme.typography.bodyLarge)
    }
}
