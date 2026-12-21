package app.channel3l

import android.content.Context
import android.content.SharedPreferences
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

// Direct port of original Channel 3 TouchControlsView.java
// (0.2.49 source): translucent overlay controls, plate
// hotspots, cabinet-side channel swipe, preset-zoom pinch
// with 820ms dolly, edit mode (move/select/-/+ resize, snap
// grid, grouped clusters), slide transfer, feedback ring,
// latched input mask. Adaptations, labelled: settings come
// from the Laghu ui| snapshot (room, zoomMilli/prominent,
// touchControls, opacity/scale milli, snap, grouped) instead
// of Settings.java; plate hit-testing uses PlateLayoutPort
// Transform over Laghu's logical canvas; zoom animation
// sends Laghu cmd 44 frames and settles with cmd 43; layout
// prefs file is channel3l-touchlayout (fresh, not the
// original touchlayout); haptics use platform tap feedback
// (Haptics.java not ported, Phase 2); joypadMask/stickAxis
// retained verbatim but have no engine consumer yet (disc
// stub, Phase 2); lamp tap is a labelled room-toggle
// shortcut (no lamp region in original PlateLayout).
class TouchControlsPort(context: Context) : View(context) {

    interface Listener {
        fun onCaseStackTapped()
        fun onConsoleLidTapped()
        fun onScreenTapped()
        fun onLampTapped()
        fun onEditSelectionChanged()
        fun onVideoPan(dxFrac: Float, dyFrac: Float)
        fun onVideoPinch(ratio: Float)
        fun onChannelSwipe(direction: Int)
        /** Zoom dolly frame (milli) / settle (prominent). */
        fun onZoomMilli(milli: Int)
        fun onZoomSettled(prominent: Boolean)
    }

    private enum class Kind { BUTTON, DPAD, STICK, PILL }

    private class Control(
        val id: String, val label: String, val kind: Kind,
        cx: Float, cy: Float, val r: Float,
        val w: Float, val h: Float, val labelColor: Int
    ) {
        val group: String = groupOf(id)
        val defCx: Float = cx
        val defCy: Float = cy
        var cx: Float = cx
        var cy: Float = cy
        var size: Float = 1f
        var pressed: Boolean = false
        var stickDx: Float = 0f
        var stickDy: Float = 0f
    }

    private val controls = ArrayList<Control>()
    private val activePointers = HashMap<Int, Control>()
    private val pointerPos = HashMap<Int, FloatArray>()
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private var prevDpadMask = 0
    private var latchedMask = 0
    private val layoutPrefs: SharedPreferences =
        context.getSharedPreferences(LAYOUT_PREFS, Context.MODE_PRIVATE)
    private var listener: Listener? = null
    private var editMode = false

    // Snapshot-driven settings (Laghu owns the values).
    var roomIndex: Int = 0
    var plateX: Float = 0f; var plateY: Float = 0f
    var plateW: Float = 360f; var plateH: Float = 203f
    var zoomMilli: Int = 1000
    var zoomProminent: Boolean = false
    var touchControlsEnabled: Boolean = true
    var controlOpacity: Float = 0.7f
    var controlScale: Float = 1f
    var snapToGrid: Boolean = false
    var groupedButtons: Boolean = true

    private var selectedControl: Control? = null
    private var dragControl: Control? = null
    private var dragPointerId = -1
    private var dragMembers: List<Control>? = null
    private var dragStartPos: Array<FloatArray>? = null
    private var dragStartMockX = 0f
    private var dragStartMockY = 0f
    private var feedbackX = -1f
    private var feedbackY = -1f
    private var feedbackUntilMs = 0L

    private var plateGesturesEnabled = true
    private var menuShortcutsEnabled = true
    private var videoMode = false
    private var gameRunning = false
    private var panelOpen = false
    private var framingEdit = false
    private var framingLocked = false
    private var lastPanX = 0f
    private var lastPanY = 0f
    private var platePointerId = -1
    private var plateRegion = REGION_NONE
    private var plateDownX = 0f
    private var plateDownY = 0f
    private var plateDownMs = 0L
    private var zoomPinch = false
    private var zoomPointerA = -1
    private var zoomPointerB = -1
    private var zoomStartDist = 0f
    private var zoomPinchFired = false
    private val handler = Handler(Looper.getMainLooper())
    private var zoomAnim: Runnable? = null
    var zoomAnimating: Boolean = false
        private set

    init {
        buildControls()
        loadLayout()
        linePaint.style = Paint.Style.STROKE
        linePaint.strokeWidth = 3f
        labelPaint.textAlign = Paint.Align.CENTER
        labelPaint.isFakeBoldText = true
    }

    fun setListener(l: Listener?) { listener = l }

    fun setGameRunning(running: Boolean) {
        if (gameRunning == running) return
        gameRunning = running
        if (!running) releaseAll()
        invalidate()
    }

    fun setPanelOpen(open: Boolean) {
        if (panelOpen == open) return
        panelOpen = open
        if (open) releaseAll()
        invalidate()
    }

    /** Controls drawn AND touchable right now (original rule):
     *  panel/video hide, edit mode shows, else game + toggle. */
    private fun controlsActive(): Boolean {
        if (panelOpen || videoMode) return false
        if (editMode) return true
        return gameRunning && touchControlsEnabled
    }

    fun setVideoMode(v: Boolean) {
        videoMode = v
        if (v) releaseAll()
        invalidate()
    }

    fun setFramingEdit(edit: Boolean, locked: Boolean) {
        framingEdit = edit
        framingLocked = locked
    }

    fun setPlateGesturesEnabled(enabled: Boolean) {
        plateGesturesEnabled = enabled
        if (!enabled) {
            zoomPinch = false
            platePointerId = -1
            plateRegion = REGION_NONE
        }
    }

    fun setMenuShortcutsEnabled(enabled: Boolean) {
        if (menuShortcutsEnabled == enabled) return
        menuShortcutsEnabled = enabled
        if (!enabled && (plateRegion == REGION_LID || plateRegion == REGION_CASES)) {
            platePointerId = -1
            plateRegion = REGION_NONE
            feedbackX = -1f
            feedbackY = -1f
            feedbackUntilMs = 0
            invalidate()
        }
    }

    fun setEditMode(edit: Boolean) {
        editMode = edit
        selectedControl = null
        releaseAll()
        if (!edit) saveLayout()
        listener?.onEditSelectionChanged()
        invalidate()
    }

    fun isEditMode(): Boolean = editMode
    fun hasSelection(): Boolean = selectedControl != null

    fun selectedName(): String {
        val sel = selectedControl ?: return "Tap a control"
        if (groupedButtons) {
            when (sel.group) {
                "face" -> return "Face buttons"
                "lshoulder" -> return "L1 + L2"
                "rshoulder" -> return "R1 + R2"
                "selstart" -> return "Select + Start"
            }
        }
        return when (sel.id) {
            "dpad" -> "D-pad"
            "lstick" -> "Left stick"
            "rstick" -> "Right stick"
            "triangle" -> "Triangle"
            "circle" -> "Circle"
            "cross" -> "Cross"
            "square" -> "Square"
            else -> sel.label
        }
    }

    fun selectedSizePercent(): Int =
        selectedControl?.let { (it.size * 100f).roundToInt() } ?: 100

    fun stepSelectedSize(dir: Int) {
        val sel = selectedControl ?: return
        if (!editMode || dir == 0) return
        var pct = (sel.size * 100f / 5f).roundToInt() * 5 + if (dir > 0) 5 else -5
        pct = max(50, min(200, pct))
        val target = pct / 100f
        if (abs(target - sel.size) < 0.001f) return
        val members = unitMembers(sel)
        var ratio = target / sel.size
        var lo = 0f
        var hi = Float.MAX_VALUE
        for (m in members) {
            lo = max(lo, 0.5f / m.size)
            hi = min(hi, 2.0f / m.size)
        }
        ratio = clamp(ratio, lo, hi)
        if (abs(ratio - 1f) < 0.0001f) return
        var centreX = 0f
        var centreY = 0f
        for (m in members) { centreX += m.cx; centreY += m.cy }
        centreX /= members.size
        centreY /= members.size
        for (m in members) {
            m.size *= ratio
            m.cx = clamp(centreX + (m.cx - centreX) * ratio, 0f, MOCK_W)
            m.cy = clamp(centreY + (m.cy - centreY) * ratio, 0f, MOCK_H)
        }
        saveLayout()
        invalidate()
        listener?.onEditSelectionChanged()
    }

    fun releaseAll() {
        for (c in controls) {
            c.pressed = false
            c.stickDx = 0f
            c.stickDy = 0f
        }
        activePointers.clear()
        pointerPos.clear()
        zoomPinch = false
        platePointerId = -1
        plateRegion = REGION_NONE
        dragControl = null
        dragMembers = null
        dragPointerId = -1
        latchedMask = 0
        prevDpadMask = 0
        invalidate()
    }

    fun resetLayout() {
        for (c in controls) {
            c.cx = c.defCx
            c.cy = c.defCy
            c.size = 1f
        }
        layoutPrefs.edit().clear().apply()
        invalidate()
        listener?.onEditSelectionChanged()
    }

    private fun loadLayout() {
        for (c in controls) {
            c.cx = layoutPrefs.getFloat(c.id + "_x", c.defCx)
            c.cy = layoutPrefs.getFloat(c.id + "_y", c.defCy)
            c.size = layoutPrefs.getFloat(c.id + "_s", 1f)
        }
    }

    private fun saveLayout() {
        val editor = layoutPrefs.edit()
        for (c in controls) {
            editor.putFloat(c.id + "_x", c.cx)
            editor.putFloat(c.id + "_y", c.cy)
            editor.putFloat(c.id + "_s", c.size)
        }
        editor.apply()
    }

    private fun buildControls() {
        val white = Color.rgb(235, 240, 242)
        controls.add(Control("l2", "L2", Kind.PILL, 250f, 80f, 0f, 300f, 74f, white))
        controls.add(Control("l1", "L1", Kind.PILL, 250f, 172f, 0f, 300f, 74f, white))
        controls.add(Control("r2", "R2", Kind.PILL, 2150f, 80f, 0f, 300f, 74f, white))
        controls.add(Control("r1", "R1", Kind.PILL, 2150f, 172f, 0f, 300f, 74f, white))
        controls.add(Control("dpad", "", Kind.DPAD, 270f, 600f, 105f, 0f, 0f, white))
        controls.add(Control("lstick", "", Kind.STICK, 470f, 890f, 88f, 0f, 0f, white))
        controls.add(Control("rstick", "", Kind.STICK, 1930f, 890f, 88f, 0f, 0f, white))
        controls.add(Control("triangle", "△", Kind.BUTTON, 2140f, 482f, 56f, 0f, 0f, Color.rgb(120, 230, 160)))
        controls.add(Control("circle", "○", Kind.BUTTON, 2258f, 600f, 56f, 0f, 0f, Color.rgb(240, 130, 130)))
        controls.add(Control("cross", "✕", Kind.BUTTON, 2140f, 718f, 56f, 0f, 0f, Color.rgb(140, 170, 250)))
        controls.add(Control("square", "□", Kind.BUTTON, 2022f, 600f, 56f, 0f, 0f, Color.rgb(240, 170, 220)))
        controls.add(Control("select", "SELECT", Kind.PILL, 1080f, 1015f, 0f, 190f, 58f, white))
        controls.add(Control("start", "START", Kind.PILL, 1320f, 1015f, 0f, 190f, 58f, white))
    }

    private fun unitMembers(c: Control): List<Control> {
        val members = ArrayList<Control>()
        if (groupedButtons) {
            for (other in controls) if (other.group == c.group) members.add(other)
        } else {
            members.add(c)
        }
        return members
    }

    private fun gridDevicePx(): Float = 8f * resources.displayMetrics.density
    private fun gridMock(): Float = gridDevicePx() / mockScale()
    private fun snapMock(value: Float): Float {
        val grid = gridMock()
        return (value / grid).roundToInt() * grid
    }

    private fun mockScale(): Float = min(width / MOCK_W, height / MOCK_H)
    private fun mockOffsetX(): Float = (width - MOCK_W * mockScale()) / 2f
    private fun mockOffsetY(): Float = (height - MOCK_H * mockScale()) / 2f
    private fun dx(mockX: Float): Float = mockOffsetX() + mockX * mockScale()
    private fun dy(mockY: Float): Float = mockOffsetY() + mockY * mockScale()
    private fun toMockX(deviceX: Float): Float = (deviceX - mockOffsetX()) / mockScale()
    private fun toMockY(deviceY: Float): Float = (deviceY - mockOffsetY()) / mockScale()
    private fun controlScale(c: Control): Float = mockScale() * controlScale * c.size

    private fun transform(): PlateLayoutPort.Transform =
        PlateLayoutPort.Transform(
            PlateLayoutPort.room(roomIndex), width, height,
            plateX, plateY, plateW, plateH
        )

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (controlsActive()) {
            if (editMode && snapToGrid) drawGrid(canvas)
            if (editMode && groupedButtons) drawClusterOutlines(canvas)
            for (c in controls) drawControl(canvas, c)
        }
        drawFeedback(canvas)
    }

    private fun drawGrid(canvas: Canvas) {
        val grid = gridDevicePx()
        if (grid < 4f) return
        linePaint.color = Color.argb(46, 255, 255, 255)
        linePaint.strokeWidth = 1f
        var startX = mockOffsetX() % grid
        if (startX < 0) startX += grid
        var x = startX
        while (x <= width) {
            canvas.drawLine(x, 0f, x, height.toFloat(), linePaint)
            x += grid
        }
        var startY = mockOffsetY() % grid
        if (startY < 0) startY += grid
        var y = startY
        while (y <= height) {
            canvas.drawLine(0f, y, width.toFloat(), y, linePaint)
            y += grid
        }
        linePaint.strokeWidth = 3f
    }

    private fun drawClusterOutlines(canvas: Canvas) {
        linePaint.color = Color.argb(110, 255, 210, 110)
        linePaint.strokeWidth = 2f
        val seen = ArrayList<String>()
        for (c in controls) {
            if (seen.contains(c.group)) continue
            seen.add(c.group)
            val members = unitMembers(c)
            if (members.size < 2) continue
            var bounds: RectF? = null
            for (m in members) {
                val s = controlScale(m)
                val halfW = (if (m.kind == Kind.PILL) m.w / 2f else m.r) * s
                val halfH = (if (m.kind == Kind.PILL) m.h / 2f else m.r) * s
                val rect = RectF(dx(m.cx) - halfW, dy(m.cy) - halfH, dx(m.cx) + halfW, dy(m.cy) + halfH)
                if (bounds == null) bounds = rect else bounds.union(rect)
            }
            val pad = 10f * mockScale()
            bounds!!.inset(-pad, -pad)
            canvas.drawRoundRect(bounds, 18f * mockScale(), 18f * mockScale(), linePaint)
        }
        linePaint.strokeWidth = 3f
    }

    private fun alpha(base: Int): Int {
        val opacity = if (editMode) max(controlOpacity, 0.55f) else controlOpacity
        return (base * opacity).roundToInt()
    }

    private fun drawControl(canvas: Canvas, c: Control) {
        val s = controlScale(c)
        fillPaint.shader = null
        fillPaint.color = if (c.pressed) Color.argb(alpha(175), 70, 110, 125)
        else Color.argb(alpha(105), 10, 14, 18)
        val isSelected = editMode && c === selectedControl
        val inSelectedUnit = editMode && selectedControl != null &&
            groupedButtons && c.group == selectedControl!!.group
        linePaint.color = when {
            isSelected -> Color.argb(255, 255, 240, 170)
            inSelectedUnit -> Color.argb(245, 255, 220, 130)
            editMode -> Color.argb(230, 255, 210, 110)
            else -> Color.argb(alpha(185), 220, 235, 240)
        }
        linePaint.strokeWidth = if (isSelected) 5f else 3f
        when (c.kind) {
            Kind.BUTTON -> {
                canvas.drawCircle(dx(c.cx), dy(c.cy), c.r * s, fillPaint)
                canvas.drawCircle(dx(c.cx), dy(c.cy), c.r * s, linePaint)
                drawFaceGlyph(canvas, c, s)
            }
            Kind.PILL -> {
                if (isShoulder(c)) {
                    drawShoulder(canvas, c, s)
                } else {
                    val rect = RectF(
                        dx(c.cx) - c.w * s / 2, dy(c.cy) - c.h * s / 2,
                        dx(c.cx) + c.w * s / 2, dy(c.cy) + c.h * s / 2
                    )
                    canvas.drawRoundRect(rect, rect.height() / 2, rect.height() / 2, fillPaint)
                    canvas.drawRoundRect(rect, rect.height() / 2, rect.height() / 2, linePaint)
                    drawLabel(canvas, c, 34f * s)
                }
            }
            Kind.DPAD -> {
                val arm = 38f * s
                val ext = c.r * s
                val vert = RectF(dx(c.cx) - arm, dy(c.cy) - ext, dx(c.cx) + arm, dy(c.cy) + ext)
                val horiz = RectF(dx(c.cx) - ext, dy(c.cy) - arm, dx(c.cx) + ext, dy(c.cy) + arm)
                canvas.drawRoundRect(vert, 14f * s, 14f * s, fillPaint)
                canvas.drawRoundRect(horiz, 14f * s, 14f * s, fillPaint)
                canvas.drawRoundRect(vert, 14f * s, 14f * s, linePaint)
                canvas.drawRoundRect(horiz, 14f * s, 14f * s, linePaint)
            }
            Kind.STICK -> {
                val r = c.r * s
                canvas.drawCircle(dx(c.cx), dy(c.cy), r, fillPaint)
                canvas.drawCircle(dx(c.cx), dy(c.cy), r, linePaint)
                val nubX = dx(c.cx) + c.stickDx * r * 0.45f
                val nubY = dy(c.cy) + c.stickDy * r * 0.45f
                fillPaint.color = Color.argb(alpha(if (c.pressed) 200 else 150), 30, 38, 44)
                canvas.drawCircle(nubX, nubY, r * 0.48f, fillPaint)
                canvas.drawCircle(nubX, nubY, r * 0.48f, linePaint)
            }
        }
    }

    private fun isShoulder(c: Control): Boolean =
        c.id == "l1" || c.id == "l2" || c.id == "r1" || c.id == "r2"

    /** Chunky era PS1/DualShock shoulder button (original 0.2.46). */
    private fun drawShoulder(canvas: Canvas, c: Control, s: Float) {
        val cx = dx(c.cx)
        val cy = dy(c.cy)
        val w = c.w * s
        val h = c.h * s * 1.18f
        val sink = if (c.pressed) 5f * s else 0f
        fillPaint.shader = null
        fillPaint.color = Color.argb(alpha(150), 0, 0, 0)
        canvas.drawPath(shoulderPath(cx, cy + 13f * s, w, h), fillPaint)
        fillPaint.color = if (c.pressed) Color.argb(alpha(225), 58, 68, 76)
        else Color.argb(alpha(215), 42, 50, 58)
        canvas.drawPath(shoulderPath(cx, cy + 9f * s, w, h), fillPaint)
        val cap = shoulderPath(cx, cy + sink, w, h)
        fillPaint.shader = LinearGradient(
            cx, cy - h / 2f, cx, cy + h / 2f,
            if (c.pressed) Color.argb(alpha(235), 150, 172, 184)
            else Color.argb(alpha(215), 118, 134, 146),
            if (c.pressed) Color.argb(alpha(235), 84, 102, 116)
            else Color.argb(alpha(215), 56, 68, 80),
            Shader.TileMode.CLAMP
        )
        canvas.drawPath(cap, fillPaint)
        fillPaint.shader = null
        canvas.drawPath(cap, linePaint)
        val oldStroke = linePaint.strokeWidth
        val oldColor = linePaint.color
        linePaint.color = Color.argb(alpha(190), 235, 245, 250)
        linePaint.strokeWidth = max(2f, 5f * s)
        linePaint.strokeCap = Paint.Cap.ROUND
        val shine = Path()
        shine.moveTo(cx - w * 0.38f, cy + sink - h * 0.30f)
        shine.quadTo(cx, cy + sink - h * 0.52f, cx + w * 0.38f, cy + sink - h * 0.30f)
        canvas.drawPath(shine, linePaint)
        linePaint.strokeWidth = oldStroke
        linePaint.color = oldColor
        labelPaint.textSize = 38f * s
        val baseline = cy + sink - (labelPaint.descent() + labelPaint.ascent()) / 2f + 4f * s
        labelPaint.color = Color.argb(alpha(180), 8, 12, 16)
        canvas.drawText(c.label, cx + 2f * s, baseline + 2f * s, labelPaint)
        labelPaint.color = Color.argb(
            alpha(255), Color.red(c.labelColor),
            Color.green(c.labelColor), Color.blue(c.labelColor)
        )
        canvas.drawText(c.label, cx, baseline, labelPaint)
    }

    private fun shoulderPath(cx: Float, cy: Float, w: Float, h: Float): Path {
        val l = cx - w / 2f
        val r = cx + w / 2f
        val t = cy - h / 2f
        val b = cy + h / 2f
        val rx = w * 0.10f
        val p = Path()
        p.moveTo(l + rx, b)
        p.lineTo(r - rx, b)
        p.quadTo(r, b, r, b - h * 0.28f)
        p.lineTo(r, t + h * 0.34f)
        p.quadTo(r, t + h * 0.10f, r - rx, t + h * 0.08f)
        p.quadTo(cx, t - h * 0.14f, l + rx, t + h * 0.08f)
        p.quadTo(l, t + h * 0.10f, l, t + h * 0.34f)
        p.lineTo(l, b - h * 0.28f)
        p.quadTo(l, b, l + rx, b)
        p.close()
        return p
    }

    /** Face glyphs, one bbox for all four (original 0.2.11). */
    private fun drawFaceGlyph(canvas: Canvas, c: Control, s: Float) {
        val cx = dx(c.cx)
        val cy = dy(c.cy)
        val g = 38f * s
        val half = g / 2f
        linePaint.color = Color.argb(
            alpha(255), Color.red(c.labelColor),
            Color.green(c.labelColor), Color.blue(c.labelColor)
        )
        val oldStroke = linePaint.strokeWidth
        linePaint.strokeWidth = max(2f, 3.6f * s)
        linePaint.strokeCap = Paint.Cap.ROUND
        when (c.id) {
            "circle" -> canvas.drawCircle(cx, cy, half, linePaint)
            "square" -> canvas.drawRect(cx - half, cy - half, cx + half, cy + half, linePaint)
            "triangle" -> {
                val tri = Path()
                tri.moveTo(cx, cy - half)
                tri.lineTo(cx + half, cy + half)
                tri.lineTo(cx - half, cy + half)
                tri.close()
                canvas.drawPath(tri, linePaint)
            }
            "cross" -> {
                canvas.drawLine(cx - half, cy - half, cx + half, cy + half, linePaint)
                canvas.drawLine(cx + half, cy - half, cx - half, cy + half, linePaint)
            }
            else -> drawLabel(canvas, c, 52f * s)
        }
        linePaint.strokeWidth = oldStroke
    }

    private fun drawLabel(canvas: Canvas, c: Control, textSize: Float) {
        labelPaint.textSize = textSize
        labelPaint.color = Color.argb(
            alpha(255), Color.red(c.labelColor),
            Color.green(c.labelColor), Color.blue(c.labelColor)
        )
        val baseline = dy(c.cy) - (labelPaint.descent() + labelPaint.ascent()) / 2f
        canvas.drawText(c.label, dx(c.cx), baseline, labelPaint)
    }

    private fun drawFeedback(canvas: Canvas) {
        if (feedbackX < 0 || System.currentTimeMillis() > feedbackUntilMs) return
        linePaint.color = Color.argb(200, 255, 225, 150)
        linePaint.strokeWidth = 4f
        canvas.drawCircle(feedbackX, feedbackY, 46f, linePaint)
        linePaint.strokeWidth = 3f
        postInvalidateDelayed(60)
    }

    private fun showFeedback(x: Float, y: Float) {
        feedbackX = x
        feedbackY = y
        feedbackUntilMs = System.currentTimeMillis() + 350
        invalidate()
    }

    private fun hitControl(deviceX: Float, deviceY: Float): Control? {
        for (c in controls) {
            val s = controlScale(c)
            val cx = dx(c.cx)
            val cy = dy(c.cy)
            if (c.kind == Kind.PILL) {
                if (abs(deviceX - cx) <= c.w * s / 2 && abs(deviceY - cy) <= c.h * s / 2) return c
            } else {
                val rr = c.r * s * 1.15f
                val ddx = deviceX - cx
                val ddy = deviceY - cy
                if (ddx * ddx + ddy * ddy <= rr * rr) return c
            }
        }
        return null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val index = event.actionIndex
        val pointerId = event.getPointerId(index)
        return when (action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
                onPointerDown(event, index, pointerId)
            MotionEvent.ACTION_MOVE -> onMove(event)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP ->
                onPointerUp(event, index, pointerId)
            MotionEvent.ACTION_CANCEL -> {
                releaseAll()
                true
            }
            else -> false
        }
    }

    private fun onPointerDown(event: MotionEvent, index: Int, pointerId: Int): Boolean {
        val x = event.getX(index)
        val y = event.getY(index)
        pointerPos[pointerId] = floatArrayOf(x, y)
        if (zoomPinch) return true

        if (plateGesturesEnabled && platePointerId >= 0 &&
            (plateRegion == REGION_SCREEN || plateRegion == REGION_CABINET ||
                plateRegion == REGION_CABINET_SIDE) && activePointers.isEmpty()
        ) {
            val first = pointerPos[platePointerId]
            if (first != null) {
                zoomPinch = true
                zoomPinchFired = false
                zoomPointerA = platePointerId
                zoomPointerB = pointerId
                zoomStartDist = max(1f, distance(first[0], first[1], x, y))
                return true
            }
        }

        if (controlsActive()) {
            val hit = hitControl(x, y)
            if (hit != null) {
                platePointerId = -1
                plateRegion = REGION_NONE
                activePointers[pointerId] = hit
                hit.pressed = true
                if (!editMode) latchedMask = latchedMask or bitFor(hit.id)
                if (editMode) {
                    beginEditGesture(hit, pointerId, x, y)
                } else {
                    updateStick(hit, x, y)
                    // Platform tap feedback (Haptics.java not ported).
                    performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                }
                invalidate()
                return true
            }
        }
        if (!plateGesturesEnabled) return editMode
        if (platePointerId >= 0) return true

        if (videoMode && framingEdit && !framingLocked) {
            platePointerId = pointerId
            plateRegion = REGION_SCREEN
            plateDownX = x
            plateDownY = y
            lastPanX = x
            lastPanY = y
            plateDownMs = System.currentTimeMillis()
            return true
        }

        val layout = transform()
        var region = REGION_NONE
        if (layout.hitsScreen(x, y)) region = REGION_SCREEN
        else if (layout.hitsCabinetSideColumn(x, y)) region = REGION_CABINET_SIDE
        else if (layout.hitsTvCabinet(x, y)) region = REGION_CABINET
        else if (!editMode && menuShortcutsEnabled && layout.hitsConsoleLid(x, y)) region = REGION_LID
        else if (!editMode && menuShortcutsEnabled && layout.hitsCaseStack(x, y)) region = REGION_CASES
        else if (!editMode && menuShortcutsEnabled && layout.hitsLamp(x, y)) region = REGION_LAMP
        if (region == REGION_NONE) return editMode
        platePointerId = pointerId
        plateRegion = region
        plateDownX = x
        plateDownY = y
        lastPanX = x
        lastPanY = y
        plateDownMs = System.currentTimeMillis()
        return true
    }

    private fun cancelZoomAnim() {
        zoomAnim?.let { handler.removeCallbacks(it) }
        zoomAnim = null
        zoomAnimating = false
    }

    /** Animate to a zoom PRESET (room / TV prominent), original
     *  820ms easeInOutQuint dolly with head-settle sway folded
     *  into the milli frames Laghu receives (cmd 44), settling
     *  with cmd 43. Prominent milli per room from brain:
     *  bedroom 1450, den 2030. */
    fun animateZoomPreset(prominent: Boolean) {
        zoomProminent = prominent
        val targetMilli = if (prominent) {
            if (roomIndex == PlateLayoutPort.ROOM_BASEMENT_DEN) 2030 else 1450
        } else 1000
        animateZoom(targetMilli, prominent)
    }

    private fun animateZoom(targetMilli: Int, prominent: Boolean) {
        cancelZoomAnim()
        val from = zoomMilli.toFloat()
        val target = targetMilli.toFloat()
        val startMs = System.currentTimeMillis()
        zoomAnimating = true
        val anim = object : Runnable {
            override fun run() {
                val travel = abs(target - from) / 1000f
                val durationMs = max(500f, min(1150f, 820f * sqrt(travel / 0.45f)))
                val t = min(1f, (System.currentTimeMillis() - startMs) / durationMs)
                val eased = if (t < 0.5f) 16f * t * t * t * t * t
                else 1f - (-2f * t + 2f).toDouble().pow(5.0).toFloat() / 2f
                var milli = from + (target - from) * eased
                val swayPhase = max(0f, (t - 0.6f) / 0.4f)
                val swayAmp = sin(swayPhase * Math.PI).toFloat() * (1f - swayPhase) * 1.6f
                milli += swayAmp * sin(swayPhase * Math.PI * 2.0).toFloat()
                zoomMilli = milli.roundToInt()
                listener?.onZoomMilli(zoomMilli)
                invalidate()
                if (t < 1f) {
                    handler.postDelayed(this, 16)
                } else {
                    zoomAnim = null
                    zoomAnimating = false
                    zoomMilli = targetMilli
                    listener?.onZoomSettled(prominent)
                }
            }
        }
        zoomAnim = anim
        handler.post(anim)
    }

    private fun beginEditGesture(hit: Control, pointerId: Int, x: Float, y: Float) {
        selectedControl = hit
        listener?.onEditSelectionChanged()
        if (dragControl != null) return
        dragControl = hit
        dragPointerId = pointerId
        dragMembers = unitMembers(hit)
        dragStartPos = snapshotPos(dragMembers!!)
        dragStartMockX = toMockX(x)
        dragStartMockY = toMockY(y)
    }

    private fun countHolders(c: Control): Int {
        var n = 0
        for (v in activePointers.values) if (v === c) n++
        return n
    }

    private fun onMove(event: MotionEvent): Boolean {
        if (videoMode && framingEdit && !framingLocked && !zoomPinch &&
            platePointerId >= 0 &&
            (plateRegion == REGION_SCREEN || plateRegion == REGION_CABINET ||
                plateRegion == REGION_CABINET_SIDE)
        ) {
            for (i in 0 until event.pointerCount) {
                if (event.getPointerId(i) == platePointerId) {
                    val x = event.getX(i)
                    val y = event.getY(i)
                    val layout = transform()
                    val room = layout.room
                    val apW = (room.scrX1 - room.scrX0) * plateW / room.plateW *
                        max(width / 360f, height / 203f)
                    val apH = (room.scrY1 - room.scrY0) * plateH / room.plateH *
                        max(width / 360f, height / 203f)
                    if (apW > 0 && apH > 0) {
                        listener?.onVideoPan((x - lastPanX) / apW, (y - lastPanY) / apH)
                    }
                    lastPanX = x
                    lastPanY = y
                    pointerPos[platePointerId] = floatArrayOf(x, y)
                    return true
                }
            }
        }
        if (zoomPinch) {
            var a: FloatArray? = null
            var b: FloatArray? = null
            for (i in 0 until event.pointerCount) {
                val pid = event.getPointerId(i)
                pointerPos[pid] = floatArrayOf(event.getX(i), event.getY(i))
                if (pid == zoomPointerA) a = pointerPos[pid]
                if (pid == zoomPointerB) b = pointerPos[pid]
            }
            if (a != null && b != null && videoMode && framingEdit && !framingLocked) {
                val dist = max(1f, distance(a[0], a[1], b[0], b[1]))
                listener?.onVideoPinch(dist / zoomStartDist)
                zoomStartDist = dist
                return true
            }
            if (a != null && b != null && !zoomPinchFired) {
                val ratio = distance(a[0], a[1], b[0], b[1]) / zoomStartDist
                if (ratio > 1.18f && !zoomProminent) {
                    zoomPinchFired = true
                    animateZoomPreset(true)
                } else if (ratio < 0.85f && zoomProminent) {
                    zoomPinchFired = true
                    animateZoomPreset(false)
                }
            }
            return true
        }
        var handled = false
        for (i in 0 until event.pointerCount) {
            val pid = event.getPointerId(i)
            val x = event.getX(i)
            val y = event.getY(i)
            pointerPos[pid] = floatArrayOf(x, y)
            var c = activePointers[pid] ?: continue
            handled = true
            if (!editMode) {
                if (c.kind == Kind.BUTTON || c.kind == Kind.PILL) {
                    val hit = hitControl(x, y)
                    if (hit != null && hit !== c &&
                        (hit.kind == Kind.BUTTON || hit.kind == Kind.PILL)
                    ) {
                        if (!activePointers.containsValue(c) || countHolders(c) <= 1) {
                            c.pressed = false
                        }
                        activePointers[pid] = hit
                        hit.pressed = true
                        latchedMask = latchedMask or bitFor(hit.id)
                        performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                        c = hit
                    }
                }
                updateStick(c, x, y)
            }
        }
        val members = dragMembers
        val starts = dragStartPos
        if (editMode && dragControl != null && members != null && starts != null) {
            val p = pointerPos[dragPointerId]
            if (p != null && activePointers.containsKey(dragPointerId)) {
                var deltaX = toMockX(p[0]) - dragStartMockX
                var deltaY = toMockY(p[1]) - dragStartMockY
                if (snapToGrid) {
                    val anchor = members.indexOf(dragControl)
                    deltaX = snapMock(starts[anchor][0] + deltaX) - starts[anchor][0]
                    deltaY = snapMock(starts[anchor][1] + deltaY) - starts[anchor][1]
                }
                for (start in starts) {
                    deltaX = clamp(deltaX, -start[0], MOCK_W - start[0])
                    deltaY = clamp(deltaY, -start[1], MOCK_H - start[1])
                }
                for (i in members.indices) {
                    members[i].cx = starts[i][0] + deltaX
                    members[i].cy = starts[i][1] + deltaY
                }
            }
        }
        if (handled) invalidate()
        return handled
    }

    private fun onPointerUp(event: MotionEvent, index: Int, pointerId: Int): Boolean {
        val upX = event.getX(index)
        val upY = event.getY(index)
        pointerPos.remove(pointerId)
        if (zoomPinch && (pointerId == zoomPointerA || pointerId == zoomPointerB)) {
            zoomPinch = false
            platePointerId = if (pointerId == zoomPointerA) zoomPointerB else zoomPointerA
            plateRegion = REGION_NONE
            zoomPointerA = -1
            zoomPointerB = -1
            invalidate()
            return true
        }
        if (pointerId == platePointerId) {
            val region = plateRegion
            platePointerId = -1
            plateRegion = REGION_NONE
            val slop = 24f * resources.displayMetrics.density
            val dxSwipe = upX - plateDownX
            val dySwipe = upY - plateDownY
            val swipeMin = 64f * resources.displayMetrics.density
            if (region == REGION_CABINET_SIDE && !editMode && !framingEdit &&
                plateGesturesEnabled && abs(dySwipe) >= swipeMin &&
                abs(dySwipe) > 1.8f * abs(dxSwipe) &&
                System.currentTimeMillis() - plateDownMs < 800
            ) {
                listener?.onChannelSwipe(if (dySwipe < 0) 1 else -1)
                return true
            }
            val tap = region != REGION_NONE &&
                System.currentTimeMillis() - plateDownMs < 450 &&
                distance(upX, upY, plateDownX, plateDownY) < slop
            if (tap && plateGesturesEnabled) {
                when {
                    region == REGION_LID && menuShortcutsEnabled -> {
                        showFeedback(upX, upY)
                        listener?.onConsoleLidTapped()
                    }
                    region == REGION_CASES && menuShortcutsEnabled -> {
                        showFeedback(upX, upY)
                        listener?.onCaseStackTapped()
                    }
                    region == REGION_LAMP && menuShortcutsEnabled -> {
                        showFeedback(upX, upY)
                        listener?.onLampTapped()
                    }
                    region == REGION_SCREEN && !editMode -> listener?.onScreenTapped()
                }
            }
            return true
        }
        val c = activePointers.remove(pointerId)
        if (pointerId == dragPointerId) {
            dragControl = null
            dragMembers = null
            dragPointerId = -1
        }
        if (c != null) {
            if (activePointers.containsValue(c)) {
                invalidate()
                return true
            }
            c.pressed = false
            c.stickDx = 0f
            c.stickDy = 0f
            if (editMode) saveLayout()
            invalidate()
            return true
        }
        return editMode
    }

    private fun updateStick(c: Control, deviceX: Float, deviceY: Float) {
        if (c.kind != Kind.STICK && c.kind != Kind.DPAD) return
        val s = controlScale(c)
        var vx = (deviceX - dx(c.cx)) / (c.r * s)
        var vy = (deviceY - dy(c.cy)) / (c.r * s)
        val len = sqrt(vx * vx + vy * vy)
        if (len > 1f) {
            vx /= len
            vy /= len
        }
        c.stickDx = vx
        c.stickDy = vy
        if (!editMode && c.pressed && c.kind == Kind.DPAD) {
            var m = 0
            if (vy < -0.30f) m = m or 1
            if (vy > 0.30f) m = m or 2
            if (vx < -0.30f) m = m or 4
            if (vx > 0.30f) m = m or 8
            prevDpadMask = m
            if (m and 1 != 0) latchedMask = latchedMask or (1 shl 4)
            if (m and 2 != 0) latchedMask = latchedMask or (1 shl 5)
            if (m and 4 != 0) latchedMask = latchedMask or (1 shl 6)
            if (m and 8 != 0) latchedMask = latchedMask or (1 shl 7)
        }
    }

    /** Libretro input export, retained verbatim; no engine
     *  consumer in 0.6.0 (disc stub, Phase 2 labelled). */
    fun joypadMask(): Int {
        if (!controlsActive() || editMode) {
            latchedMask = 0
            return 0
        }
        var mask = latchedMask
        latchedMask = 0
        for (c in controls) {
            if (!c.pressed) continue
            when (c.id) {
                "cross" -> mask = mask or (1 shl 0)
                "square" -> mask = mask or (1 shl 1)
                "select" -> mask = mask or (1 shl 2)
                "start" -> mask = mask or (1 shl 3)
                "circle" -> mask = mask or (1 shl 8)
                "triangle" -> mask = mask or (1 shl 9)
                "l1" -> mask = mask or (1 shl 10)
                "r1" -> mask = mask or (1 shl 11)
                "l2" -> mask = mask or (1 shl 12)
                "r2" -> mask = mask or (1 shl 13)
                "dpad" -> {
                    if (c.stickDy < -0.30f) mask = mask or (1 shl 4)
                    if (c.stickDy > 0.30f) mask = mask or (1 shl 5)
                    if (c.stickDx < -0.30f) mask = mask or (1 shl 6)
                    if (c.stickDx > 0.30f) mask = mask or (1 shl 7)
                }
                "lstick" -> if (abs(c.stickDx) < 0.22f && abs(c.stickDy) < 0.22f) mask = mask or (1 shl 14)
                "rstick" -> if (abs(c.stickDx) < 0.22f && abs(c.stickDy) < 0.22f) mask = mask or (1 shl 15)
            }
        }
        return mask
    }

    fun stickAxis(id: String, xAxis: Boolean): Int {
        if (!controlsActive() || editMode) return 0
        for (c in controls) {
            if (c.id == id) {
                val v = if (xAxis) c.stickDx else c.stickDy
                val mag = abs(v)
                if (mag < 0.15f) return 0
                val scaled = (mag - 0.15f) / 0.85f
                return (Math.signum(v) * scaled * 32767f).roundToInt()
            }
        }
        return 0
    }

    companion object {
        private const val MOCK_W = 2400f
        private const val MOCK_H = 1080f
        private const val LAYOUT_PREFS = "channel3l-touchlayout"
        private const val REGION_NONE = 0
        private const val REGION_LID = 1
        private const val REGION_CASES = 2
        private const val REGION_SCREEN = 3
        private const val REGION_CABINET = 4
        private const val REGION_CABINET_SIDE = 5
        private const val REGION_LAMP = 6

        private fun groupOf(id: String): String = when (id) {
            "triangle", "circle", "cross", "square" -> "face"
            "l1", "l2" -> "lshoulder"
            "r1", "r2" -> "rshoulder"
            "select", "start" -> "selstart"
            else -> id
        }

        private fun snapshotPos(members: List<Control>): Array<FloatArray> =
            Array(members.size) { i -> floatArrayOf(members[i].cx, members[i].cy) }

        private fun bitFor(id: String): Int = when (id) {
            "cross" -> 1 shl 0
            "square" -> 1 shl 1
            "select" -> 1 shl 2
            "start" -> 1 shl 3
            "circle" -> 1 shl 8
            "triangle" -> 1 shl 9
            "l1" -> 1 shl 10
            "r1" -> 1 shl 11
            "l2" -> 1 shl 12
            "r2" -> 1 shl 13
            else -> 0
        }

        private fun distance(x0: Float, y0: Float, x1: Float, y1: Float): Float {
            val ddx = x1 - x0
            val ddy = y1 - y0
            return sqrt(ddx * ddx + ddy * ddy)
        }

        private fun clamp(v: Float, lo: Float, hi: Float): Float =
            max(lo, min(hi, v))
    }
}
