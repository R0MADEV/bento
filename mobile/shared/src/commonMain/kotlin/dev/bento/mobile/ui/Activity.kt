package dev.bento.mobile.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.activity_bell
import dev.bento.mobile.resources.activity_waiting
import dev.bento.mobile.resources.activity_working
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

private val CALLING = Color(0xFFF87171)
private val WAITING = Color(0xFFFB923C)
private val WORKING = Color(0xFF9ECE6A)

/** An agent and what it is doing, as the core says (`bento_core::activity`): calling for the
 *  user first, the thing to see from afar. Nothing when there is nothing to say. */
@Composable
fun ActivityText(agent: String?, activity: String, attention: String?, modifier: Modifier = Modifier) {
    val doing = doingOf(agent, activity, attention) ?: return
    val words = listOfNotNull(agent, doing.first?.let { stringResource(it) }).joinToString(" · ")
    if (words.isEmpty()) return
    Text(words, color = doing.second, maxLines = 1, modifier = modifier)
}

/** What to say and in which colour; none when there is nothing to say. */
@Composable
private fun doingOf(agent: String?, activity: String, attention: String?): Pair<StringResource?, Color>? {
    if (attention == "bell") return Res.string.activity_bell to CALLING
    if (attention == "waiting") return Res.string.activity_waiting to WAITING
    if (activity == "working") return Res.string.activity_working to WORKING
    if (agent == null) return null
    return null to MaterialTheme.colorScheme.primary
}
