package io.github.martinmontero.usbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.util.Base64

/**
 * Runs the Kotlin client against the real Rust desktop bridge. CI starts
 * `usb-headless` and passes its pairing QR payload in USB_E2E_QR; without it the
 * test is skipped.
 */
class LiveDesktopTest {
    @Test
    fun pairAimAndDropAgainstRustDesktop() {
        val qr = System.getenv("USB_E2E_QR")
        assumeTrue("USB_E2E_QR not set", !qr.isNullOrBlank())
        val payload = PairingPayload.parse(qr!!)
        val host = "127.0.0.1"

        // A client pinned to the wrong certificate must not get through.
        try {
            BridgeClient("0".repeat(64)).info(host, payload.port)
            fail("connected despite a wrong certificate pin")
        } catch (e: BridgeClient.HttpError) {
            fail("got an HTTP answer despite a wrong certificate pin")
        } catch (e: Exception) {
        }

        val client = BridgeClient(payload.fp)
        assertEquals(payload.name, client.info(host, payload.port))

        val (deviceId, token) = client.pair(host, payload.port, payload.code, "Kotlin test")
        assertTrue(deviceId.isNotEmpty() && token.isNotEmpty())

        // The code is single use.
        try {
            client.pair(host, payload.port, payload.code, "again")
            fail("pairing code was accepted twice")
        } catch (e: BridgeClient.HttpError) {
            assertEquals(401, e.status)
        }

        val png = Base64.getDecoder().decode(TINY_PNG)
        val r = client.drop(host, payload.port, token, png, captureMs = 12)
        assertEquals(2, r.width)
        assertEquals(2, r.height)
        assertTrue(r.result in setOf("pasted", "copied"))

        // Headless bridge has no marker overlay: markers false, paste at cursor, not located.
        assertFalse(client.aimStart(host, payload.port, token))
        val at = client.drop(host, payload.port, token, png, frame = png, point = 1 to 1)
        assertEquals(2, at.width)
        assertFalse(at.located)
        assertFalse(at.needsMarkers)
        client.aimCancel(host, payload.port, token)

        try {
            client.drop(host, payload.port, "wrong", png)
            fail("unknown token was accepted")
        } catch (e: BridgeClient.HttpError) {
            assertEquals(401, e.status)
        }
    }

    private companion object {
        /** 2x2 RGBA PNG: red, transparent, green, half-transparent blue. */
        const val TINY_PNG =
            "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFElEQVR4nGP4z8AARCDwH8T43wAALWUFfEMHH90AAAAASUVORK5CYII="
    }
}
