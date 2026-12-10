package dev.bento.mobile.ui.list

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.ui.FakeTerminals
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import dev.bento.mobile.ui.terminal
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class TerminalListModelTest {
    private val dispatcher = StandardTestDispatcher()

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    @Test
    fun itListsTheMacsTerminalsWhenAsked() = runTest(dispatcher) {
        val model = TerminalListModel(FakeTerminals(listOf(terminal("pty-1"), terminal("pty-2"))))
        assertEquals(ListState.Loading, model.state.value)

        model.refresh()
        runCurrent()

        assertEquals(listOf("pty-1", "pty-2"), (model.state.value as ListState.Listed).items.map { it.id })
    }

    @Test
    fun aFailureSaysWhy() = runTest(dispatcher) {
        val terminals = FakeTerminals().apply { failure = DaemonError.Unreachable(IllegalStateException()) }
        val model = TerminalListModel(terminals)
        model.refresh()
        runCurrent()
        assertEquals(ListState.Failed(Problem.Unreachable), model.state.value)

        terminals.failure = null
        model.refresh()
        runCurrent()

        assertEquals(ListState.Listed(emptyList()), model.state.value)
    }

    @Test
    fun aNewTerminalIsOpenedAndEnteredAtOnce() = runTest(dispatcher) {
        val model = TerminalListModel(FakeTerminals())
        runCurrent()

        model.openNew()
        runCurrent()

        assertEquals("pty-new", model.opened.first().id)
    }

    @Test
    fun aTasksListAsksForAndOpensOnlyItsOwnTerminals() = runTest(dispatcher) {
        val terminals = FakeTerminals()
        val model = TerminalListModel(terminals, task = "/u/bento-login")

        model.refresh()
        model.openNew()
        runCurrent()

        assertEquals(listOf<String?>("/u/bento-login", "/u/bento-login"), terminals.asked)
    }
}
