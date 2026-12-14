package io.github.martinmontero.usbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingTest {
    private val fp = "ab".repeat(32)

    @Test
    fun parsesDesktopQr() {
        val p = PairingPayload.parse(
            """{"v":1,"name":"Desk","hosts":["192.168.1.5","10.0.0.2"],"port":47615,"fp":"$fp","code":"123456"}""",
        )
        assertEquals("Desk", p.name)
        assertEquals(listOf("192.168.1.5", "10.0.0.2"), p.hosts)
        assertEquals(47615, p.port)
        assertEquals("123456", p.code)
    }

    @Test
    fun rejectsBadPayloads() {
        val bad = listOf(
            "hello",
            """{"v":2,"name":"x","hosts":["h"],"port":1,"fp":"$fp","code":"1"}""",
            """{"v":1,"name":"x","hosts":["h"],"port":1,"fp":"ABC","code":"1"}""",
            """{"v":1,"name":"x","hosts":[],"port":1,"fp":"$fp","code":"1"}""",
            """{"v":1,"name":"x","hosts":["h"],"port":70000,"fp":"$fp","code":"1"}""",
        )
        for (b in bad) assertThrows(b, PairingPayload.ParseError::class.java) { PairingPayload.parse(b) }
    }

    @Test
    fun pairedDesktopRoundTrips() {
        val d = PairedDesktop("Desk", fp, listOf("a", "b"), 9, "dev", "tok")
        assertEquals(d, PairedDesktop.fromJson(d.toJson()))
    }

    @Test
    fun fingerprintIsLowercaseHexSha256() {
        val f = Fingerprint.sha256Hex("abc".toByteArray())
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", f)
        assertTrue(Fingerprint.isValid(f))
    }

    @Test
    fun multipartHasEveryPart() {
        val (type, body) = BridgeClient.multipart(
            listOf(BridgeClient.Part("cutout", "image/png", byteArrayOf(1, 2)), BridgeClient.Part("point", "text/plain", "3,4".toByteArray())),
        )
        val boundary = type.substringAfter("boundary=")
        val text = String(body, Charsets.ISO_8859_1)
        assertTrue(text.contains("name=\"cutout\""))
        assertTrue(text.contains("\r\n\r\n3,4\r\n"))
        assertTrue(text.endsWith("--$boundary--\r\n"))
    }
}

class CutoutBoundsTest {
    @Test
    fun findsBoxOfConfidentCells() {
        val w = 5
        val h = 4
        val c = FloatArray(w * h)
        c[1 * w + 2] = 0.9f
        c[2 * w + 3] = 0.6f
        c[3 * w + 0] = 0.4f // below threshold
        assertEquals(listOf(2, 1, 3, 2), MaskBounds.of(c, w, h)!!.toList())
    }

    @Test
    fun emptyMaskHasNoBox() {
        assertEquals(null, MaskBounds.of(FloatArray(6) { 0.2f }, 3, 2))
    }
}
