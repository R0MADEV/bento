package dev.bento.mobile.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class LatestTest {
    /** Reading a list again while the last read is on its way: the slower, older answer
     *  must not land over the newer one. */
    @Test
    fun anOlderAnswerArrivingLateDoesNotLandOverTheNewerOne() = runTest {
        val latest = Latest(this)
        val landed = mutableListOf<String>()

        latest.launch { delay(1_000); landed += "older" }
        latest.launch { delay(10); landed += "newer" }
        advanceUntilIdle()

        assertEquals(listOf("newer"), landed)
    }
}
