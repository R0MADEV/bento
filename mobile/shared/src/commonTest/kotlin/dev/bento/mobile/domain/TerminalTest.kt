package dev.bento.mobile.domain

import kotlin.test.Test
import kotlin.test.assertEquals

class TerminalTest {
    private fun terminal(cwd: String, branch: String?) =
        Terminal(id = "pty-1", title = "zsh", cwd = cwd, branch = branch, agent = null, scope = null)

    @Test
    fun aTerminalIsPlacedByItsFolderAndBranch() {
        assertEquals("bento · main", terminal("/Users/ana/code/bento", "main").place)
        assertEquals("bento", terminal("/Users/ana/code/bento/", null).place)
        assertEquals("", terminal("", null).place)
    }

    @Test
    fun reconnectingWaitsTwiceAsLongEachTimeUpToALimit() {
        assertEquals(listOf(1_000L, 2_000L, 4_000L, 8_000L, 16_000L, 16_000L), generateSequence(Backoff.FIRST, Backoff::next).take(6).toList())
    }
}
