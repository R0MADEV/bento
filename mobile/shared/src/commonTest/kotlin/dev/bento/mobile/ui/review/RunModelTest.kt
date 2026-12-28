package dev.bento.mobile.ui.review

import dev.bento.mobile.domain.ReviewFrame
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewRun
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain

@OptIn(ExperimentalCoroutinesApi::class)
class RunModelTest {
    private val dispatcher = StandardTestDispatcher()
    private val done = ReviewRun(id = "7", cwd = "/u/bento", base = "main", branch = "feat/a", agents = "claude", state = "done", startedAt = 1)

    @BeforeTest
    fun mainIsTheTestDispatcher() = Dispatchers.setMain(dispatcher)

    @AfterTest
    fun mainIsLeftAlone() = Dispatchers.resetMain()

    @Test
    fun theReportIsOnlyTheDaemonsDocumentNeverTheTextPiecedTogether() = runTest(dispatcher) {
        val reviews = FakeReviews(listed = listOf(ReviewGroup("/u/bento", "bento", listOf(done))))
        val model = RunModel(reviews, id = "7")

        model.follow()
        reviews.frames.send(ReviewFrame.Run("7"))
        reviews.frames.send(ReviewFrame.Batch(1, 2, "claude", "Lógica"))
        reviews.frames.send(ReviewFrame.Text("uno "))
        reviews.frames.send(ReviewFrame.Text("dos"))
        runCurrent()
        assertEquals("", model.state.value.text, "no document yet: no report")
        assertEquals(ReviewFrame.Batch(1, 2, "claude", "Lógica"), model.state.value.stage)

        reviews.frames.send(ReviewFrame.Synthesis)
        reviews.frames.send(ReviewFrame.Document("# Informe"))
        reviews.frames.send(ReviewFrame.Done)
        runCurrent()
        assertEquals("# Informe", model.state.value.text)
        assertTrue(model.state.value.synthesis)
        assertTrue(model.state.value.ended)
        assertEquals(done, model.state.value.run, "how it ended, as the daemon lists it")
        assertEquals(listOf("7"), reviews.followed)
    }

    @Test
    fun whatWentWrongIsKeptApartFromTheReport() = runTest(dispatcher) {
        val reviews = FakeReviews()
        val model = RunModel(reviews, id = "7")

        model.follow()
        reviews.frames.send(ReviewFrame.Error("sin cuota"))
        runCurrent()

        assertEquals(listOf("sin cuota"), model.state.value.errors)
        assertEquals("", model.state.value.text)
    }

    @Test
    fun followingAgainHearsItFromTheStartWithoutDoublingIt() = runTest(dispatcher) {
        val reviews = FakeReviews()
        val model = RunModel(reviews, id = "7")
        model.follow()
        reviews.frames.send(ReviewFrame.Document("uno"))
        runCurrent()

        reviews.frames = Channel(Channel.UNLIMITED)
        model.follow()
        reviews.frames.send(ReviewFrame.Document("uno"))
        runCurrent()

        assertEquals("uno", model.state.value.text)
    }

    @Test
    fun stoppingIsAskedOfTheDaemonOnlyWhenTheUserStopsIt() = runTest(dispatcher) {
        val reviews = FakeReviews()
        val model = RunModel(reviews, id = "7")
        model.follow()
        runCurrent()
        assertEquals(emptyList(), reviews.cancelled, "following never stops it")

        model.cancel()
        runCurrent()

        assertEquals(listOf("7"), reviews.cancelled)
    }
}
