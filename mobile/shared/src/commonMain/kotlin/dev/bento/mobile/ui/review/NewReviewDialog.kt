package dev.bento.mobile.ui.review

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.cancel
import dev.bento.mobile.resources.review_agent
import dev.bento.mobile.resources.review_branch
import dev.bento.mobile.resources.review_launch
import dev.bento.mobile.resources.review_new
import org.jetbrains.compose.resources.stringResource

/** What to review (a branch, or the uncommitted changes) and with which of the daemon's
 *  [agents], the first picked. Until the daemon names them, there is nothing to launch with. */
@Composable
fun NewReviewDialog(branches: List<String>, agents: List<ReviewAgent>, onLaunch: (branch: String?, agent: String) -> Unit, onDismiss: () -> Unit) {
    var branch by remember { mutableStateOf<String?>(null) }
    var picked by remember { mutableStateOf<String?>(null) }
    val agent = picked ?: agents.firstOrNull()?.id
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(Res.string.review_new)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(Res.string.review_branch), style = MaterialTheme.typography.labelLarge)
                Column(Modifier.heightIn(max = 280.dp).verticalScroll(rememberScrollState())) {
                    Choice(reviewedText(null), selected = branch == null) { branch = null }
                    for (each in branches) Choice(each, selected = branch == each) { branch = each }
                }
                Text(stringResource(Res.string.review_agent), style = MaterialTheme.typography.labelLarge)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (each in agents) FilterChip(selected = agent == each.id, onClick = { picked = each.id }, label = { Text(each.label) })
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { agent?.let { onLaunch(branch, it) } }, enabled = agent != null) { Text(stringResource(Res.string.review_launch)) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(Res.string.cancel)) } },
    )
}

@Composable
private fun Choice(label: String, selected: Boolean, onPick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onPick), verticalAlignment = Alignment.CenterVertically) {
        RadioButton(selected = selected, onClick = onPick)
        Text(label)
    }
}
