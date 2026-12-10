package dev.bento.mobile.ui.pairing

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.ui.FakeStore
import dev.bento.mobile.ui.FakeTerminals
import dev.bento.mobile.ui.Problem
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class PairingModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val link = "http://100.64.0.7:7878/?token=a1"
    private val store = FakeStore()
    private val terminals = FakeTerminals()

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    private fun model() = PairingModel(store) { terminals.list() }

    @Test
    fun aWorkingLinkIsKeptAndPairs() = runTest(dispatcher) {
        val model = model()

        model.pair(link)
        runCurrent()

        val expected = Pairing(baseUrl = "http://100.64.0.7:7878", token = "a1")
        assertEquals(expected, store.kept)
        assertEquals(expected, model.paired.first())
    }

    @Test
    fun somethingThatIsNoLinkIsNotEvenTried() = runTest(dispatcher) {
        val model = model()

        model.pair("hola")
        runCurrent()

        assertEquals(PairingState(problem = Problem.InvalidLink), model.state.value)
        assertNull(store.kept)
    }

    @Test
    fun aLinkThatDoesNotWorkIsNotKept() = runTest(dispatcher) {
        val model = model()
        terminals.failure = DaemonError.Unauthorized()

        model.pair(link)
        runCurrent()

        assertEquals(PairingState(problem = Problem.WrongToken), model.state.value)
        assertNull(store.kept)
    }
}
