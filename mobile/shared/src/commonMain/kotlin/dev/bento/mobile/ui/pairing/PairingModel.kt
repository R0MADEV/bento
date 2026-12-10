package dev.bento.mobile.ui.pairing

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.domain.PairingStore
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.attempt
import dev.bento.mobile.ui.problemOf
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

data class PairingState(val isChecking: Boolean = false, val problem: Problem? = null)

/** Pairs the phone with the Mac from the remote control's link: it is kept only once the
 *  daemon has answered to it, so a wrong one is never saved. */
class PairingModel(
    private val store: PairingStore,
    /** Fails when the daemon does not answer to the pairing. */
    private val reaches: suspend (Pairing) -> Unit,
) : ViewModel() {
    private val current = MutableStateFlow(PairingState())
    val state: StateFlow<PairingState> = current.asStateFlow()

    private val done = Channel<Pairing>(Channel.BUFFERED)
    val paired: Flow<Pairing> = done.receiveAsFlow()

    fun pair(link: String) {
        val pairing = Pairing.parse(link)
        if (pairing == null) {
            current.value = PairingState(problem = Problem.InvalidLink)
            return
        }
        current.value = PairingState(isChecking = true)
        viewModelScope.launch {
            attempt { reaches(pairing) }
                .onSuccess {
                    store.save(pairing)
                    current.value = PairingState()
                    done.send(pairing)
                }
                .onFailure { current.value = PairingState(problem = problemOf(it)) }
        }
    }
}
