package dev.bento.mobile.ui

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** The markdown the core makes of Jira's text (`bento_jira::wiki::to_markdown`), painted. */
class MarkdownTest {
    private fun AnnotatedString.styled(part: String) = spanStyles.filter { text.substring(it.start, it.end) == part }.map { it.item }

    @Test
    fun headingsLoseTheirMarksAndAreBold() {
        val painted = markdown("# Plan\nbody")

        assertEquals("Plan\nbody", painted.text)
        assertTrue(painted.styled("Plan").any { it.fontWeight == FontWeight.Bold })
    }

    @Test
    fun boldItalicsAndCodeAreDrawnWithoutTheirMarks() {
        val painted = markdown("**Retener:** es *muy* claro en `Sip.ts:488`")

        assertEquals("Retener: es muy claro en Sip.ts:488", painted.text)
        assertTrue(painted.styled("Retener:").any { it.fontWeight == FontWeight.Bold })
        assertTrue(painted.styled("muy").any { it.fontStyle == FontStyle.Italic })
        assertTrue(painted.styled("Sip.ts:488").any { it.fontFamily == FontFamily.Monospace })
    }

    @Test
    fun listsGetBulletsAndKeepTheirDepth() {
        assertEquals("• one\n  • nested\n1. first", markdown("- one\n  - nested\n1. first").text)
    }

    @Test
    fun codeBlocksKeepTheirTextAsItIs() {
        val painted = markdown("```rust\nlet *x* = 1;\n```\nafter")

        assertEquals("let *x* = 1;\nafter", painted.text)
        assertTrue(painted.styled("let *x* = 1;").any { it.fontFamily == FontFamily.Monospace })
    }

    @Test
    fun linksShowTheirLabelAndOpenTheirAddress() {
        val painted = markdown("Plan: [pasos](https://x/wiki) y <https://y>")

        assertEquals("Plan: pasos y https://y", painted.text)
        val links = painted.getLinkAnnotations(0, painted.length).map { (it.item as LinkAnnotation.Url).url }
        assertEquals(listOf("https://x/wiki", "https://y"), links)
    }

    @Test
    fun marksThatCloseNothingStayAsTheyAre() {
        assertEquals("a*b and 2 * 3 and [x]", markdown("a*b and 2 * 3 and [x]").text)
    }
}
