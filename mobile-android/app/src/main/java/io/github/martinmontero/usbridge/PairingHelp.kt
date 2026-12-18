package io.github.martinmontero.usbridge

import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException

/** Plain-English advice for a pairing attempt where no address of the computer answered. */
object PairingHelp {
    fun message(desktop: String, error: Exception?): String = when (error) {
        // Nothing came back at all: the packets are being dropped on the way.
        is SocketTimeoutException, is NoRouteToHostException ->
            "The phone could not reach $desktop. Either Windows Firewall is blocking the desktop app " +
                "(the desktop window shows a button to fix that), or this Wi-Fi stops devices talking to each " +
                "other, as hotel, hostel, café and guest networks usually do. If so, turn on this phone's " +
                "hotspot, connect the computer to it, and press New code on the computer."
        // The computer answered "nothing here": the address is right but the app is not listening.
        is ConnectException ->
            "$desktop refused the connection. Check the desktop app is still open, then press New code on it."
        else ->
            "Could not pair: ${error?.message ?: "no address answered"}. " +
                "Check the phone is on the same Wi-Fi as the computer, then press New code on it."
    }
}
