package dev.bento.mobile.ui.tasks

import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.ui.FakeAgents
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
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
class AgentsModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val claude = AgentSession(agent = "claude", id = "s-1", updatedAt = 5)

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    @Test
    fun itListsTheSessionsAgentsLeftInTheTask() = runTest(dispatcher) {
        val model = AgentsModel(FakeAgents(listOf(claude)), task = "/u/bento")

        model.refresh()
        runCurrent()

        assertEquals(ListState.Listed(listOf(claude)), model.state.value)
    }

    @Test
    fun resumingOneOpensItsTerminal() = runTest(dispatcher) {
        val agents = FakeAgents(listOf(claude))
        val model = AgentsModel(agents, task = "/u/bento")

        model.resume(claude)
        runCurrent()

        assertEquals(listOf("claude" to "s-1"), agents.resumed)
        assertEquals(Terminal(id = "pty-mobile-s-1", title = "claude", cwd = ""), model.opened.first())
    }

    @Test
    fun aSessionThatCannotBeResumedSaysWhy() = runTest(dispatcher) {
        val agents = FakeAgents(listOf(claude)).apply { failure = DaemonError.Unauthorized() }
        val model = AgentsModel(agents, task = "/u/bento")

        model.resume(claude)
        runCurrent()

        assertEquals(ListState.Failed(Problem.WrongToken), model.state.value)
    }
}
