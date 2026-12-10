package dev.bento.mobile.domain

import kotlin.test.Test
import kotlin.test.assertEquals

class SocketMessageTest {
    @Test
    fun theDaemonsControlMessagesAreRecognised() {
        assertEquals(FromDaemon.Size(TerminalSize(rows = 40, cols = 120)), FromDaemon.read("""{"type":"size","rows":40,"cols":120}"""))
        assertEquals(FromDaemon.Title("vim notes.md"), FromDaemon.read("""{"type":"title","value":"vim notes.md"}"""))
        assertEquals(FromDaemon.Exit, FromDaemon.read("""{"type":"exit"}"""))
    }

    @Test
    fun anythingElseIsTheTerminalsOutput() {
        assertEquals(FromDaemon.Output("ls -la\r\n"), FromDaemon.read("ls -la\r\n"))
        assertEquals(FromDaemon.Output("""{"type":"other"}"""), FromDaemon.read("""{"type":"other"}"""))
        assertEquals(FromDaemon.Output("{"), FromDaemon.read("{"))
    }

    @Test
    fun aResizeIsSentAsTheDaemonReadsIt() {
        assertEquals("""{"type":"resize","rows":30,"cols":90}""", ToDaemon.resize(TerminalSize(rows = 30, cols = 90)))
    }
}
