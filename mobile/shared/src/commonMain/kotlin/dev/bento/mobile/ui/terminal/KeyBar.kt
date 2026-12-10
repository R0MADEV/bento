package dev.bento.mobile.ui.terminal

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.key_ctrl
import dev.bento.mobile.resources.key_down
import dev.bento.mobile.resources.key_left
import dev.bento.mobile.resources.key_right
import dev.bento.mobile.resources.key_up
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

/** The keys a phone keyboard lacks. Ctrl holds until the next key, which it combines. */
@Composable
internal fun KeyBar(isCtrlHeld: Boolean, onCtrl: () -> Unit, onKey: (String) -> Unit, modifier: Modifier = Modifier) {
    Surface(tonalElevation = 2.dp, modifier = modifier.fillMaxWidth()) {
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp)) {
            Key("Esc") { onKey(Keys.ESC) }
            Key("Tab") { onKey(Keys.TAB) }
            CtrlKey(isCtrlHeld, onCtrl)
            Key("←", Res.string.key_left) { onKey(Keys.LEFT) }
            Key("↑", Res.string.key_up) { onKey(Keys.UP) }
            Key("↓", Res.string.key_down) { onKey(Keys.DOWN) }
            Key("→", Res.string.key_right) { onKey(Keys.RIGHT) }
            for (symbol in listOf("|", "~", "/", "-")) Key(symbol) { onKey(symbol) }
        }
    }
}

@Composable
private fun Key(label: String, description: StringResource? = null, onClick: () -> Unit) {
    val spoken = description?.let { stringResource(it) }
    val described = if (spoken == null) Modifier else Modifier.semantics { contentDescription = spoken }
    TextButton(onClick = onClick, modifier = described) {
        Text(label, style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
private fun CtrlKey(isHeld: Boolean, onClick: () -> Unit) {
    val spoken = stringResource(Res.string.key_ctrl)
    val described = Modifier.semantics {
        contentDescription = spoken
        stateDescription = if (isHeld) "on" else "off"
    }
    if (isHeld) {
        FilledTonalButton(onClick = onClick, modifier = described) { Text("Ctrl") }
        return
    }
    TextButton(onClick = onClick, modifier = described) { Text("Ctrl") }
}
