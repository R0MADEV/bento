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

/** An agent and its tone, as the core decides it (`bento_core::activity::tone`): only
 *  worded and coloured here. Nothing when there is nothing to say. */
@Composable
fun ActivityText(agent: String?, tone: String, modifier: Modifier = Modifier) {
    val doing = doingOf(agent, tone) ?: return
    val words = listOfNotNull(agent, doing.first?.let { stringResource(it) }).joinToString(" · ")
    if (words.isEmpty()) return
    Text(words, color = doing.second, maxLines = 1, modifier = modifier)
}

/** What to say and in which colour; none when there is nothing to say. */
@Composable
private fun doingOf(agent: String?, tone: String): Pair<StringResource?, Color>? {
    if (tone == "calling") return Res.string.activity_bell to CALLING
    if (tone == "waiting") return Res.string.activity_waiting to WAITING
    if (tone == "working") return Res.string.activity_working to WORKING
    if (agent == null) return null
    return null to MaterialTheme.colorScheme.primary
}
