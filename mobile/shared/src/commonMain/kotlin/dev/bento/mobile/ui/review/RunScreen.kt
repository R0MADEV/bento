package dev.bento.mobile.ui.review

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.ReviewAction
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.review_stop
import dev.bento.mobile.resources.review_title
import dev.bento.mobile.resources.review_waiting
import dev.bento.mobile.ui.BackButton
import dev.bento.mobile.ui.ProblemText
import dev.bento.mobile.ui.ScaledText
import dev.bento.mobile.ui.TextSizeButtons
import dev.bento.mobile.ui.markdown
import org.jetbrains.compose.resources.stringResource

/** One review, heard from its first line. Going back only stops following it: it goes on in
 *  the daemon, and Stop is what ends it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RunScreen(model: RunModel, onBack: () -> Unit) {
    val view by model.state.collectAsState()
    LaunchedEffect(Unit) { model.follow() }

    val run = view.run
    val isLive = run?.live ?: !view.ended
    val canStop = run != null && ReviewAction.Stop in run.rowActions
    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = { BackButton(onBack) },
                title = { Text(run?.let { reviewedText(it.branch) } ?: stringResource(Res.string.review_title), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                actions = {
                    TextSizeButtons("review.report")
                    if (canStop) TextButton(onClick = model::cancel) { Text(stringResource(Res.string.review_stop)) }
                },
            )
        },
    ) { padding ->
        ScaledText("review.report") {
            Column(Modifier.padding(padding).fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp)) {
                if (isLive) LinearProgressIndicator(Modifier.padding(bottom = 8.dp))
                run?.let { Text("${progressText(it.progress)} · ${agentsText(it)}", style = MaterialTheme.typography.labelMedium) }
                view.tool?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                view.problem?.let { ProblemText(it) }
                for (error in view.errors) Text(error, color = MaterialTheme.colorScheme.error)
                val waiting = view.text.isBlank() && isLive
                if (waiting) Text(stringResource(Res.string.review_waiting), color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(markdown(view.text), style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
