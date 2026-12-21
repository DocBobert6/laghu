package app.channel3l

import android.graphics.RectF
import kotlin.math.max
import kotlin.math.min

// Direct port of original Channel 3 PlateLayout.java +
// ChannelNum.java (0.2.49 source): room plate geometry,
// hotspot regions and decimal channel numbers, values
// verbatim. Adaptation: Laghu owns plate/aperture geometry
// in its logical 360x203 cover canvas (brain validateSettings,
// PlateLayout.compute adapted there) and pushes plateX/Y/W/H
// in the ui| snapshot; this port maps device px -> logical
// canvas -> plate coordinates and runs the original region
// hit-tests in plate space. ChannelNum here only parses /
// formats dialog text; assignment policy stays in Laghu.
object PlateLayoutPort {
    class Room(
        val name: String,
        val plateAsset: String,
        val maskAsset: String,
        val plateW: Float, val plateH: Float,
        val tvX0: Float, val tvY0: Float, val tvX1: Float, val tvY1: Float,
        val scrX0: Float, val scrY0: Float, val scrX1: Float, val scrY1: Float,
        val consoleLid: RectF,
        val caseRegions: Array<RectF>
    ) {
        fun anchorX(): Float = (tvX0 + tvX1) / 2f
        fun anchorY(): Float = (tvY0 + tvY1) / 2f
    }

    const val ROOM_BEDROOM = 0
    const val ROOM_BASEMENT_DEN = 1
    val ROOM_NAMES = arrayOf("Bedroom", "Basement Den")

    val BEDROOM = Room(
        "Bedroom", "bedroom-plate.webp", "aperture-mask.png",
        2096f, 1184f,
        560f, 50f, 1480f, 710f,
        660f, 120f, 1380f, 660f,   // 720x540, exactly 4:3
        RectF(840f, 750f, 1200f, 840f),
        arrayOf(
            RectF(1280f, 750f, 1530f, 910f),
            RectF(900f, 920f, 1260f, 1090f),
            RectF(1280f, 920f, 1530f, 1090f),
            RectF(30f, 920f, 380f, 1184f),
            RectF(0f, 470f, 480f, 670f)
        )
    )

    // Basement Den: cabinet outer box as approved, inner
    // bezel widened to 464x348 = exactly 4:3.
    val BASEMENT_DEN = Room(
        "Basement Den", "basement-den-plate.webp",
        "aperture-mask-den.png",
        2048f, 1152f,
        688f, 133f, 1344f, 576f,
        784f, 177f, 1248f, 525f,   // 464x348, exactly 4:3
        RectF(845f, 648f, 1130f, 728f),
        arrayOf(
            RectF(1130f, 645f, 1265f, 725f),
            RectF(920f, 740f, 1420f, 860f),
            RectF(760f, 900f, 1240f, 1030f),
            RectF(250f, 990f, 430f, 1060f),
            RectF(340f, 490f, 500f, 545f)
        )
    )

    fun room(index: Int): Room =
        if (index == ROOM_BASEMENT_DEN) BASEMENT_DEN else BEDROOM

    // Legacy bedroom constants (kept for existing callers).
    const val PLATE_W = 2096f
    const val PLATE_H = 1184f
    const val TV_X0 = 560f
    const val TV_Y0 = 50f
    const val TV_X1 = 1480f
    const val TV_Y1 = 710f
    const val SCR_X0 = 660f
    const val SCR_Y0 = 120f
    const val SCR_X1 = 1380f
    const val SCR_Y1 = 660f
    const val ANCHOR_X = (TV_X0 + TV_X1) / 2f // 1020
    const val ANCHOR_Y = (TV_Y0 + TV_Y1) / 2f // 380
    const val ZOOM_MIN = 1.0f
    const val ZOOM_MAX = 1.45f // bedroom reference
    /** Bedroom reference framing: cabinet fills frame height, centred. */
    const val ZOOM_REFERENCE = 1.45f

    fun clampZoom(zoom: Float): Float = clampZoom(zoom, ZOOM_MAX)

    fun clampZoom(zoom: Float, zoomMax: Float): Float =
        max(ZOOM_MIN, min(max(ZOOM_MIN, zoomMax), zoom))

    /** Largest focus zoom where the whole TV cabinet fits the frame
     *  with marginFracH of frame height clear top AND bottom. */
    fun focusZoomTarget(room: Room, viewW: Int, viewH: Int, marginFracH: Float): Float {
        if (viewW <= 0 || viewH <= 0) return ZOOM_REFERENCE
        val cover = max(viewW / room.plateW, viewH / room.plateH)
        val fitH = (viewH * (1f - 2f * marginFracH)) / (room.tvY1 - room.tvY0)
        val fitW = (viewW * (1f - 2f * marginFracH)) / (room.tvX1 - room.tvX0)
        val zoom = min(fitH, fitW) / cover
        return max(ZOOM_MIN, zoom)
    }

    /** Focus-zoom preset target for a room/flavour. marginFracH < 0
     *  means phone: bedroom legacy 1.45, den computed fit. */
    fun zoomTargetFor(room: Room, viewW: Int, viewH: Int, marginFracH: Float): Float {
        if (marginFracH < 0f && room === BEDROOM) return ZOOM_REFERENCE
        return focusZoomTarget(room, viewW, viewH, if (marginFracH < 0f) 0.012f else marginFracH)
    }

    // ---- logical-canvas transform (adapted seam) ----
    // Laghu canvas: logical 360x203, cover scale
    // max(w/360, h/203), centred. Snapshot plate rect is in
    // logical units. Device -> logical -> plate.
    class Transform(
        val room: Room,
        val viewW: Int, val viewH: Int,
        val plateX: Float, val plateY: Float,
        val plateW: Float, val plateH: Float
    ) {
        private fun coverScale(): Float =
            max(viewW / 360f, viewH / 203f)

        fun deviceToLogicalX(deviceX: Float): Float {
            val s = coverScale()
            return (deviceX - (viewW - 360f * s) / 2f) / s
        }

        fun deviceToLogicalY(deviceY: Float): Float {
            val s = coverScale()
            return (deviceY - (viewH - 203f * s) / 2f) / s
        }

        fun logicalToDeviceX(logicalX: Float): Float {
            val s = coverScale()
            return (viewW - 360f * s) / 2f + logicalX * s
        }

        fun logicalToDeviceY(logicalY: Float): Float {
            val s = coverScale()
            return (viewH - 203f * s) / 2f + logicalY * s
        }

        fun deviceToPlateX(deviceX: Float): Float =
            (deviceToLogicalX(deviceX) - plateX) * room.plateW / plateW

        fun deviceToPlateY(deviceY: Float): Float =
            (deviceToLogicalY(deviceY) - plateY) * room.plateH / plateH

        /** Whole TV cabinet (bezel + aperture) hit-test. */
        fun hitsTvCabinet(deviceX: Float, deviceY: Float): Boolean {
            val px = deviceToPlateX(deviceX)
            val py = deviceToPlateY(deviceY)
            return px >= room.tvX0 && px <= room.tvX1 &&
                py >= room.tvY0 && py <= room.tvY1
        }

        /** Cabinet side columns (0.2.46): the cabinet strips
         *  left and right of the display, full cabinet height
         *  — Bedroom plate x 560-660 and 1380-1480, Basement
         *  Den x 688-784 and 1248-1344. These are the ONLY
         *  phone channel-swipe zones; the tube screen itself
         *  never surfs. */
        fun hitsCabinetSideColumn(deviceX: Float, deviceY: Float): Boolean {
            val px = deviceToPlateX(deviceX)
            val py = deviceToPlateY(deviceY)
            if (py < room.tvY0 || py > room.tvY1) return false
            return (px >= room.tvX0 && px < room.scrX0) ||
                (px > room.scrX1 && px <= room.tvX1)
        }

        /** TV screen region: no-game power tap / pinch anchor. */
        fun hitsScreen(deviceX: Float, deviceY: Float): Boolean {
            val px = deviceToPlateX(deviceX)
            val py = deviceToPlateY(deviceY)
            return px >= room.scrX0 && px <= room.scrX1 &&
                py >= room.scrY0 && py <= room.scrY1
        }

        fun hitsConsoleLid(deviceX: Float, deviceY: Float): Boolean =
            room.consoleLid.contains(deviceToPlateX(deviceX), deviceToPlateY(deviceY))

        fun hitsCaseStack(deviceX: Float, deviceY: Float): Boolean {
            val px = deviceToPlateX(deviceX)
            val py = deviceToPlateY(deviceY)
            for (r in room.caseRegions) {
                if (r.contains(px, py)) return true
            }
            return false
        }

        /** Lamp region (labelled shortcut, not in original
         *  PlateLayout: room choice lives in Settings there;
         *  brief 0.6.0 keeps lamp = room toggle). Bedroom
         *  floor lamp left of TV; den tall lamp top-right. */
        fun hitsLamp(deviceX: Float, deviceY: Float): Boolean {
            val px = deviceToPlateX(deviceX)
            val py = deviceToPlateY(deviceY)
            return if (room === BASEMENT_DEN) {
                px in 300f..560f && py in 200f..640f
            } else {
                px in 380f..560f && py in 260f..760f
            }
        }
    }
}

// Decimal channel numbers (0.2.46, Robert): integer TENTHS
// (330 = CH 33, 331 = CH 33.1, 30 = CH 3 home). Host copy
// parses/formats dialog text only; Laghu brain owns
// assignment, uniqueness and surf policy.
object ChannelNumPort {
    const val HOME = 30
    const val MIN = 40
    const val MAX = 999

    /** Exact display, trailing zero trimmed: 330 -> "33",
     *  331 -> "33.1", 30 -> "3". Never "33.0". */
    fun format(tenths: Int): String {
        val whole = tenths / 10
        val frac = tenths % 10
        return if (frac == 0) whole.toString() else "$whole.$frac"
    }

    /** "CH 33" / "CH 33.1" / "CH 3". */
    fun label(tenths: Int): String = "CH " + format(tenths)

    /** CH 3 and every 3.x belong to the console. */
    fun isReserved(tenths: Int): Boolean = tenths in 30..39

    fun isAssignable(tenths: Int): Boolean = tenths in MIN..MAX

    /** Parse user text to tenths, or -1 when the format is
     *  wrong. Accepts "33", "33.1", "33.0", optional leading
     *  "CH", surrounding spaces. One decimal digit only. */
    fun parse(text: String?): Int {
        if (text == null) return -1
        var s = text.trim()
        if (s.length >= 2 &&
            (s[0] == 'C' || s[0] == 'c') &&
            (s[1] == 'H' || s[1] == 'h')
        ) {
            s = s.substring(2).trim()
        }
        val dot = s.indexOf('.')
        val wholePart = if (dot < 0) s else s.substring(0, dot)
        val fracPart = if (dot < 0) "" else s.substring(dot + 1)
        if (wholePart.isEmpty() || wholePart.length > 2) return -1
        if (dot >= 0 && fracPart.length != 1) return -1
        for (c in wholePart) if (c < '0' || c > '9') return -1
        var frac = 0
        if (dot >= 0) {
            val c = fracPart[0]
            if (c < '0' || c > '9') return -1
            frac = c - '0'
        }
        return wholePart.toInt() * 10 + frac
    }

    fun validationMessage(tenths: Int): String? {
        if (isReserved(tenths)) {
            return label(tenths) + " is reserved for the " +
                "console — CH 3 and every 3.x stay with " +
                "the game. Pick a channel from 4 to 99.9, " +
                "like 33 or 33.1."
        }
        if (!isAssignable(tenths)) {
            return "Channel must be from 4 to 99.9 " +
                "(CH 3 and every 3.x are reserved), " +
                "like 33 or 33.1."
        }
        return null
    }

    fun formatMessage(): String =
        "Enter a channel like 33 or 33.1 — a whole " +
            "number from 4 to 99, with an optional single " +
            "decimal (CH 3 and every 3.x are reserved)."
}
