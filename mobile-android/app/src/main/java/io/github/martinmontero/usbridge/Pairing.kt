package io.github.martinmontero.usbridge

import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

/** Contents of the desktop's pairing QR code. See shared-proto/PROTOCOL.md. */
data class PairingPayload(
    val name: String,
    val hosts: List<String>,
    val port: Int,
    val fp: String,
    val code: String,
) {
    class ParseError(message: String) : Exception(message)

    companion object {
        fun parse(text: String): PairingPayload {
            val o = try {
                JSONObject(text)
            } catch (e: Exception) {
                throw ParseError("not JSON")
            }
            val v = o.optInt("v", -1)
            if (v != 1) throw ParseError("unsupported version $v")
            val fp = o.optString("fp")
            if (!Fingerprint.isValid(fp)) throw ParseError("bad fingerprint")
            val hostsJson = o.optJSONArray("hosts") ?: JSONArray()
            val hosts = (0 until hostsJson.length()).map { hostsJson.getString(it) }
            if (hosts.isEmpty()) throw ParseError("no hosts")
            val port = o.optInt("port", -1)
            if (port !in 1..65535) throw ParseError("bad port")
            return PairingPayload(o.optString("name"), hosts, port, fp, o.optString("code"))
        }
    }
}

/** What the phone remembers about a paired desktop (stored encrypted, see PairingStore). */
data class PairedDesktop(
    val name: String,
    val fingerprint: String,
    val hosts: List<String>,
    val port: Int,
    val deviceId: String,
    val token: String,
) {
    fun toJson(): String = JSONObject()
        .put("name", name).put("fingerprint", fingerprint).put("hosts", JSONArray(hosts))
        .put("port", port).put("deviceId", deviceId).put("token", token).toString()

    companion object {
        fun fromJson(text: String): PairedDesktop {
            val o = JSONObject(text)
            val h = o.getJSONArray("hosts")
            return PairedDesktop(
                o.getString("name"), o.getString("fingerprint"), (0 until h.length()).map { h.getString(it) },
                o.getInt("port"), o.getString("deviceId"), o.getString("token"),
            )
        }
    }
}

object Fingerprint {
    /** SHA-256 of the certificate's DER bytes, 64 lowercase hex characters. */
    fun sha256Hex(der: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(der).joinToString("") { "%02x".format(it) }

    fun isValid(fp: String): Boolean = fp.length == 64 && fp.all { it in '0'..'9' || it in 'a'..'f' }
}
