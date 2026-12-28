package dev.bento.mobile.domain

import kotlin.test.Test
import kotlin.test.assertEquals

class ReviewTest {
    private fun run(state: String, stage: ReviewStage? = null, synthesis: Boolean = false) =
        ReviewRun(id = "1", cwd = "/r", base = "main", branch = "feat/a", agents = "claude", state = state, stage = stage, synthesis = synthesis, startedAt = 1)

    @Test
    fun eachFrameOfTheStreamIsReadByItsKind() {
        assertEquals(ReviewFrame.Run("17"), reviewFrameOf("""{"kind":"run","value":"17"}"""))
        assertEquals(ReviewFrame.Batch(2, 3, "codex", "Seguridad"), reviewFrameOf("""{"kind":"batch","value":{"index":2,"total":3,"agent":"codex","label":"Seguridad"}}"""))
        assertEquals(ReviewFrame.Synthesis, reviewFrameOf("""{"kind":"synthesis"}"""))
        assertEquals(ReviewFrame.Text("## Informe\nuno"), reviewFrameOf("""{"kind":"text","value":"## Informe\nuno"}"""))
        assertEquals(ReviewFrame.Document("# Todo"), reviewFrameOf("""{"kind":"document","value":"# Todo"}"""))
        assertEquals(ReviewFrame.Error("sin cuota"), reviewFrameOf("""{"kind":"error","value":"sin cuota"}"""))
        assertEquals(ReviewFrame.Done, reviewFrameOf("""{"kind":"done"}"""))
    }

    @Test
    fun aFrameItDoesNotKnowIsSkippedNotAFailure() {
        assertEquals(null, reviewFrameOf("""{"kind":"later","value":1}"""))
        assertEquals(null, reviewFrameOf("no es json"))
    }

    @Test
    fun aRunSaysWhatItIsDoingAsTheCoreTellsIt() {
        assertEquals(ReviewProgress.Queued, run("queued").progress)
        assertEquals(ReviewProgress.Starting, run("running").progress)
        assertEquals(ReviewProgress.Stage(2, 3, "codex"), run("running", ReviewStage(2, 3, "codex")).progress)
        assertEquals(ReviewProgress.Verifying, run("running", ReviewStage(3, 3, "codex"), synthesis = true).progress)
        assertEquals(ReviewProgress.Done, run("done").progress)
        assertEquals(ReviewProgress.Failed, run("failed").progress)
        assertEquals(ReviewProgress.Cancelled, run("cancelled").progress)
        assertEquals(ReviewProgress.Interrupted, run("interrupted").progress)
    }

    @Test
    fun theActionsARowOffersAreTheDaemonsInItsOrderAndOnesItDoesNotKnowAreSkipped() {
        val row = run("failed").copy(actions = listOf("relaunch", "later", "dismiss"))
        assertEquals(listOf(ReviewAction.Relaunch, ReviewAction.Dismiss), row.rowActions)
        assertEquals(emptyList(), run("running").rowActions, "none said, none offered")
    }

    @Test
    fun aReviewInTerminalsOpensWhereItsAgentsAreAndOneThatFailedToStartOpensNothing() {
        val started = ReviewStarted(runId = "9", fresh = true, task = "/r-a", terminals = listOf("pty-review-9-0", "pty-review-9-1"))
        assertEquals(ReviewDestination.Terminal("pty-review-9-0"), started.destination)
        assertEquals(ReviewDestination.Report("9"), ReviewStarted(runId = "9", fresh = true).destination, "one in the background: its report")
        assertEquals(null, ReviewStarted(runId = "9", fresh = true, error = "la rama no existe").destination)
    }

    @Test
    fun aRowOpensWhereTheDaemonSaysNotWhereItsStateSuggests() {
        val atItsTerminal = run("done").copy(opens = "terminal", focusTerminal = "pty-review-1-1", terminals = listOf("pty-review-1-0", "pty-review-1-1"))
        assertEquals(ReviewDestination.Terminal("pty-review-1-1"), atItsTerminal.destination)
        val live = run("running").copy(live = true, opens = "report", terminals = listOf("pty-review-1-0"))
        assertEquals(ReviewDestination.Report("1"), live.destination)
        assertEquals(ReviewDestination.Report("1"), run("running").copy(opens = "terminal").destination, "no terminal named: its report")
    }
}
