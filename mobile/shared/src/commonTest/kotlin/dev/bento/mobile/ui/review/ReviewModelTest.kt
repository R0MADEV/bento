package dev.bento.mobile.ui.review

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewDestination
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.domain.ReviewStarted
import dev.bento.mobile.domain.ReviewSummary
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.ui.FakeTasks
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class ReviewModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val bento = TaskProject(repo = "/u/bento", name = "bento", tasks = emptyList())
    private val deitu = TaskProject(repo = "/u/deitu", name = "deitu", tasks = emptyList())
    private val running = ReviewRun(id = "2", cwd = "/u/bento", base = "main", branch = "feat/a", agents = "claude", state = "running", startedAt = 2)
    private val failed = ReviewRun(id = "1", cwd = "/u/bento", base = "main", branch = null, agents = "claude", state = "failed", startedAt = 1)
    private val onDeitu = ReviewRun(id = "3", cwd = "/u/deitu", base = "main", branch = "feat/d", agents = "claude", state = "done", startedAt = 3)
    private val byProject = listOf(ReviewGroup("/u/bento", "bento", listOf(running, failed)), ReviewGroup("/u/deitu", "deitu", listOf(onDeitu)))

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    private fun model(reviews: FakeReviews, projects: List<TaskProject> = listOf(bento, deitu)) = ReviewModel(FakeTasks(listed = projects), reviews)

    @Test
    fun itListsEveryProjectsReviewsAsTasksListsTheTasks() = runTest(dispatcher) {
        val reviews = FakeReviews(listed = byProject, branchList = listOf("feat/a", "main"))
        val model = model(reviews)

        model.refresh()
        runCurrent()

        assertEquals(ListState.Listed(byProject), model.state.value.groups)
        assertEquals(bento, model.state.value.project, "the project a new review goes to")
        assertEquals(listOf("feat/a", "main"), model.state.value.branches)
    }

    @Test
    fun theListsSumsAreTheDaemonsNotCountedHere() = runTest(dispatcher) {
        val sums = ReviewSummary(done = 4, total = 9, live = 2)
        val reviews = FakeReviews(listed = byProject).apply { summary = sums }
        val model = model(reviews)

        model.refresh()
        runCurrent()

        assertEquals(sums, model.state.value.summary)
    }

    @Test
    fun theAgentsOfferedAreTheDaemonsAndNoneWhileTheyCannotBeHad() = runTest(dispatcher) {
        val offered = listOf(ReviewAgent("opencode", "OpenCode"))
        val reviews = FakeReviews(listed = byProject).apply { agentList = offered }
        val model = model(reviews)
        assertEquals(emptyList(), model.state.value.agents, "none before the daemon says")

        model.refresh()
        runCurrent()

        assertEquals(offered, model.state.value.agents)
    }

    @Test
    fun pickingAProjectIsWhereTheNextReviewGoesNotAnotherList() = runTest(dispatcher) {
        val reviews = FakeReviews(listed = byProject)
        val model = model(reviews)
        model.refresh()
        runCurrent()
        val asked = reviews.askedGroups

        model.pick(deitu)
        runCurrent()

        assertEquals(deitu, model.state.value.project)
        assertEquals(asked, reviews.askedGroups, "the list already has every project")
        assertEquals(ListState.Listed(byProject), model.state.value.groups)
    }

    @Test
    fun whileShownTheListIsReadAgainEveryTwoSecondsAndNotAfter() = runTest(dispatcher) {
        val reviews = FakeReviews(listed = byProject)
        val model = model(reviews)
        model.refresh()
        runCurrent()

        val watching = model.watch()
        advanceTimeBy(4_100)
        assertEquals(3, reviews.askedGroups, "the first reading and two more")

        watching.cancel()
        advanceTimeBy(10_000)
        assertEquals(3, reviews.askedGroups, "hidden, it is not asked again")
    }

    @Test
    fun aNewReviewIsAskedOfTheDaemonAndOpened() = runTest(dispatcher) {
        val reviews = FakeReviews().apply { answer = ReviewStarted(runId = "9", fresh = false) }
        val model = model(reviews)
        model.refresh()
        runCurrent()
        val opened = mutableListOf<ReviewDestination>()

        model.start(branch = "feat/a", agents = "codex") { opened += it }
        runCurrent()

        assertEquals(listOf(Triple<String, String?, String>("/u/bento", "feat/a", "codex")), reviews.started)
        assertEquals(listOf<ReviewDestination>(ReviewDestination.Report("9")), opened, "the one already running, when it was")
    }

    @Test
    fun aNewReviewInTerminalsOpensItsTerminal() = runTest(dispatcher) {
        val reviews = FakeReviews().apply { answer = ReviewStarted(runId = "9", fresh = true, task = "/u/bento-a", terminals = listOf("pty-review-9-0")) }
        val model = model(reviews)
        model.refresh()
        runCurrent()
        val opened = mutableListOf<ReviewDestination>()

        model.start(branch = "feat/a", agents = "claude") { opened += it }
        runCurrent()

        assertEquals(listOf<ReviewDestination>(ReviewDestination.Terminal("pty-review-9-0")), opened)
    }

    @Test
    fun aReviewThatCouldNotStartSaysWhyAndOpensNothing() = runTest(dispatcher) {
        val reviews = FakeReviews().apply { answer = ReviewStarted(runId = "9", fresh = true, error = "la rama feat/x no existe") }
        val model = model(reviews)
        model.refresh()
        runCurrent()
        val opened = mutableListOf<ReviewDestination>()

        model.start(branch = "feat/x", agents = "claude") { opened += it }
        runCurrent()

        assertEquals(emptyList(), opened)
        assertEquals("la rama feat/x no existe", model.state.value.refused)
    }

    @Test
    fun stoppingRelaunchingAndRemovingAreTheDaemonsAndTheListIsReadAfter() = runTest(dispatcher) {
        val reviews = FakeReviews(listed = byProject)
        val model = model(reviews)
        model.refresh()
        runCurrent()
        val before = reviews.askedGroups

        model.cancel(running)
        model.relaunch(failed) {}
        model.dismiss(failed)
        runCurrent()

        assertEquals(listOf("2"), reviews.cancelled)
        assertEquals(listOf("1"), reviews.relaunched)
        assertEquals(listOf("1"), reviews.dismissed)
        assertEquals(before + 3, reviews.askedGroups)
    }

    @Test
    fun aListThatCannotBeHadSaysWhy() = runTest(dispatcher) {
        val reviews = FakeReviews().apply { failure = DaemonError.Failed(500) }
        val model = model(reviews)

        model.refresh()
        runCurrent()

        assertEquals(ListState.Failed(Problem.Failed), model.state.value.groups)
    }

    @Test
    fun withNoProjectThereIsNowhereToLaunchOne() = runTest(dispatcher) {
        val model = model(FakeReviews(), projects = emptyList())

        model.refresh()
        runCurrent()

        assertEquals(null, model.state.value.project)
        assertEquals(ListState.Listed(emptyList()), model.state.value.groups)
    }
}
