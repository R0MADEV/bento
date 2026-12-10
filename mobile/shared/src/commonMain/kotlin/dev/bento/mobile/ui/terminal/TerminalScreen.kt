package dev.bento.mobile.ui.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.Preferences
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.cancel
import dev.bento.mobile.resources.terminal_close
import dev.bento.mobile.resources.terminal_close_confirm
import dev.bento.mobile.resources.terminal_connected
import dev.bento.mobile.resources.terminal_reconnecting
import dev.bento.mobile.resources.terminal_untitled
import dev.bento.mobile.ui.BackButton
import org.jetbrains.compose.resources.stringResource

private val CONNECTED = Color(0xFF4ADE80)
private val HEADER_HEIGHT = 40.dp

/** The status bar and, in landscape, the camera's notch: the header keeps clear of both. */
private val TopInsets: WindowInsets
    @Composable get() = WindowInsets.statusBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)
private val DISCONNECTED = Color(0xFFFBBF24)

/** One terminal of the Mac, full screen, with the keys the phone lacks under it. */
@Composable
fun TerminalScreen(model: TerminalSessionModel, preferences: Preferences, onBack: () -> Unit) {
    val state by model.state.collectAsState()
    var isCtrlHeld by remember { mutableStateOf(false) }
    var isAskingToClose by remember { mutableStateOf(false) }

    // As in the web client: a terminal that ended takes you back to the list.
    LaunchedEffect(state.hasExited) { if (state.hasExited) onBack() }

    // Landscape is for reading the terminal: all of the screen but the keys goes to it. The
    // system's back gesture still leaves, and closing the terminal is a turn of the phone away.
    val size = LocalWindowInfo.current.containerSize
    val isLandscape = size.width > size.height
    FullScreen(isOn = isLandscape)

    Scaffold(
        topBar = {
            if (!isLandscape) Header(state.title, state.isConnected, onBack = onBack, onClose = { isAskingToClose = true })
        },
        contentWindowInsets = WindowInsets.systemBars.union(WindowInsets.displayCutout),
    ) { padding ->
        Column(Modifier.padding(padding).consumeWindowInsets(padding).imePadding().fillMaxSize()) {
            TerminalView(
                paintings = model.paintings,
                size = state.size,
                fontSize = remember { preferences.fontSize() ?: Page.DEFAULT_FONT_SIZE },
                onFitted = model::fitted,
                onZoomed = preferences::keepFontSize,
                onTyped = { text ->
                    model.type(if (isCtrlHeld) Keys.withCtrl(text) else text)
                    isCtrlHeld = false
                },
                modifier = Modifier.weight(1f).fillMaxWidth().background(Color.Black),
            )
            KeyBar(isCtrlHeld = isCtrlHeld, onCtrl = { isCtrlHeld = !isCtrlHeld }, onKey = model::type)
        }
    }

    if (isAskingToClose) {
        AlertDialog(
            onDismissRequest = { isAskingToClose = false },
            title = { Text(stringResource(Res.string.terminal_close)) },
            text = { Text(stringResource(Res.string.terminal_close_confirm)) },
            confirmButton = {
                TextButton(onClick = { isAskingToClose = false; model.closeTerminal() }) { Text(stringResource(Res.string.terminal_close)) }
            },
            dismissButton = { TextButton(onClick = { isAskingToClose = false }) { Text(stringResource(Res.string.cancel)) } },
        )
    }
}

/** As low as its buttons can be and still be easy to tap: on a phone every row of the
 *  terminal counts, landscape most of all. */
@Composable
private fun Header(title: String, isConnected: Boolean, onBack: () -> Unit, onClose: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.surface) {
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(TopInsets).height(HEADER_HEIGHT),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            BackButton(onBack)
            Title(title, isConnected, Modifier.weight(1f))
            TextButton(onClick = onClose) { Text(stringResource(Res.string.terminal_close), style = MaterialTheme.typography.labelLarge) }
        }
    }
}

@Composable
private fun Title(title: String, isConnected: Boolean, modifier: Modifier) {
    val status = stringResource(if (isConnected) Res.string.terminal_connected else Res.string.terminal_reconnecting)
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(8.dp).clip(CircleShape).background(if (isConnected) CONNECTED else DISCONNECTED)
                .semantics { contentDescription = status },
        )
        Spacer(Modifier.width(8.dp))
        // A terminal just opened has no title until its shell gives one.
        Text(title.ifBlank { stringResource(Res.string.terminal_untitled) }, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
    }
}
