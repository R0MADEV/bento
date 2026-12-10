package dev.bento.mobile.ui.jira

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.JiraAccount
import dev.bento.mobile.domain.JiraBoard
import dev.bento.mobile.domain.JiraBoardView
import dev.bento.mobile.domain.JiraLane
import dev.bento.mobile.domain.JiraPerson
import dev.bento.mobile.ui.FakeJira
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class JiraModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val deitu = JiraBoard(id = 7, name = "Deitu")
    private val acme = JiraAccount(id = "acme", site = "https://acme.atlassian.net")
    private val other = JiraAccount(id = "other", site = "https://other.atlassian.net", board = deitu, opening = true)
    private val ana = JiraPerson(id = "a-1", name = "Ana", avatar = "")
    private val todo = JiraLane(name = "", category = "todo", issues = emptyList())

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    private fun asked(account: String, board: Long?, assignee: String?) = Triple(account, board, assignee)

    @Test
    fun itOpensOnTheAccountUsedLastInAnyClientAndOnItsBoard() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(acme, other), view = JiraBoardView(lanes = listOf(todo), people = listOf(ana), me = "a-1"))
        val model = JiraModel(jira)

        model.refresh()
        runCurrent()

        assertEquals(other, model.state.value.account)
        assertEquals(JiraSource.Board(id = 7, name = "Deitu"), model.state.value.source)
        assertEquals(ListState.Listed(listOf(todo)), model.state.value.lanes)
        assertEquals(listOf(ana), model.state.value.people)
        assertEquals("a-1", model.state.value.me)
        assertEquals(listOf(asked("other", 7, null)), jira.askedBoards)
    }

    /** The board an account shows is the daemon's to say: what the list said when it
     *  was read may have been changed since, here or in another client. */
    @Test
    fun goingBackToAnAccountOpensTheBoardChosenSinceNotTheOneFirstRead() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(acme, other))
        val model = JiraModel(jira)
        model.refresh()
        runCurrent()
        val sprint = JiraBoard(id = 34, name = "Sprint")

        model.show(JiraSource.Board(id = 34, name = "Sprint"))
        runCurrent()
        model.pick(acme)
        runCurrent()
        model.pick(other)
        runCurrent()

        assertEquals(JiraSource.Board(id = 34, name = "Sprint"), model.state.value.source)
        assertEquals("other" to sprint, jira.choices.last())
        assertEquals(asked("other", 34, null), jira.askedBoards.last())
    }

    @Test
    fun itOpensOnTheAccountTheDaemonSays() = runTest(dispatcher) {
        // Which one is the core's (`bento_jira::choice::opening`), as for every client.
        val jira = FakeJira(accounts = listOf(other.copy(opening = false, board = null), acme.copy(opening = true)))
        val model = JiraModel(jira)

        model.refresh()
        runCurrent()

        assertEquals(listOf(asked("acme", null, null)), jira.askedBoards)
    }

    @Test
    fun aBoardChosenIsKeptForEveryClientAndShown() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(acme))
        val model = JiraModel(jira)
        model.refresh()
        runCurrent()

        model.show(JiraSource.Board(id = 7, name = "Deitu"))
        runCurrent()
        model.show(JiraSource.Mine)
        runCurrent()

        assertEquals(listOf("acme" to deitu, "acme" to null), jira.choices)
        assertEquals(listOf(asked("acme", null, null), asked("acme", 7, null), asked("acme", null, null)), jira.askedBoards)
    }

    @Test
    fun aBoardIsFilteredByThePersonPickedAndAnotherBoardStartsWithEveryone() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(other))
        val model = JiraModel(jira)
        model.refresh()
        runCurrent()

        model.filter("a-1")
        runCurrent()
        model.show(JiraSource.Board(id = 9, name = "Otro"))
        runCurrent()

        assertEquals(listOf(asked("other", 7, null), asked("other", 7, "a-1"), asked("other", 9, null)), jira.askedBoards)
    }

    @Test
    fun anotherAccountOpensOnItsOwnBoardAndBecomesTheOneInUse() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(acme, other.copy(opening = false)))
        val model = JiraModel(jira)
        model.refresh()
        runCurrent()

        model.pick(jira.accounts.last())
        runCurrent()

        assertEquals(asked("other", 7, null), jira.askedBoards.last())
        assertEquals("other" to deitu, jira.choices.last())
    }

    @Test
    fun withoutAccountsNothingIsAskedAndItSaysSo() = runTest(dispatcher) {
        val jira = FakeJira()
        val model = JiraModel(jira)

        model.refresh()
        runCurrent()

        assertEquals(null, model.state.value.account)
        assertEquals(ListState.Listed(emptyList()), model.state.value.lanes)
        assertEquals(emptyList(), jira.askedBoards)
    }

    @Test
    fun aFailureSaysWhy() = runTest(dispatcher) {
        val model = JiraModel(FakeJira().apply { failure = DaemonError.Unauthorized() })

        model.refresh()
        runCurrent()

        assertEquals(ListState.Failed(Problem.WrongToken), model.state.value.lanes)
    }

    @Test
    fun boardsAreSearchedByNameAsJiraOnlyGivesTheFirstOnes() = runTest(dispatcher) {
        val jira = FakeJira(accounts = listOf(acme))
        val model = JiraModel(jira)
        model.refresh()
        runCurrent()

        model.loadBoards()
        runCurrent()
        model.loadBoards("COMMS")
        runCurrent()

        assertEquals(listOf("", "COMMS"), jira.boardSearches)
        assertEquals(ListState.Listed(listOf(deitu)), model.boards.value)
    }
}
