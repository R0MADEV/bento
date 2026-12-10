package dev.bento.mobile.ui

import dev.bento.mobile.domain.DaemonError
import kotlin.test.Test
import kotlin.test.assertEquals

class ProblemTest {
    @Test
    fun whatWentWrongIsToldApart() {
        assertEquals(Problem.WrongToken, problemOf(DaemonError.Unauthorized()))
        assertEquals(Problem.Unreachable, problemOf(DaemonError.Unreachable(IllegalStateException())))
        assertEquals(Problem.Failed, problemOf(DaemonError.Failed(500)))
    }

    @Test
    fun aServiceBehindTheMacThatFailedIsNotTheMacsFault() {
        // The daemon answers 502 when Jira (or another service it asks) refused or did not answer.
        assertEquals(Problem.ServiceFailed, problemOf(DaemonError.Failed(502)))
    }
}
