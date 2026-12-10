package dev.bento.mobile.ui.tasks

import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.ui.ListState
import dev.bento.mobile.ui.Problem
import kotlin.test.Test
import kotlin.test.assertEquals

/** A task's terminals and, under them, the sessions its agents left to resume: one list. */
class TaskTerminalsTest {
    private val zsh = Terminal(id = "pty-1", title = "zsh", cwd = "/u/bento")
    private val claude = AgentSession(agent = "claude", id = "s-1", updatedAt = 5)

    @Test
    fun theOpenTerminalsComeFirstThenTheSessionsToResume() {
        val rows = taskRows(ListState.Listed(listOf(zsh)), ListState.Listed(listOf(claude)))

        assertEquals(ListState.Listed(listOf(TaskLine.Open(zsh), TaskLine.ToResume, TaskLine.Saved(claude))), rows)
    }

    @Test
    fun withNoSessionsThereIsNoResumeHeading() {
        assertEquals(ListState.Listed(listOf<TaskLine>(TaskLine.Open(zsh))), taskRows(ListState.Listed(listOf(zsh)), ListState.Listed(emptyList())))
    }

    /** Sessions are extra: not having them must not hide the terminals. */
    @Test
    fun sessionsThatCouldNotBeReadLeaveTheTerminals() {
        val rows = taskRows(ListState.Listed(listOf(zsh)), ListState.Failed(Problem.Unreachable))

        assertEquals(ListState.Listed(listOf<TaskLine>(TaskLine.Open(zsh))), rows)
    }

    @Test
    fun theTerminalsStateWinsWhileTheyAreNotThere() {
        assertEquals(ListState.Loading, taskRows(ListState.Loading, ListState.Listed(listOf(claude))))
        assertEquals(ListState.Failed(Problem.Unreachable), taskRows(ListState.Failed(Problem.Unreachable), ListState.Loading))
    }

    @Test
    fun howLongAgoReadsInTheBiggestWholeUnit() {
        val minute = 60_000L
        assertEquals(Ago.Minutes(5), agoOf(updatedAt = 0, now = 5 * minute))
        assertEquals(Ago.Hours(2), agoOf(updatedAt = 0, now = 125 * minute))
        assertEquals(Ago.Days(3), agoOf(updatedAt = 0, now = 3 * 24 * 60 * minute))
        assertEquals(Ago.Minutes(0), agoOf(updatedAt = 10, now = 0), "a clock behind is now")
    }
}
