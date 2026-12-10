package dev.bento.mobile.ui.pairing

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.resources.Res
import dev.bento.mobile.resources.pairing_connect
import dev.bento.mobile.resources.pairing_help
import dev.bento.mobile.resources.pairing_link
import dev.bento.mobile.resources.pairing_title
import dev.bento.mobile.ui.ProblemText
import org.jetbrains.compose.resources.stringResource

/** Pairing with the Mac: paste the link the desktop's remote control shows. */
@Composable
fun PairingScreen(model: PairingModel, onPaired: (Pairing) -> Unit) {
    val state by model.state.collectAsState()
    var link by rememberSaveable { mutableStateOf("") }

    LaunchedEffect(model) { model.paired.collect(onPaired) }

    Column(
        Modifier.fillMaxSize().safeDrawingPadding().imePadding().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp, alignment = androidx.compose.ui.Alignment.CenterVertically),
    ) {
        Text(stringResource(Res.string.pairing_title), style = MaterialTheme.typography.headlineMedium)
        Text(stringResource(Res.string.pairing_help), style = MaterialTheme.typography.bodyMedium)
        OutlinedTextField(
            value = link,
            onValueChange = { link = it },
            label = { Text(stringResource(Res.string.pairing_link)) },
            singleLine = true,
            enabled = !state.isChecking,
            isError = state.problem != null,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Uri,
                imeAction = ImeAction.Go,
            ),
            keyboardActions = KeyboardActions(onGo = { model.pair(link) }),
            modifier = Modifier.fillMaxWidth(),
        )
        state.problem?.let { ProblemText(it) }
        // Nothing to check until something is pasted.
        val canConnect = !state.isChecking && link.isNotBlank()
        Button(onClick = { model.pair(link) }, enabled = canConnect, modifier = Modifier.fillMaxWidth()) {
            if (state.isChecking) CircularProgressIndicator(Modifier.padding(2.dp)) else Text(stringResource(Res.string.pairing_connect))
        }
    }
}
