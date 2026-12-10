package dev.bento.mobile.ui.terminal

import dev.bento.mobile.domain.TerminalSize
import dev.bento.mobile.ui.FakeConnector
import dev.bento.mobile.ui.FakeLink
import dev.bento.mobile.ui.FakeTerminals
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class TerminalSessionModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val resize = """{"type":"resize","rows":30,"cols":90}"""
    private val phone = TerminalSize(rows = 30, cols = 90)

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    private fun TestScope.session(connector: FakeConnector, terminals: FakeTerminals = FakeTerminals()): Pair<TerminalSessionModel, List<Painting>> {
        val model = TerminalSessionModel(id = "pty-1", title = "zsh", connector = connector, terminals = terminals)
        val painted = mutableListOf<Painting>()
        backgroundScope.launch(dispatcher) { model.paintings.toList(painted) }
        runCurrent()
        return model to painted
    }

    @Test
    fun theTerminalsOutputIsPaintedAndItsTitleAndSizeFollowed() = runTest(dispatcher) {
        val link = FakeLink()
        val (model, painted) = session(FakeConnector(link))

        link.arrive("hello\r\n")
        link.arrive("""{"type":"title","value":"vim"}""")
        link.arrive("""{"type":"size","rows":40,"cols":120}""")
        runCurrent()

        assertEquals(listOf<Painting>(Painting.Write("hello\r\n")), painted)
        assertTrue(model.state.value.isConnected)
        assertEquals("vim", model.state.value.title)
        assertEquals(TerminalSize(rows = 40, cols = 120), model.state.value.size)
    }

    @Test
    fun itAsksForItsOwnSizeOnConnectingAndWhenTheScreenChanges() = runTest(dispatcher) {
        val link = FakeLink()
        val (model, _) = session(FakeConnector(link))

        model.fitted(phone)
        runCurrent()

        assertEquals(listOf(resize), link.sent)
    }

    @Test
    fun theSameSizeMeasuredAgainIsNotAskedForAgain() = runTest(dispatcher) {
        // Each resize reaches the shell as a SIGWINCH, and prompts repaint on it.
        val link = FakeLink()
        val (model, _) = session(FakeConnector(link))

        model.fitted(phone)
        model.fitted(phone)
        runCurrent()

        assertEquals(listOf(resize), link.sent)
    }

    @Test
    fun typingWhileAnotherClientHasTheSizeOnlyTypesTheDaemonGivesItBack() = runTest(dispatcher) {
        // `bento_core::pty::size_to_claim`: the daemon takes the size back for it.
        val link = FakeLink()
        val (model, _) = session(FakeConnector(link))
        model.fitted(phone)
        link.arrive("""{"type":"size","rows":50,"cols":200}""")
        runCurrent()
        link.sent.clear()

        model.type("ls\r")
        runCurrent()

        assertEquals(listOf("ls\r"), link.sent)
    }

    @Test
    fun typingAtItsOwnSizeOnlyTypes() = runTest(dispatcher) {
        val link = FakeLink()
        val (model, _) = session(FakeConnector(link))
        model.fitted(phone)
        link.arrive("""{"type":"size","rows":30,"cols":90}""")
        runCurrent()
        link.sent.clear()

        model.type("q")
        runCurrent()

        assertEquals(listOf("q"), link.sent)
    }

    @Test
    fun aDroppedSocketIsReopenedAfterAPauseAndRepaintedFromScratch() = runTest(dispatcher) {
        val first = FakeLink()
        val second = FakeLink()
        val connector = FakeConnector(first, null, second)
        val (model, painted) = session(connector)

        first.end()
        runCurrent()
        assertFalse(model.state.value.isConnected)
        advanceTimeBy(1_001)
        assertEquals(2, connector.attempts, "the first retry after a second")
        advanceTimeBy(1_999)
        assertEquals(2, connector.attempts, "the next one waits twice as long")
        advanceTimeBy(2)

        assertEquals(3, connector.attempts)
        assertTrue(model.state.value.isConnected)
        assertEquals(listOf<Painting>(Painting.Reset), painted, "the daemon replays the scrollback on a clean screen")
    }

    @Test
    fun whatIsTypedWhileDisconnectedIsNotSentLater() = runTest(dispatcher) {
        val first = FakeLink()
        val second = FakeLink()
        val (model, _) = session(FakeConnector(first, second))
        first.end()
        runCurrent()

        model.type("rm -rf build\r")
        advanceTimeBy(1_001)

        assertEquals(emptyList(), second.sent)
    }

    @Test
    fun aTerminalThatExitsIsNotReopened() = runTest(dispatcher) {
        val link = FakeLink()
        val connector = FakeConnector(link, FakeLink())
        val (model, _) = session(connector)

        link.arrive("""{"type":"exit"}""")
        link.end()
        advanceTimeBy(60_000)

        assertTrue(model.state.value.hasExited)
        assertEquals(1, connector.attempts)
    }

    @Test
    fun closingItAsksTheDaemonAndEndsTheSession() = runTest(dispatcher) {
        val terminals = FakeTerminals()
        val link = FakeLink()
        val (model, _) = session(FakeConnector(link), terminals)

        model.closeTerminal()
        runCurrent()

        assertEquals(listOf("pty-1"), terminals.closed)
        assertTrue(model.state.value.hasExited)
    }
}
