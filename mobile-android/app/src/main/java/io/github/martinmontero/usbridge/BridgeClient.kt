package io.github.martinmontero.usbridge

import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.UUID
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/**
 * Talks to one desktop over HTTPS, trusting only the certificate whose SHA-256
 * fingerprint was in the pairing QR code. Blocking calls; run off the main thread.
 */
class BridgeClient(private val fingerprint: String) {

    class HttpError(val status: Int, message: String) : Exception(message)

    data class DropResult(
        val result: String,
        val desktopMs: Int,
        val width: Int,
        val height: Int,
        val located: Boolean,
    ) {
        /** The desktop couldn't find its screen in the frame, put up markers, and wants a fresh frame. */
        val needsMarkers: Boolean get() = result == "need_markers"
    }

    private val trustManager = object : X509TrustManager {
        override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) =
            throw CertificateException("not a server")

        override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
            val leaf = chain?.firstOrNull() ?: throw CertificateException("no certificate")
            if (Fingerprint.sha256Hex(leaf.encoded) != fingerprint) {
                throw CertificateException("certificate does not match the pairing")
            }
        }

        override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    }

    private val sslContext: SSLContext = SSLContext.getInstance("TLS").apply {
        init(null, arrayOf(trustManager), SecureRandom())
    }

    private fun open(host: String, port: Int, path: String, timeoutMs: Int): HttpsURLConnection {
        val h = if (host.contains(':')) "[$host]" else host
        val conn = URL("https://$h:$port$path").openConnection() as HttpsURLConnection
        conn.sslSocketFactory = sslContext.socketFactory
        // The pin above is the identity check; the certificate is not issued for an IP name.
        conn.hostnameVerifier = javax.net.ssl.HostnameVerifier { _, _ -> true }
        conn.connectTimeout = timeoutMs
        conn.readTimeout = 10_000
        return conn
    }

    private fun call(conn: HttpURLConnection, body: ByteArray?, contentType: String?): JSONObject {
        try {
            if (body != null) {
                conn.requestMethod = "POST"
                conn.doOutput = true
                contentType?.let { conn.setRequestProperty("Content-Type", it) }
                conn.setFixedLengthStreamingMode(body.size)
                conn.outputStream.use { it.write(body) }
            }
            val status = conn.responseCode
            val stream = if (status in 200..299) conn.inputStream else conn.errorStream
            val text = stream?.use { it.readBytes().toString(Charsets.UTF_8) } ?: ""
            if (status != 200) {
                val msg = runCatching { JSONObject(text).optString("error") }.getOrDefault("")
                throw HttpError(status, if (status == 401) "The computer no longer knows this phone. Pair again." else "The computer refused the request ($status): $msg")
            }
            return if (text.isBlank()) JSONObject() else JSONObject(text)
        } finally {
            conn.disconnect()
        }
    }

    fun info(host: String, port: Int, timeoutMs: Int = 1500): String =
        call(open(host, port, "/v1/info", timeoutMs), null, null).optString("name")

    fun pair(host: String, port: Int, code: String, deviceName: String): Pair<String, String> {
        val body = JSONObject().put("code", code).put("device_name", deviceName).toString().toByteArray()
        val o = call(open(host, port, "/v1/pair", 3000), body, "application/json")
        return o.getString("device_id") to o.getString("token")
    }

    fun aimStart(host: String, port: Int, token: String): Boolean {
        val conn = open(host, port, "/v1/aim/start", 3000)
        conn.setRequestProperty("Authorization", "Bearer $token")
        return call(conn, ByteArray(0), null).optBoolean("markers")
    }

    fun aimCancel(host: String, port: Int, token: String) {
        runCatching {
            val conn = open(host, port, "/v1/aim/cancel", 2000)
            conn.setRequestProperty("Authorization", "Bearer $token")
            call(conn, ByteArray(0), null)
        }
    }

    /** Sends the cutout; with [frame] the desktop pastes where [point] lands on screen. */
    fun drop(
        host: String, port: Int, token: String, png: ByteArray,
        frame: ByteArray? = null, point: Pair<Int, Int>? = null, captureMs: Int? = null,
    ): DropResult {
        val conn = open(host, port, "/v1/drop", 3000)
        conn.setRequestProperty("Authorization", "Bearer $token")
        captureMs?.let { conn.setRequestProperty("X-USB-Capture-Ms", it.toString()) }
        val o = if (frame == null) {
            call(conn, png, "image/png")
        } else {
            val parts = mutableListOf(
                Part("cutout", "image/png", png),
                Part("frame", "image/jpeg", frame),
            )
            point?.let { parts += Part("point", "text/plain", "${it.first},${it.second}".toByteArray()) }
            val (type, body) = multipart(parts)
            call(conn, body, type)
        }
        return DropResult(
            o.optString("result"), o.optInt("desktop_ms"), o.optInt("width"), o.optInt("height"),
            o.has("located") && !o.isNull("located"),
        )
    }

    data class Part(val name: String, val type: String, val data: ByteArray)

    companion object {
        fun multipart(parts: List<Part>): Pair<String, ByteArray> {
            val boundary = "usb-${UUID.randomUUID()}"
            val out = ByteArrayOutputStream()
            for (p in parts) {
                out.write("--$boundary\r\nContent-Disposition: form-data; name=\"${p.name}\"\r\nContent-Type: ${p.type}\r\n\r\n".toByteArray())
                out.write(p.data)
                out.write("\r\n".toByteArray())
            }
            out.write("--$boundary--\r\n".toByteArray())
            return "multipart/form-data; boundary=$boundary" to out.toByteArray()
        }
    }
}
