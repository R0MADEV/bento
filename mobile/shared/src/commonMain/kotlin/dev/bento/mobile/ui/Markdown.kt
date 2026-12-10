package dev.bento.mobile.ui

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle

private val BOLD = SpanStyle(fontWeight = FontWeight.Bold)
private val ITALIC = SpanStyle(fontStyle = FontStyle.Italic)
private val CODE = SpanStyle(fontFamily = FontFamily.Monospace)
private val LINK_STYLE = TextLinkStyles(SpanStyle(textDecoration = TextDecoration.Underline))

private val HEADING = Regex("^#{1,6} (.*)$")
private val ITEM = Regex("^(\\s*)([-*]|\\d+\\.) (.*)$")
private val LINK = Regex("\\[([^\\]]+)]\\(([^)\\s]+)\\)")
private val BARE_LINK = Regex("<(https?://[^>\\s]+)>")

/** The markdown the core makes of Jira's text (`bento_jira::wiki::to_markdown`), as styled
 *  text: headings, lists, code blocks, bold, italics, inline code and links. Only what the
 *  core writes; anything else is shown as it is. */
fun markdown(md: String): AnnotatedString {
    val lines = mutableListOf<AnnotatedString>()
    var inCode = false
    for (line in md.lines()) {
        val isFence = line.trimStart().startsWith("```")
        if (isFence) {
            inCode = !inCode
            continue
        }
        lines += if (inCode) AnnotatedString(line, CODE) else block(line)
    }
    return buildAnnotatedString {
        lines.forEachIndexed { index, line ->
            if (index > 0) append('\n')
            append(line)
        }
    }
}

private fun block(line: String): AnnotatedString {
    val heading = HEADING.matchEntire(line)
    if (heading != null) return styled(BOLD, inline(heading.groupValues[1]))
    val item = ITEM.matchEntire(line) ?: return inline(line)
    val (indent, marker, rest) = item.destructured
    val isNumbered = marker.endsWith(".")
    val bullet = if (isNumbered) marker else "•"
    return buildAnnotatedString {
        append(indent)
        append(bullet)
        append(' ')
        append(inline(rest))
    }
}

private fun inline(text: String): AnnotatedString = buildAnnotatedString {
    var at = 0
    while (at < text.length) {
        val span = spanAt(text, at)
        if (span == null) {
            append(text[at])
            at++
            continue
        }
        append(span.first)
        at = span.second
    }
}

/** The markup starting at [at], painted, and where the text goes on after it; none when
 *  what is there is plain text. */
private fun spanAt(text: String, at: Int): Pair<AnnotatedString, Int>? = when {
    text.startsWith("`", at) -> enclosed(text, at, "`") { AnnotatedString(it, CODE) }
    text.startsWith("**", at) -> enclosed(text, at, "**") { styled(BOLD, inline(it)) }
    text.startsWith("*", at) -> enclosed(text, at, "*") { styled(ITALIC, inline(it)) }
    text.startsWith("[", at) -> linkAt(text, at, LINK) { found -> found.groupValues[1] to found.groupValues[2] }
    text.startsWith("<", at) -> linkAt(text, at, BARE_LINK) { found -> found.groupValues[1] to found.groupValues[1] }
    else -> null
}

/** Text between two [mark]s, hugging them (`*muy*`, not `2 * 3`). */
private fun enclosed(text: String, at: Int, mark: String, paint: (String) -> AnnotatedString): Pair<AnnotatedString, Int>? {
    val start = at + mark.length
    val end = text.indexOf(mark, start)
    if (end <= start) return null
    val inner = text.substring(start, end)
    val isHugged = !inner.first().isWhitespace() && !inner.last().isWhitespace()
    if (!isHugged) return null
    return paint(inner) to end + mark.length
}

private fun linkAt(text: String, at: Int, pattern: Regex, parts: (MatchResult) -> Pair<String, String>): Pair<AnnotatedString, Int>? {
    val found = pattern.find(text, at)?.takeIf { it.range.first == at } ?: return null
    val (label, url) = parts(found)
    val linked = buildAnnotatedString { withLink(LinkAnnotation.Url(url, LINK_STYLE)) { append(label) } }
    return linked to found.range.last + 1
}

private fun styled(style: SpanStyle, inner: AnnotatedString): AnnotatedString = buildAnnotatedString { withStyle(style) { append(inner) } }
