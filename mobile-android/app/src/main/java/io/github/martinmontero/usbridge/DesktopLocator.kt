package io.github.martinmontero.usbridge

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import java.net.Inet4Address
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Finds the paired desktop on the local network. First tries the addresses saved
 * at pairing time; if none answers (for example the computer got a new address),
 * browses mDNS for `_usbridge._tcp` and picks the service whose TXT `fp` matches
 * the pinned certificate fingerprint. Blocking; call off the main thread.
 */
class DesktopLocator(context: Context) {
    private val nsd = context.getSystemService(Context.NSD_SERVICE) as NsdManager

    data class Endpoint(val host: String, val port: Int)

    fun find(desktop: PairedDesktop): Endpoint? {
        val client = BridgeClient(desktop.fingerprint)
        for (h in desktop.hosts) {
            if (runCatching { client.info(h, desktop.port) }.isSuccess) return Endpoint(h, desktop.port)
        }
        for (e in browse(desktop.fingerprint, 4000)) {
            if (runCatching { client.info(e.host, e.port) }.isSuccess) return e
        }
        return null
    }

    @Suppress("DEPRECATION") // resolveService is the only call that works on Android 8 to 13.
    private fun browse(fingerprint: String, timeoutMs: Long): List<Endpoint> {
        val found = LinkedBlockingQueue<NsdServiceInfo>()
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onServiceFound(info: NsdServiceInfo) { found.add(info) }
            override fun onServiceLost(info: NsdServiceInfo) {}
        }
        nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        val out = mutableListOf<Endpoint>()
        val deadline = System.currentTimeMillis() + timeoutMs
        try {
            while (out.isEmpty()) {
                val left = deadline - System.currentTimeMillis()
                if (left <= 0) break
                val info = found.poll(left, TimeUnit.MILLISECONDS) ?: break
                // One resolve at a time: older Android versions reject concurrent resolves.
                val done = CountDownLatch(1)
                var resolved: NsdServiceInfo? = null
                nsd.resolveService(info, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(i: NsdServiceInfo, errorCode: Int) = done.countDown()
                    override fun onServiceResolved(i: NsdServiceInfo) { resolved = i; done.countDown() }
                })
                done.await(2, TimeUnit.SECONDS)
                val r = resolved ?: continue
                val fp = r.attributes["fp"]?.toString(Charsets.UTF_8)
                val host = r.host ?: continue
                if (fp == fingerprint) {
                    val addr = if (host is Inet4Address) host.hostAddress else host.hostAddress?.substringBefore('%')
                    addr?.let { out += Endpoint(it, r.port) }
                }
            }
        } finally {
            runCatching { nsd.stopServiceDiscovery(listener) }
        }
        return out
    }

    private companion object {
        const val SERVICE_TYPE = "_usbridge._tcp"
    }
}
