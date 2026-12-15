package io.github.martinmontero.usbridge

/** Bounding box of the confident part of a segmentation mask (plain Kotlin, unit-tested). */
object MaskBounds {
    /** Cells at or above this confidence count as the object. */
    const val THRESHOLD = 0.5f

    /** [minX, minY, maxX, maxY] of mask cells at or above [THRESHOLD], or null. */
    fun of(conf: FloatArray, w: Int, h: Int): IntArray? {
        var minX = w; var minY = h; var maxX = -1; var maxY = -1
        for (y in 0 until h) {
            for (x in 0 until w) {
                if (conf[y * w + x] >= THRESHOLD) {
                    if (x < minX) minX = x
                    if (x > maxX) maxX = x
                    if (y < minY) minY = y
                    if (y > maxY) maxY = y
                }
            }
        }
        return if (maxX < 0) null else intArrayOf(minX, minY, maxX, maxY)
    }
}
