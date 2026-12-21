package app.channel3l

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.util.Log
import android.view.Surface

// Channel 3L slice 1.0 glue: pattern producer only, behind
// Laghu's generic extFrame slot. Kind is opaque to Laghu:
// 0 = none (host shows blank glass), 1 = generated test pattern
// for the stub-play placeholder (no engine yet; core is
// Phase 3). Adapted from the ExtFrame Bench pattern producer
// (seam 0.1, device-proven). The attach surface is never cached
// across attaches; detach stops the pattern thread. Failures
// are caught, logged, and kept in a status string.
class ExtFrameGlue : LaghuExtFrameProducer {
    companion object {
        @Volatile var status: String = "glue idle"
    }

    private var patternThread: Thread? = null
    @Volatile private var patternRunning = false

    @Synchronized
    override fun attach(context: Context, slot: Int, kind: Int, surface: Surface) {
        stopLocked()
        when (kind) {
            1 -> startPattern(surface)
            else -> status = "glue kind=$kind none (blank glass)"
        }
    }

    @Synchronized
    override fun detach(slot: Int) {
        stopLocked()
        status = "glue detached slot=$slot"
    }

    private fun stopLocked() {
        patternRunning = false
        patternThread?.interrupt()
        patternThread = null
    }

    private fun startPattern(surface: Surface) {
        patternRunning = true
        status = "glue pattern running (stub)"
        val thread = Thread {
            val paint = Paint(Paint.ANTI_ALIAS_FLAG)
            val bars = intArrayOf(
                Color.rgb(192, 192, 192), Color.rgb(192, 192, 0),
                Color.rgb(0, 192, 192), Color.rgb(0, 192, 0),
                Color.rgb(192, 0, 192), Color.rgb(192, 0, 0),
                Color.rgb(0, 0, 192)
            )
            var frame = 0L
            while (patternRunning) {
                val t0 = System.nanoTime()
                var canvas: Canvas? = null
                try {
                    canvas = surface.lockCanvas(null)
                    if (canvas != null) {
                        val w = canvas.width.toFloat()
                        val h = canvas.height.toFloat()
                        val barW = w / bars.size
                        for (i in bars.indices) {
                            paint.color = bars[i]
                            paint.style = Paint.Style.FILL
                            canvas.drawRect(i * barW, 0f, (i + 1) * barW, h * 0.7f, paint)
                        }
                        paint.color = Color.rgb(24, 24, 32)
                        canvas.drawRect(0f, h * 0.7f, w, h, paint)
                        val box = h * 0.18f
                        val travel = (frame % 120).toFloat() / 120f
                        val bx = travel * (w - box)
                        paint.color = Color.WHITE
                        canvas.drawRect(bx, h * 0.74f, bx + box, h * 0.74f + box, paint)
                        paint.color = Color.BLACK
                        paint.textSize = h * 0.09f
                        canvas.drawText("frame " + frame, w * 0.04f, h * 0.95f, paint)
                        paint.color = Color.WHITE
                        canvas.drawText("Channel 3L stub pattern", w * 0.04f, h * 0.12f, paint)
                    }
                } catch (e: Throwable) {
                    if (patternRunning) {
                        status = "glue pattern error " + e.javaClass.simpleName + ":" + e.message
                        Log.w("ExtFrameGlue", "pattern draw failed", e)
                    }
                    break
                } finally {
                    if (canvas != null) {
                        try {
                            surface.unlockCanvasAndPost(canvas)
                        } catch (e: Throwable) {
                            Log.w("ExtFrameGlue", "unlockCanvasAndPost failed: " + e)
                        }
                    }
                }
                frame++
                val elapsedMs = (System.nanoTime() - t0) / 1000000L
                val sleepMs = 33L - elapsedMs
                if (sleepMs > 0) {
                    try {
                        Thread.sleep(sleepMs)
                    } catch (e: InterruptedException) {
                        break
                    }
                }
            }
        }
        thread.isDaemon = true
        patternThread = thread
        thread.start()
    }
}
