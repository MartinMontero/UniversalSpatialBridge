package io.github.martinmontero.usbridge

import java.net.ConnectException
import java.net.SocketTimeoutException
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingHelpTest {
    @Test
    fun timeoutPointsAtFirewallAndIsolatedWifi() {
        val m = PairingHelp.message("NobleSteed", SocketTimeoutException("failed to connect after 3000ms"))
        assertTrue(m.contains("Firewall"))
        assertTrue(m.contains("hotspot"))
    }

    @Test
    fun refusedMeansTheAppIsNotListening() {
        val m = PairingHelp.message("NobleSteed", ConnectException("ECONNREFUSED"))
        assertTrue(m.contains("refused"))
    }

    @Test
    fun noErrorStillGivesAdvice() {
        assertTrue(PairingHelp.message("NobleSteed", null).contains("same Wi-Fi"))
    }
}
