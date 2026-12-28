package dev.bento.mobile.ui

import dev.bento.mobile.domain.Preferences
import kotlin.test.Test
import kotlin.test.assertEquals

/** A phone has no Cmd + / −: each section has its own A− / A+, which scales only that
 *  section's text and is remembered between launches. */
class TextScalesTest {
    private class SavedPreferences(val scales: MutableMap<String, Float> = mutableMapOf()) : Preferences {
        override fun fontSize(): Int? = null

        override fun keepFontSize(fontSize: Int) = Unit

        override fun textScale(section: String): Float? = scales[section]

        override fun keepTextScale(section: String, scale: Float) {
            scales[section] = scale
        }
    }

    @Test
    fun a_step_moves_a_tenth_between_80_and_200_percent() {
        assertEquals(1.1f, TextScale.next(1f, TextStep.Up))
        assertEquals(0.9f, TextScale.next(1f, TextStep.Down))
        assertEquals(2f, TextScale.next(2f, TextStep.Up))
        assertEquals(0.8f, TextScale.next(0.8f, TextStep.Down))
        assertEquals(1f, TextScale.next(1.7f, TextStep.Reset))
    }

    @Test
    fun a_step_changes_only_its_section_and_is_remembered() {
        val preferences = SavedPreferences()
        val scales = TextScales(preferences)

        scales.step("review.runs", TextStep.Up)

        assertEquals(1.1f, scales.of("review.runs"))
        assertEquals(1f, scales.of("tasks.list"))
        assertEquals(mapOf("review.runs" to 1.1f), preferences.scales)
    }

    @Test
    fun a_section_opens_at_the_size_it_was_left_at_within_the_limits() {
        val scales = TextScales(SavedPreferences(mutableMapOf("jira.board" to 1.4f, "jira.issue" to 9f)))

        assertEquals(1.4f, scales.of("jira.board"))
        assertEquals(2f, scales.of("jira.issue"))
    }
}
