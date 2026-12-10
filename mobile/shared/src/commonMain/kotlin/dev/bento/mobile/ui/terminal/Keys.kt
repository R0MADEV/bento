package dev.bento.mobile.ui.terminal

/** The keys a phone keyboard lacks, as the terminal reads them. */
object Keys {
    const val ESC = "\u001b"
    const val TAB = "\t"
    const val UP = "\u001b[A"
    const val DOWN = "\u001b[B"
    const val RIGHT = "\u001b[C"
    const val LEFT = "\u001b[D"

    /** [text] typed with Ctrl held: a single letter (or `@[\\]^_`) becomes its control code. */
    fun withCtrl(text: String): String {
        val key = text.singleOrNull()?.uppercaseChar() ?: return text
        val hasControlCode = key in '@'..'_'
        if (!hasControlCode) return text
        return (key.code - '@'.code).toChar().toString()
    }
}
