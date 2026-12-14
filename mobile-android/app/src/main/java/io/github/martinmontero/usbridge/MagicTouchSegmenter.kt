package io.github.martinmontero.usbridge

import android.content.Context
import android.graphics.Bitmap
import com.google.mediapipe.framework.image.BitmapImageBuilder
import com.google.mediapipe.framework.image.ByteBufferExtractor
import com.google.mediapipe.tasks.components.containers.NormalizedKeypoint
import com.google.mediapipe.tasks.core.BaseOptions
import com.google.mediapipe.tasks.vision.interactivesegmenter.InteractiveSegmenter
import com.google.mediapipe.tasks.vision.interactivesegmenter.InteractiveSegmenter.InteractiveSegmenterOptions
import java.nio.ByteOrder
import kotlin.math.roundToInt

/**
 * Cuts out the object under the reticle with MediaPipe's Interactive Segmenter and the
 * Magic Touch model (Apache-2.0, approved in compliance/model-registry.toml). Runs on
 * the phone; nothing leaves it except the finished cutout.
 */
class MagicTouchSegmenter(context: Context) : Segmenter, AutoCloseable {
    override val label = "Cutout: MediaPipe Magic Touch, on the phone"

    private val segmenter: InteractiveSegmenter = InteractiveSegmenter.createFromOptions(
        context,
        InteractiveSegmenterOptions.builder()
            .setBaseOptions(BaseOptions.builder().setModelAssetPath(MODEL_ASSET).build())
            .setOutputConfidenceMasks(true)
            .setOutputCategoryMask(false)
            .build(),
    )

    override fun cut(frame: Bitmap, atX: Float, atY: Float): Bitmap? {
        val argb = if (frame.config == Bitmap.Config.ARGB_8888) frame else frame.copy(Bitmap.Config.ARGB_8888, false)
        val roi = InteractiveSegmenter.RegionOfInterest.create(
            NormalizedKeypoint.create(atX / argb.width, atY / argb.height),
        )
        val result = segmenter.segment(BitmapImageBuilder(argb).build(), roi)
        val mask = result.confidenceMasks().orElse(null)?.firstOrNull() ?: return null
        val buf = ByteBufferExtractor.extract(mask).order(ByteOrder.nativeOrder()).asFloatBuffer()
        val conf = FloatArray(mask.width * mask.height).also { buf.get(it) }
        return Cutout.compose(argb, conf, mask.width, mask.height)
    }

    override fun close() = segmenter.close()

    companion object {
        /** Downloaded at build time with a pinned checksum; see app/build.gradle.kts. */
        const val MODEL_ASSET = "magic_touch.tflite"
    }
}

/** Turns a foreground-confidence mask into a cropped, transparent-background cutout. */
object Cutout {
    /**
     * [conf] is maskW x maskH confidences in [0, 1]. Returns the object's bounding box
     * from [image] with the confidence as alpha (soft edges), or null if nothing passes
     * [MaskBounds.THRESHOLD].
     */
    fun compose(image: Bitmap, conf: FloatArray, maskW: Int, maskH: Int): Bitmap? {
        val box = MaskBounds.of(conf, maskW, maskH) ?: return null
        val sx = image.width.toFloat() / maskW
        val sy = image.height.toFloat() / maskH
        val left = (box[0] * sx).toInt().coerceIn(0, image.width - 1)
        val top = (box[1] * sy).toInt().coerceIn(0, image.height - 1)
        val right = ((box[2] + 1) * sx).roundToInt().coerceIn(left + 1, image.width)
        val bottom = ((box[3] + 1) * sy).roundToInt().coerceIn(top + 1, image.height)
        val w = right - left
        val h = bottom - top
        val px = IntArray(w * h)
        image.getPixels(px, 0, w, left, top, w, h)
        for (y in 0 until h) {
            val my = (((top + y) / sy).toInt()).coerceIn(0, maskH - 1)
            for (x in 0 until w) {
                val mx = (((left + x) / sx).toInt()).coerceIn(0, maskW - 1)
                val a = (conf[my * maskW + mx].coerceIn(0f, 1f) * 255f).roundToInt()
                val i = y * w + x
                px[i] = (a shl 24) or (px[i] and 0x00FFFFFF)
            }
        }
        return Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
    }
}
