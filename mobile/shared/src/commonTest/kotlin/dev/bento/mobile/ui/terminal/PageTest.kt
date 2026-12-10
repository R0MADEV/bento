package dev.bento.mobile.ui.terminal

import dev.bento.mobile.domain.TerminalSize
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.serialization.json.Json

class PageTest {
    @Test
    fun whatThePageSaysIsRead() {
        assertEquals(PageMessage.Ready, PageMessage.read("""{"kind":"ready"}"""))
        assertEquals(PageMessage.Typed("ls\r"), PageMessage.read("""{"kind":"typed","text":"ls\r"}"""))
        assertEquals(PageMessage.Fitted(TerminalSize(rows = 30, cols = 90)), PageMessage.read("""{"kind":"fitted","rows":30,"cols":90}"""))
    }

    @Test
    fun aPinchEndsWithTheLetterSizeItLeft() {
        assertEquals(PageMessage.Zoomed(9), PageMessage.read("""{"kind":"zoomed","fontSize":9}"""))
    }

    @Test
    fun thePageStartsAtTheKeptLetterSizeSoItIsMeasuredOnce() {
        val page = "<script>var FONT_SIZE = 11; var other = 11;</script>"

        assertEquals("<script>var FONT_SIZE = 14; var other = 11;</script>", Page.atFontSize(page, 14))
    }

    @Test
    fun anythingElseFromThePageIsIgnored() {
        assertNull(PageMessage.read("""{"kind":"other"}"""))
        assertNull(PageMessage.read("""{"kind":"fitted","rows":"x"}"""))
        assertNull(PageMessage.read("nonsense"))
    }

    @Test
    fun theTerminalsOutputReachesThePageAsAStringNeverAsCode() {
        val hostile = "\");alert(1);(\"\n\u2028</script>"

        val script = Page.script(Painting.Write(hostile))

        val argument = script.removePrefix("bento.write(").removeSuffix(");")
        assertEquals(hostile, Json.decodeFromString<String>(argument), "one string literal holding exactly the output")
        assertEquals("bento.reset();", Page.script(Painting.Reset))
        assertEquals("bento.drawAt(40,120);", Page.drawAt(TerminalSize(rows = 40, cols = 120)))
    }

    @Test
    fun ctrlTurnsALetterIntoItsControlCode() {
        assertEquals("\u0003", Keys.withCtrl("c"))
        assertEquals("\u0003", Keys.withCtrl("C"))
        assertEquals("\u001b", Keys.withCtrl("["))
        assertEquals("ab", Keys.withCtrl("ab"), "only a single key is combined")
        assertEquals("1", Keys.withCtrl("1"))
    }
}
