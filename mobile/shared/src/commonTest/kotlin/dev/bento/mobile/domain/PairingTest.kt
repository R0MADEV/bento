package dev.bento.mobile.domain

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class PairingTest {
    @Test
    fun theRemoteControlLinkGivesTheDaemonAndItsToken() {
        val pairing = Pairing.parse("  http://100.64.0.7:7878/?token=a1b2c3  ")

        assertEquals(Pairing(baseUrl = "http://100.64.0.7:7878", token = "a1b2c3"), pairing)
    }

    @Test
    fun aLinkWithoutTokenOrNotHttpIsNoPairing() {
        assertNull(Pairing.parse("http://100.64.0.7:7878/"))
        assertNull(Pairing.parse("http://100.64.0.7:7878/?token="))
        assertNull(Pairing.parse("ftp://100.64.0.7:7878/?token=a1"))
        assertNull(Pairing.parse("not a link"))
        assertNull(Pairing.parse(""))
    }

    @Test
    fun aTerminalsSocketHangsFromTheSameDaemon() {
        val plain = Pairing(baseUrl = "http://100.64.0.7:7878", token = "a1")
        val secure = Pairing(baseUrl = "https://mac.tailnet.ts.net", token = "a1")

        assertEquals("ws://100.64.0.7:7878/ws/pty-1?token=a1", plain.socketUrl("pty-1"))
        assertEquals("wss://mac.tailnet.ts.net/ws/pty-1?token=a1", secure.socketUrl("pty-1"))
    }

    @Test
    fun anIdIsEscapedSoItStaysOnePathSegment() {
        val pairing = Pairing(baseUrl = "http://h:1", token = "a1")

        assertEquals("ws://h:1/ws/a%2Fb%3Fc?token=a1", pairing.socketUrl("a/b?c"))
    }

    @Test
    fun aPairingIsKeptAndReadBackWhole() {
        val pairing = Pairing(baseUrl = "http://100.64.0.7:7878", token = "a1\nb2")

        assertEquals(pairing, Pairing.decode(pairing.encode()))
        assertNull(Pairing.decode("garbage"))
    }
}
