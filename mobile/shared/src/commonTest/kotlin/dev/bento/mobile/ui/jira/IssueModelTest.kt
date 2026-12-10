package dev.bento.mobile.ui.jira

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.JiraIssueView
import dev.bento.mobile.ui.FakeJira
import dev.bento.mobile.ui.Problem
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class IssueModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val issue = JiraIssueView(key = "DEITU-12", summary = "Login con SSO", status = "To Do", statusCategory = "new")

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    private fun opened(jira: FakeJira): IssueModel = IssueModel(jira, account = "acme", key = "DEITU-12").also { it.refresh() }

    @Test
    fun itShowsTheIssue() = runTest(dispatcher) {
        val model = opened(FakeJira(issue = issue))
        runCurrent()

        assertEquals(IssueState.Shown(issue), model.state.value)
    }

    @Test
    fun movingItAsksJiraAndShowsItAgainAsItIsNow() = runTest(dispatcher) {
        val jira = FakeJira(issue = issue)
        val model = opened(jira)
        runCurrent()

        model.move("31")
        runCurrent()

        assertEquals(listOf("31"), jira.moves)
        assertEquals(listOf("DEITU-12", "DEITU-12"), jira.askedIssues)
        assertFalse(model.isActing.value)
    }

    @Test
    fun aCommentIsSentAndABlankOneIsNot() = runTest(dispatcher) {
        val jira = FakeJira(issue = issue)
        val model = opened(jira)
        runCurrent()

        model.comment("   ")
        model.comment("listo")
        runCurrent()

        assertEquals(listOf("listo"), jira.comments)
    }

    @Test
    fun aMoveJiraRefusesKeepsTheIssueAndSaysWhy() = runTest(dispatcher) {
        val jira = FakeJira(issue = issue)
        val model = opened(jira)
        runCurrent()
        jira.failure = DaemonError.Failed(502)

        model.move("31")
        runCurrent()

        assertEquals(IssueState.Shown(issue), model.state.value)
        assertEquals(Problem.ServiceFailed, model.actionProblem.value, "Jira said no, not the Mac")
    }

    @Test
    fun aCommentThatGotThroughIsSaidSoTheBoxEmptiesAndARefusedOneIsNot() = runTest(dispatcher) {
        val jira = FakeJira(issue = issue)
        val model = opened(jira)
        val heard = mutableListOf<Unit>()
        backgroundScope.launch(dispatcher) { model.commented.toList(heard) }
        runCurrent()

        jira.failure = DaemonError.Failed(502)
        model.comment("first try")
        runCurrent()
        assertEquals(emptyList(), heard, "refused: what was written stays")

        jira.failure = null
        model.comment("second try")
        runCurrent()
        assertEquals(listOf(Unit), heard)
    }
}
