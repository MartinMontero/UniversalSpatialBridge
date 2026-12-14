package io.github.martinmontero.usbridge

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import kotlin.math.min
import kotlin.math.roundToInt

/** Cuts the object at [at] (pixel coordinates in [frame]) out of the frame. */
interface Segmenter {
    /** Short label shown in the app so it is clear which cutter is running. */
    val label: String

    /** Returns an ARGB bitmap with a transparent background, or null if nothing was found. */
    fun cut(frame: Bitmap, atX: Float, atY: Float): Bitmap?
}

/**
 * Stand-in until a cutout model is approved for Android (the model choice is with
 * Martin). It needs no model: it cuts a rounded square around the reticle, so the
 * whole pairing, sending, aiming and pasting path can be tested on a real phone now.
 * Replace with the approved on-device model; nothing else in the app changes.
 */
class SquareSegmenter : Segmenter {
    override val label = "No cutout model yet: square crop"

    override fun cut(frame: Bitmap, atX: Float, atY: Float): Bitmap {
        val side = (min(frame.width, frame.height) * 0.5f).roundToInt()
        val left = (atX - side / 2f).roundToInt().coerceIn(0, frame.width - side)
        val top = (atY - side / 2f).roundToInt().coerceIn(0, frame.height - side)
        val out = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val r = side * 0.12f
        canvas.drawRoundRect(RectF(0f, 0f, side.toFloat(), side.toFloat()), r, r, paint)
        paint.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_IN)
        canvas.drawBitmap(frame, -left.toFloat(), -top.toFloat(), paint)
        return out
    }
}
