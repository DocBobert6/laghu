package app.channel3l

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.view.View
import android.widget.LinearLayout
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// Direct port of original Channel 3 Osd.java (0.2.49 source,
// parity target 0.2.49-build123.49): Sony WEGA OSD + PS1 BIOS
// hybrid menu theme. Constants, panel/header/selectedRow
// drawables, BarGraph segmented slider and BIOS Glyph are
// adapted verbatim (Java -> Kotlin, same values/geometry);
// only the class name gains the Port suffix so the shipped
// dex names the adaptation honestly.
object OsdPort {
    // ~88% opaque (alpha 224/255) teal-black, matched to the room.
    val PANEL_TOP: Int = Color.argb(224, 17, 29, 31)
    val PANEL_BOTTOM: Int = Color.argb(224, 8, 15, 17)
    val PANEL_EDGE: Int = Color.rgb(72, 90, 92)
    val RAIL_BG: Int = Color.argb(110, 9, 18, 20)
    val ROW_BG: Int = Color.argb(42, 116, 136, 132)
    val ROW_HILITE: Int = Color.argb(66, 128, 144, 136)
    val SELECT: Int = Color.rgb(230, 194, 92)  // pale WEGA yellow
    val SELECT_TEXT: Int = Color.rgb(24, 24, 20)
    val TEXT: Int = Color.rgb(220, 224, 218)   // off-white
    val DIM_TEXT: Int = Color.rgb(146, 156, 152)
    val ACCENT: Int = Color.rgb(126, 164, 162) // muted teal-grey
    val PLASTIC: Int = Color.rgb(102, 104, 102)
    val PLASTIC_DARK: Int = Color.rgb(56, 58, 58)
    val PILL_BG: Int = Color.argb(90, 20, 32, 34)
    val PILL_EDGE: Int = Color.rgb(84, 100, 100)

    fun condensed(bold: Boolean): Typeface =
        Typeface.create("sans-serif-condensed", if (bold) Typeface.BOLD else Typeface.NORMAL)

    private fun dp(context: Context, value: Float): Float =
        value * context.resources.displayMetrics.density

    /** Panel: translucent teal-black gradient, muted edge, faint
     *  scanlines, nearly square corners (~4dp). */
    fun panel(context: Context): Drawable = object : Drawable() {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        override fun draw(c: Canvas) {
            val b: Rect = bounds
            val r = dp(context, 4f)
            paint.shader = LinearGradient(
                0f, b.top.toFloat(), 0f, b.bottom.toFloat(),
                PANEL_TOP, PANEL_BOTTOM, Shader.TileMode.CLAMP
            )
            paint.style = Paint.Style.FILL
            c.drawRoundRect(RectF(b), r, r, paint)
            paint.shader = null
            // Faint scanline texture, era OSD feel.
            paint.color = Color.argb(20, 0, 0, 0)
            var y = b.top + 3
            while (y < b.bottom - 2) {
                c.drawRect((b.left + 3).toFloat(), y.toFloat(), (b.right - 3).toFloat(), (y + 1).toFloat(), paint)
                y += 4
            }
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 1.5f
            paint.color = PANEL_EDGE
            c.drawRoundRect(
                RectF((b.left + 1).toFloat(), (b.top + 1).toFloat(), (b.right - 1).toFloat(), (b.bottom - 1).toFloat()),
                r, r, paint
            )
            paint.style = Paint.Style.FILL
        }
        override fun setAlpha(a: Int) { paint.alpha = a }
        override fun setColorFilter(f: android.graphics.ColorFilter?) { paint.colorFilter = f }
        @Deprecated("Deprecated in Java")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    /** Header bar: dark brushed plastic grey, no light chrome. */
    fun header(context: Context): Drawable {
        val d = GradientDrawable(
            GradientDrawable.Orientation.TOP_BOTTOM,
            intArrayOf(Color.rgb(54, 58, 58), Color.rgb(36, 40, 40), Color.rgb(25, 29, 29))
        )
        val r = dp(context, 4f)
        d.cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
        return d
    }

    fun box(fill: Int, edge: Int, radius: Float): Drawable {
        val d = GradientDrawable()
        d.setColor(fill)
        d.cornerRadius = radius
        if (edge != 0) d.setStroke(1, edge)
        return d
    }

    /** Selected row: faint fill plus a thin pale-yellow left bar.
     *  Selection is text + bar, never a filled yellow block. */
    fun selectedRow(context: Context, fill: Int): Drawable = object : Drawable() {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        override fun draw(c: Canvas) {
            val b: Rect = bounds
            val r = dp(context, 2f)
            paint.style = Paint.Style.FILL
            paint.color = fill
            c.drawRoundRect(RectF(b), r, r, paint)
            paint.color = SELECT
            c.drawRect(
                b.left.toFloat(), b.top + dp(context, 3f),
                b.left + dp(context, 3f), b.bottom - dp(context, 3f), paint
            )
        }
        override fun setAlpha(a: Int) { paint.alpha = a }
        override fun setColorFilter(f: android.graphics.ColorFilter?) { paint.colorFilter = f }
        @Deprecated("Deprecated in Java")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    /**
     * Era bar-graph slider: segmented blocks filling grey to pale
     * yellow, unfilled blocks dark. No Material track/thumb. The view
     * is display-only; the panel builder owns tap-to-select-then-drag.
     */
    class BarGraph(context: Context, initial: Int) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        private var progress: Int = max(0, min(100, initial))
        private var selected: Boolean = false

        init {
            isClickable = false
            isFocusable = false
        }

        fun progress(): Int = progress

        fun setProgress(p: Int) {
            val clamped = max(0, min(100, p))
            if (clamped != progress) {
                progress = clamped
                invalidate()
            }
        }

        fun setBarSelected(s: Boolean) {
            if (s != selected) {
                selected = s
                invalidate()
            }
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val w = MeasureSpec.getSize(widthSpec)
            val h = dp(context, 22f).roundToInt()
            setMeasuredDimension(w, h)
        }

        override fun onDraw(c: Canvas) {
            val w = width.toFloat()
            val h = height.toFloat()
            val gap = dp(context, 2f)
            val segW = (w - gap * (SEGMENTS - 1)) / SEGMENTS
            val top = h * 0.18f
            val bottom = h * 0.82f
            val lit = (progress / 100f * SEGMENTS).roundToInt()
            paint.style = Paint.Style.FILL
            for (i in 0 until SEGMENTS) {
                val left = i * (segW + gap)
                if (i < lit) {
                    // Grey at the low end warming to pale yellow.
                    val t = if (SEGMENTS <= 1) 1f else i.toFloat() / (SEGMENTS - 1)
                    var r = (128 + (230 - 128) * t).roundToInt()
                    var g = (134 + (194 - 134) * t).roundToInt()
                    var b = (130 + (92 - 130) * t).roundToInt()
                    if (!selected) { r = r * 3 / 4; g = g * 3 / 4; b = b * 3 / 4 }
                    paint.color = Color.rgb(r, g, b)
                } else {
                    paint.color = if (selected) Color.argb(120, 70, 86, 84)
                    else Color.argb(80, 52, 66, 64)
                }
                c.drawRect(left, top, left + segW, bottom, paint)
            }
        }

        companion object { private const val SEGMENTS = 24 }
    }

    /** BIOS footer glyphs (triangle/circle/cross/square), vector-drawn
     *  at one optical size like the touch-control face glyphs. */
    class Glyph(context: Context, private val kind: Int, color: Int) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

        init {
            paint.style = Paint.Style.STROKE
            paint.color = color
            val d = resources.displayMetrics.density
            paint.strokeWidth = 1.8f * d
            layoutParams = LinearLayout.LayoutParams((16 * d).roundToInt(), (16 * d).roundToInt())
        }

        override fun onDraw(c: Canvas) {
            val w = width.toFloat()
            val h = height.toFloat()
            val m = min(w, h) * 0.14f
            val l = m; val t = m; val r = w - m; val b = h - m
            when (kind) {
                TRIANGLE -> {
                    val p = Path()
                    p.moveTo(w / 2f, t); p.lineTo(r, b); p.lineTo(l, b)
                    p.close()
                    c.drawPath(p, paint)
                }
                CIRCLE -> c.drawOval(RectF(l, t, r, b), paint)
                CROSS -> {
                    c.drawLine(l, t, r, b, paint)
                    c.drawLine(r, t, l, b, paint)
                }
                else -> c.drawRect(l, t, r, b, paint)
            }
        }

        companion object {
            const val TRIANGLE = 0
            const val CIRCLE = 1
            const val CROSS = 2
            const val SQUARE = 3
        }
    }
}
