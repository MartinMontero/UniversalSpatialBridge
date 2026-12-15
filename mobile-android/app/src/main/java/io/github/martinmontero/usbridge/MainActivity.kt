package io.github.martinmontero.usbridge

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.os.Build
import android.os.Bundle
import android.util.Size
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * One screen: camera with a centre reticle. Unpaired, it looks for the desktop's
 * pairing QR code. Paired: Cut takes the object under the reticle; then either
 * aim at the computer screen and press Paste here (the desktop pastes where the
 * reticle points), or press Cursor (pastes at the mouse cursor).
 */
class MainActivity : ComponentActivity() {
    private val io = Executors.newSingleThreadExecutor()
    private val analysis = Executors.newSingleThreadExecutor()
    private val frameRequest = AtomicReference<((Bitmap) -> Unit)?>(null)
    @Volatile private var scanning = false

    private lateinit var store: PairingStore
    private lateinit var locator: DesktopLocator
    private val segmenter: Segmenter by lazy {
        runCatching<Segmenter> { MagicTouchSegmenter(this) }.getOrElse { SquareSegmenter() }
    }
    private var desktop: PairedDesktop? = null
    private var pendingCut: ByteArray? = null
    private var aimSession: DesktopLocator.Endpoint? = null

    private lateinit var status: TextView
    private lateinit var cutPreview: ImageView
    private lateinit var cutButton: Button
    private lateinit var pasteButton: Button
    private lateinit var cursorButton: Button
    private lateinit var discardButton: Button
    private lateinit var forgetButton: Button
    private lateinit var previewView: PreviewView

    private val askCamera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) startCamera() else setStatus("Camera access is needed to cut objects and read the pairing code.")
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        store = PairingStore(this)
        locator = DesktopLocator(this)
        setContentView(buildUi())
        desktop = store.load()
        refresh()
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            startCamera()
        } else {
            askCamera.launch(Manifest.permission.CAMERA)
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        io.shutdown()
        analysis.execute { (segmenter as? AutoCloseable)?.close() }
        analysis.shutdown()
    }

    // ---- UI ----

    private fun buildUi(): View {
        val root = FrameLayout(this)
        previewView = PreviewView(this).apply { scaleType = PreviewView.ScaleType.FILL_CENTER }
        root.addView(previewView, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        root.addView(Reticle(this), FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))

        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xAA000000.toInt())
            setPadding(dp(16), dp(12), dp(16), dp(24))
        }
        cutPreview = ImageView(this).apply { visibility = View.GONE; adjustViewBounds = true; maxHeight = dp(120) }
        panel.addView(cutPreview, LinearLayout.LayoutParams(WRAP_CONTENT, dp(120)).apply { gravity = Gravity.CENTER_HORIZONTAL })
        status = TextView(this).apply { setTextColor(Color.WHITE); textSize = 15f; setPadding(0, dp(8), 0, dp(8)) }
        panel.addView(status)
        val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        cutButton = button("Cut") { cut() }
        pasteButton = button("Paste here") { paste(atCursor = false) }
        cursorButton = button("Cursor") { paste(atCursor = true) }
        discardButton = button("Discard") { discard() }
        forgetButton = button("Forget computer") { forget() }
        for (b in listOf(cutButton, pasteButton, cursorButton, discardButton, forgetButton)) {
            row.addView(b, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }
        panel.addView(row)
        root.addView(panel, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
        return root
    }

    private fun button(text: String, onClick: () -> Unit) = Button(this).apply {
        this.text = text
        isAllCaps = false
        setOnClickListener { onClick() }
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).roundToInt()

    private fun setStatus(text: String) = runOnUiThread { status.text = text }

    private fun refresh() = runOnUiThread {
        val paired = desktop != null
        val hasCut = pendingCut != null
        scanning = !paired
        cutButton.visibility = if (paired && !hasCut) View.VISIBLE else View.GONE
        forgetButton.visibility = if (paired && !hasCut) View.VISIBLE else View.GONE
        pasteButton.visibility = if (hasCut) View.VISIBLE else View.GONE
        cursorButton.visibility = if (hasCut) View.VISIBLE else View.GONE
        discardButton.visibility = if (hasCut) View.VISIBLE else View.GONE
        if (!hasCut) cutPreview.visibility = View.GONE
        if (!paired) {
            status.text = "Open the desktop app, choose Pair a phone, and point the camera at the QR code."
        } else if (!hasCut) {
            status.text = "Paired with ${desktop?.name}. Put the object under the cross and press Cut.\n${segmenter.label}"
        }
    }

    private fun setButtonsEnabled(enabled: Boolean) = runOnUiThread {
        for (b in listOf(cutButton, pasteButton, cursorButton, discardButton, forgetButton)) b.isEnabled = enabled
    }

    // ---- Camera ----

    private fun startCamera() {
        val future = ProcessCameraProvider.getInstance(this)
        future.addListener({
            val provider = future.get()
            val preview = Preview.Builder().build().also { it.setSurfaceProvider(previewView.surfaceProvider) }
            // Ask for a frame large enough for a sharp cutout (about 1440x1080).
            val resolution = ResolutionSelector.Builder()
                .setResolutionStrategy(
                    ResolutionStrategy(Size(1440, 1080), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER),
                )
                .build()
            val analyzer = ImageAnalysis.Builder()
                .setResolutionSelector(resolution)
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
            analyzer.setAnalyzer(analysis) { image -> analyze(image) }
            provider.unbindAll()
            provider.bindToLifecycle(this, CameraSelector.DEFAULT_BACK_CAMERA, preview, analyzer)
        }, ContextCompat.getMainExecutor(this))
    }

    private fun analyze(image: ImageProxy) {
        image.use {
            if (scanning) {
                val plane = it.planes[0]
                val buf = plane.buffer
                val data = ByteArray(plane.rowStride * it.height)
                buf.get(data, 0, minOf(buf.remaining(), data.size))
                val text = QrScanner.decode(data, it.width, it.height, plane.rowStride)
                if (text != null) {
                    scanning = false
                    onPairingCode(text)
                }
                return
            }
            val deliver = frameRequest.getAndSet(null) ?: return
            deliver(upright(it))
        }
    }

    /** Camera frame turned to match what the user sees on the (portrait) screen. */
    private fun upright(image: ImageProxy): Bitmap {
        val raw = image.toBitmap()
        val deg = image.imageInfo.rotationDegrees
        if (deg == 0) return raw
        val m = Matrix().apply { postRotate(deg.toFloat()) }
        return Bitmap.createBitmap(raw, 0, 0, raw.width, raw.height, m, true)
    }

    private fun nextFrame(then: (Bitmap) -> Unit) = frameRequest.set(then)

    // ---- Actions ----

    private fun onPairingCode(text: String) {
        val payload = try {
            PairingPayload.parse(text)
        } catch (e: PairingPayload.ParseError) {
            setStatus("That QR code is not from the desktop app (${e.message}).")
            scanning = true
            return
        }
        setStatus("Pairing with ${payload.name}…")
        io.execute {
            val client = BridgeClient(payload.fp)
            var lastError: Exception? = null
            for (host in payload.hosts) {
                try {
                    val (deviceId, token) = client.pair(host, payload.port, payload.code, deviceName())
                    val d = PairedDesktop(payload.name, payload.fp, payload.hosts, payload.port, deviceId, token)
                    store.save(d)
                    desktop = d
                    refresh()
                    return@execute
                } catch (e: Exception) {
                    lastError = e
                    if (e is BridgeClient.HttpError) break
                }
            }
            setStatus(
                "Could not pair: ${lastError?.message ?: "no address answered"}. " +
                    "Check the phone is on the same Wi-Fi as the computer, then show a new code.",
            )
            Thread.sleep(2500)
            scanning = true
        }
    }

    private fun cut() {
        val d = desktop ?: return
        setButtonsEnabled(false)
        setStatus("Cutting…")
        nextFrame { frame ->
            val started = System.nanoTime()
            val bitmap = segmenter.cut(frame, frame.width / 2f, frame.height / 2f)
            if (bitmap == null) {
                setStatus("Nothing found under the cross. Try again closer.")
                setButtonsEnabled(true)
                return@nextFrame
            }
            val png = ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
            pendingCut = png
            val cutMs = ((System.nanoTime() - started) / 1_000_000).toInt()
            runOnUiThread {
                cutPreview.setImageBitmap(bitmap)
                cutPreview.visibility = View.VISIBLE
            }
            refresh()
            setStatus("Cut in $cutMs ms. Aim at the computer screen and press Paste here, or press Cursor.")
            setButtonsEnabled(true)
            // Ask the desktop to show its screen markers while the user aims.
            io.execute {
                val e = locator.find(d) ?: return@execute
                runCatching { BridgeClient(d.fingerprint).aimStart(e.host, e.port, d.token) }
                    .onSuccess { aimSession = e }
            }
        }
    }

    private fun paste(atCursor: Boolean) {
        val d = desktop ?: return
        val png = pendingCut ?: return
        setButtonsEnabled(false)
        setStatus("Sending…")
        if (atCursor) {
            io.execute { send(d, png, null, null, atCursor = true, retry = false) }
        } else {
            nextFrame { frame ->
                val (jpeg, point) = encodeFrame(frame)
                io.execute { send(d, png, jpeg, point, atCursor = false, retry = true) }
            }
        }
    }

    /** Runs on [io]. With [retry], a "need markers" answer gets one fresh frame. */
    private fun send(
        d: PairedDesktop, png: ByteArray, frame: ByteArray?, point: Pair<Int, Int>?,
        atCursor: Boolean, retry: Boolean,
    ) {
        try {
            val e = aimSession ?: locator.find(d)
                ?: throw IllegalStateException("Can't find ${d.name}. Is the desktop app running on the same Wi-Fi?")
            aimSession = e
            val client = BridgeClient(d.fingerprint)
            if (atCursor) client.aimCancel(e.host, e.port, d.token)
            val r = client.drop(e.host, e.port, d.token, png, frame, point)
            if (r.needsMarkers) {
                if (retry) {
                    // The desktop couldn't find its screen in the picture and has put up
                    // markers: give them a moment to appear, then send a fresh frame.
                    setStatus("Looking for the screen markers…")
                    Thread.sleep(350)
                    nextFrame { f ->
                        val (jpeg, pt) = encodeFrame(f)
                        io.execute { send(d, png, jpeg, pt, atCursor = false, retry = false) }
                    }
                    return
                }
                setStatus("Couldn't find the screen in the camera view. Keep the screen in view and try again, or press Cursor.")
                setButtonsEnabled(true)
                return
            }
            pendingCut = null
            aimSession = null
            refresh()
            val where = when {
                atCursor -> "at the cursor"
                r.located -> "where you pointed"
                else -> "at the cursor (couldn't find the screen in view)"
            }
            setStatus("Pasted $where on ${d.name} (${r.width}×${r.height}, desktop ${r.desktopMs} ms).")
            setButtonsEnabled(true)
        } catch (e: BridgeClient.HttpError) {
            if (e.status == 401) {
                store.clear(); desktop = null; pendingCut = null; refresh()
            }
            setStatus(e.message ?: "Error")
            setButtonsEnabled(true)
        } catch (e: Exception) {
            setStatus(e.message ?: "Could not send.")
            setButtonsEnabled(true)
        }
    }

    private fun discard() {
        val d = desktop
        val e = aimSession
        pendingCut = null
        aimSession = null
        refresh()
        if (d != null && e != null) io.execute { BridgeClient(d.fingerprint).aimCancel(e.host, e.port, d.token) }
    }

    private fun forget() {
        store.clear()
        desktop = null
        pendingCut = null
        refresh()
    }

    private fun deviceName(): String = "${Build.MANUFACTURER} ${Build.MODEL}".trim()

    companion object {
        /** JPEG of the frame, at most 1280 px on its long side, and the reticle point in it. */
        fun encodeFrame(frame: Bitmap): Pair<ByteArray, Pair<Int, Int>> {
            val scale = minOf(1f, 1280f / max(frame.width, frame.height))
            val f = if (scale < 1f) {
                Bitmap.createScaledBitmap(frame, (frame.width * scale).roundToInt(), (frame.height * scale).roundToInt(), true)
            } else {
                frame
            }
            val jpeg = ByteArrayOutputStream().also { f.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
            return jpeg to (f.width / 2 to f.height / 2)
        }
    }
}

/** Cross in the centre of the screen; the camera frame centre is the same point. */
private class Reticle(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        strokeWidth = 3 * context.resources.displayMetrics.density
        style = Paint.Style.STROKE
        setShadowLayer(4f, 0f, 0f, Color.BLACK)
    }

    override fun onDraw(canvas: Canvas) {
        val cx = width / 2f
        val cy = height / 2f
        val r = 18 * resources.displayMetrics.density
        canvas.drawLine(cx - r, cy, cx + r, cy, paint)
        canvas.drawLine(cx, cy - r, cx, cy + r, paint)
        canvas.drawCircle(cx, cy, r * 1.6f, paint)
    }
}
