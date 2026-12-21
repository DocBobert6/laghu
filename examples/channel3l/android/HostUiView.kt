package app.channel3l

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import kotlin.math.abs

// Channel 3L hybrid UI (Robert 2026-12-21): original Channel 3
// UI ported into the host — Sony WEGA OSD + PS1 BIOS hybrid
// theme from original Osd.java (translucent teal-black panel
// ~88%, pale-yellow selection text with thin left bar, nearly
// square corners, segmented slider bars), shelf/library,
// channels with decimal subchannels, settings rail incl.
// Channels + Diagnostics/Developer section, green OSD only,
// compact video OSD, touch controls only in game, cabinet-
// side swipe surf (pad underneath). Laghu is the brain:
// this view only renders the ui| snapshot Laghu pushes and
// sends uicmd=<code> arg=<n> batches back. Disc = labelled
// stub, controls shown only while a game stub is loaded.
object HybridUi {
    @Volatile var snapshot: String = ""
    @Volatile var view: HostUiView? = null
    fun update(s: String) {
        snapshot = s
        val v = view ?: return
        Handler(Looper.getMainLooper()).post { v.invalidate() }
    }
}

class HostUiView(context: Context, label: String, private val send: (String) -> Unit) : View(context) {
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    private data class Btn(val r: RectF, val label: String, val cmd: Int, val arg: Int, val sel: Boolean = false)
    private val btns = mutableListOf<Btn>()
    private var section = "Picture"
    private var scroll = 0f
    private var downX = 0f; private var downY = 0f; private var downT = 0L; private var lastY = 0f

    init {
        contentDescription = label
        HybridUi.view = this
        isClickable = false
    }

    private fun fields(): Map<String, String> {
        val first = HybridUi.snapshot.lineSequence().firstOrNull() ?: return emptyMap()
        return first.removePrefix("ui|").split(";").mapNotNull {
            val i = it.indexOf('='); if (i < 0) null else it.substring(0, i) to it.substring(i + 1)
        }.toMap()
    }
    private fun lines(tag: String): List<List<String>> =
        HybridUi.snapshot.lineSequence().filter { it.startsWith("$tag|") }.map { it.split("|") }.toList()

    private fun panelOpen(f: Map<String, String>): Boolean =
        f["power"] == "true" && f["screen"] in listOf("library", "channels", "settings")

    override fun onTouchEvent(e: MotionEvent): Boolean {
        val f = fields()
        val active = panelOpen(f) || f["game"] == "true" ||
            (f["producer"] == "3" && f["play"] != "true" && f["power"] == "true")
        if (!active) return false // room gestures fall to pad: hotspots/swipe/pinch
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> { downX = e.x; downY = e.y; lastY = e.y; downT = e.eventTime; return true }
            MotionEvent.ACTION_MOVE -> {
                if (panelOpen(f)) { scroll = (scroll + (lastY - e.y)).coerceAtLeast(0f); invalidate() }
                lastY = e.y; return true
            }
            MotionEvent.ACTION_UP -> {
                if (e.eventTime - downT < 400 && abs(e.x - downX) < 24 && abs(e.y - downY) < 24) {
                    val b = btns.lastOrNull { it.r.contains(e.x, e.y) }
                    if (b != null) {
                        if (b.cmd == -1) { section = b.label; scroll = 0f; invalidate() }
                        else send("uicmd=${b.cmd} arg=${b.arg} ended=1")
                    }
                }
                return true
            }
        }
        return true
    }

    private fun dp(v: Float) = v * resources.displayMetrics.density
    private fun text(c: Canvas, s: String, x: Float, y: Float, size: Float, color: Int, bold: Boolean = false) {
        p.color = color; p.textSize = dp(size); p.typeface = Typeface.create("sans-serif-condensed", if (bold) Typeface.BOLD else Typeface.NORMAL)
        p.style = Paint.Style.FILL; c.drawText(s, x, y, p)
    }
    private fun btn(c: Canvas, x: Float, y: Float, w: Float, h: Float, label: String, cmd: Int, arg: Int, sel: Boolean = false) {
        val r = RectF(x, y, x + w, y + h); btns.add(Btn(r, label, cmd, arg, sel))
        p.style = Paint.Style.FILL; p.color = if (sel) Color.argb(90, 128, 144, 136) else Color.argb(42, 116, 136, 132)
        c.drawRoundRect(r, dp(4f), dp(4f), p)
        if (sel) { p.color = Color.rgb(230, 194, 92); c.drawRect(x, y, x + dp(3f), y + h, p) }
        p.color = Color.argb(120, 72, 90, 92); p.style = Paint.Style.STROKE; p.strokeWidth = 1f
        c.drawRoundRect(r, dp(4f), dp(4f), p); p.style = Paint.Style.FILL
        text(c, label, x + dp(8f), y + h * 0.68f, 13f, if (sel) Color.rgb(230, 194, 92) else Color.rgb(220, 224, 218))
    }
    private fun panel(c: Canvas, x: Float, y: Float, w: Float, h: Float, title: String) {
        val r = RectF(x, y, x + w, y + h)
        p.style = Paint.Style.FILL; p.color = Color.argb(224, 13, 22, 24); c.drawRoundRect(r, dp(4f), dp(4f), p)
        p.color = Color.rgb(72, 90, 92); p.style = Paint.Style.STROKE; c.drawRoundRect(r, dp(4f), dp(4f), p); p.style = Paint.Style.FILL
        p.color = Color.argb(60, 0, 0, 0)
        var ly = y + dp(6f); while (ly < y + h) { c.drawRect(x, ly, x + w, ly + 1f, p); ly += dp(4f) }
        text(c, title, x + dp(14f), y + dp(26f), 17f, Color.rgb(126, 224, 140), true)
    }
    private fun wrap(c: Canvas, s: String, x: Float, y: Float, maxChars: Int, size: Float, color: Int): Float {
        var yy = y; var rest = s
        while (rest.isNotEmpty()) { val take = rest.take(maxChars); text(c, take, x, yy, size, color); rest = rest.drop(maxChars); yy += dp(size + 5) }
        return yy
    }

    override fun onDraw(c: Canvas) {
        super.onDraw(c); btns.clear()
        val f = fields(); if (f.isEmpty()) return
        val W = width.toFloat(); val H = height.toFloat()
        if (f["game"] == "true") { drawGame(c, f, W, H); return }
        if (panelOpen(f)) {
            when (f["screen"]) {
                "library" -> drawLibrary(c, f, W, H)
                "channels" -> drawChannels(c, f, W, H)
                else -> drawSettings(c, f, W, H)
            }
            return
        }
        if (f["producer"] == "3" && f["play"] != "true" && f["power"] == "true") {
            // Compact video OSD: one pill, green readout.
            val w = dp(430f); val x = (W - w) / 2; val y = H - dp(64f)
            panel(c, x, y, w, dp(52f), f["short"] ?: "")
            btn(c, x + dp(150f), y + dp(10f), dp(64f), dp(32f), "|< Prev", 7, 0)
            btn(c, x + dp(220f), y + dp(10f), dp(80f), dp(32f), "Play", 6, 0, true)
            btn(c, x + dp(306f), y + dp(10f), dp(64f), dp(32f), "Next >|", 8, 0)
            btn(c, x + dp(376f), y + dp(10f), dp(48f), dp(32f), "Poll", 9, 0)
        }
    }

    private fun drawLibrary(c: Canvas, f: Map<String, String>, W: Float, H: Float) {
        val x = W * 0.06f; val y = H * 0.07f; val w = W * 0.88f; val h = H * 0.86f
        panel(c, x, y, w, h, "LIBRARY  -  ${f["osd"] ?: ""}")
        btn(c, x + w - dp(84f), y + dp(10f), dp(72f), dp(32f), "Close", 1, 0)
        btn(c, x + dp(14f), y + dp(40f), dp(110f), dp(32f), "Grant folder", 11, 0)
        btn(c, x + dp(130f), y + dp(40f), dp(90f), dp(32f), "Scan", 12, 0)
        btn(c, x + dp(226f), y + dp(40f), dp(120f), dp(32f), "Kind: ${f["kind"]}", 17, 0)
        btn(c, x + dp(352f), y + dp(40f), dp(90f), dp(32f), "Sort ${f["sort"]}", 18, 0)
        btn(c, x + dp(448f), y + dp(40f), dp(110f), dp(32f), "Favs only", 19, 0, f["favOnly"] == "true")
        text(c, f["status"] ?: "", x + dp(14f), y + dp(92f), 12f, Color.rgb(146, 156, 152))
        val entries = lines("E"); val sel = f["sel"]?.toIntOrNull() ?: 0
        val cols = 4; val cw = (w - dp(28f)) / cols; val chh = dp(74f)
        entries.forEachIndexed { i, e ->
            val cx = x + dp(14f) + (i % cols) * cw
            val cy = y + dp(104f) + (i / cols) * (chh + dp(8f)) - scroll
            if (cy + chh < y + dp(100f) || cy > y + h - dp(50f)) return@forEachIndexed
            val title = e.getOrElse(1) { "" }; val kind = e.getOrElse(2) { "" }
            btn(c, cx, cy, cw - dp(8f), chh, "", 41, i, i == sel)
            // Case spine art block + title, shelf style.
            p.color = when (kind) { "video" -> Color.rgb(38, 74, 84); "disc" -> Color.rgb(74, 58, 38); else -> Color.rgb(52, 52, 58) }
            c.drawRect(cx + dp(6f), cy + dp(6f), cx + dp(34f), cy + chh - dp(6f), p)
            text(c, kind.uppercase(), cx + dp(40f), cy + dp(20f), 10f, Color.rgb(126, 224, 140), true)
            wrap(c, title, cx + dp(40f), cy + dp(38f), 26, 12f, Color.rgb(220, 224, 218))
            if (e.getOrElse(4) { "" } == "true") text(c, "*", cx + cw - dp(24f), cy + dp(20f), 16f, Color.rgb(230, 194, 92), true)
        }
        if (entries.isEmpty()) text(c, "No catalogue yet - Grant folder, then Scan.", x + dp(14f), y + dp(130f), 14f, Color.rgb(220, 224, 218))
        val by = y + h - dp(44f)
        btn(c, x + dp(14f), by, dp(110f), dp(34f), "Play", 14, sel, true)
        btn(c, x + dp(130f), by, dp(130f), dp(34f), "Favourite", 15, sel)
        btn(c, x + dp(266f), by, dp(170f), dp(34f), "Add to playlist", 16, sel)
        btn(c, x + dp(442f), by, dp(120f), dp(34f), "Channels", 3, 0)
    }

    private fun drawChannels(c: Canvas, f: Map<String, String>, W: Float, H: Float) {
        val x = W * 0.06f; val y = H * 0.07f; val w = W * 0.88f; val h = H * 0.86f
        panel(c, x, y, w, h, "CHANNELS  -  swipe TV / cabinet side to surf")
        btn(c, x + w - dp(84f), y + dp(10f), dp(72f), dp(32f), "Close", 1, 0)
        val pls = lines("P"); val items = lines("I"); val plSel = f["plSel"]?.toIntOrNull() ?: 0
        text(c, "CH 3  home", x + dp(14f), y + dp(58f), 14f, Color.rgb(126, 224, 140), true)
        pls.forEachIndexed { i, pl ->
            val ry = y + dp(72f) + i * dp(42f) - scroll
            if (ry < y + dp(64f) || ry > y + h - dp(90f)) return@forEachIndexed
            btn(c, x + dp(14f), ry, w * 0.42f, dp(36f),
                "CH ${pl[1]}  ${pl[2]}  (${pl[3]} items${if (pl[4] == "true") ", shuffle" else ""})", 40, i, i == plSel)
        }
        val selPl = pls.getOrNull(plSel)
        if (selPl != null) {
            val ch = selPl[1]
            text(c, "Subchannels CH $ch.x", x + w * 0.48f, y + dp(58f), 14f, Color.rgb(126, 224, 140), true)
            items.filter { it[1] == ch }.forEachIndexed { j, it ->
                val ry = y + dp(72f) + j * dp(38f) - scroll
                if (ry < y + dp(64f) || ry > y + h - dp(90f)) return@forEachIndexed
                btn(c, x + w * 0.48f, ry, w * 0.48f, dp(32f), "CH $ch.${it[2].toIntOrNull()?.plus(1) ?: 1}  ${it[3]}", 25, it[2].toIntOrNull() ?: 0,
                    (selPl[6].toIntOrNull() ?: -1) == (it[2].toIntOrNull() ?: -2))
            }
        }
        val by = y + h - dp(44f)
        btn(c, x + dp(14f), by, dp(120f), dp(34f), "Create", 20, 0)
        btn(c, x + dp(140f), by, dp(110f), dp(34f), "Tune", 24, plSel, true)
        btn(c, x + dp(256f), by, dp(110f), dp(34f), "Shuffle", 22, plSel)
        btn(c, x + dp(372f), by, dp(110f), dp(34f), "Repeat", 23, plSel)
        btn(c, x + dp(488f), by, dp(110f), dp(34f), "Delete", 21, plSel)
        btn(c, x + dp(604f), by, dp(110f), dp(34f), "Library", 2, 0)
    }

    private fun drawSettings(c: Canvas, f: Map<String, String>, W: Float, H: Float) {
        val x = W * 0.06f; val y = H * 0.07f; val w = W * 0.88f; val h = H * 0.86f
        panel(c, x, y, w, h, "SETTINGS")
        btn(c, x + w - dp(84f), y + dp(10f), dp(72f), dp(32f), "Close", 1, 0)
        // Settings rail (original): Picture / Channels / System / Diagnostics
        listOf("Picture", "Channels", "System", "Diagnostics").forEachIndexed { i, s ->
            btn(c, x + dp(14f), y + dp(52f) + i * dp(46f), dp(150f), dp(38f), s, -1, 0, section == s)
        }
        val cx = x + dp(184f); var cy = y + dp(66f)
        fun row(label: String, value: String, cmd: Int) {
            text(c, label, cx, cy, 14f, Color.rgb(220, 224, 218))
            btn(c, cx + dp(190f), cy - dp(20f), dp(230f), dp(34f), value, cmd, 0)
            cy += dp(48f)
        }
        fun slider(label: String, v: Float, minus: Int, plus: Int) {
            text(c, label, cx, cy, 14f, Color.rgb(220, 224, 218))
            btn(c, cx + dp(190f), cy - dp(20f), dp(40f), dp(34f), "-", minus, 0)
            // Segmented bar-graph slider (original Osd).
            val bx = cx + dp(238f); val bw = dp(150f); val segs = 16
            for (i in 0 until segs) {
                p.color = if (i < v * segs) Color.rgb(230, 194, 92) else Color.rgb(70, 80, 78)
                c.drawRect(bx + i * (bw / segs), cy - dp(16f), bx + (i + 1) * (bw / segs) - dp(2f), cy + dp(8f), p)
            }
            btn(c, cx + dp(396f), cy - dp(20f), dp(40f), dp(34f), "+", plus, 0)
            cy += dp(48f)
        }
        when (section) {
            "Picture" -> {
                row("Preset", f["preset"] ?: "", 29)
                row("Room", f["room"] ?: "", 30)
                slider("Scanlines", f["scan"]?.toFloatOrNull() ?: 0f, 32, 31)
                slider("Curvature", f["curv"]?.toFloatOrNull() ?: 0f, 34, 33)
                slider("Vignette", f["vig"]?.toFloatOrNull() ?: 0f, 36, 35)
                slider("Crop overscan", f["crop"]?.toFloatOrNull() ?: 0f, 38, 37)
            }
            "Channels" -> {
                text(c, f["osd"] ?: "", cx, cy, 14f, Color.rgb(126, 224, 140)); cy += dp(34f)
                row("Playlists / subchannels", "Open Channels", 3)
                row("Shuffle / repeat", "Per playlist in Channels", 3)
                text(c, "Swipe TV or cabinet side to surf; CH 3 locked in game.", cx, cy, 13f, Color.rgb(146, 156, 152))
            }
            "System" -> {
                row("Power", if (f["power"] == "true") "On" else "Off", 5)
                row("Library folders", "Grant / Scan in Library", 2)
                text(c, f["status"] ?: "", cx, cy, 13f, Color.rgb(146, 156, 152))
            }
            else -> {
                text(c, "Diagnostics / Developer", cx, cy, 15f, Color.rgb(126, 224, 140), true); cy += dp(28f)
                text(c, "Channel 3L 0.5.0 hybrid (Laghu brain, original UI)", cx, cy, 13f, Color.rgb(220, 224, 218)); cy += dp(24f)
                cy = wrap(c, "Status: ${f["status"]}", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
                cy = wrap(c, "Media: ${f["media"]}", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
                cy = wrap(c, "SAF: ${f["saf"]}", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
                cy = wrap(c, "Gesture: ${f["gesture"]}", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
                cy = wrap(c, f["restore"] ?: "", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
                btn(c, cx, cy, dp(130f), dp(34f), "Read stats", 39, 0); cy += dp(48f)
                wrap(c, "Stats: ${f["stats"]}", cx, cy, 72, 12f, Color.rgb(146, 156, 152))
            }
        }
    }

    private fun drawGame(c: Canvas, f: Map<String, String>, W: Float, H: Float) {
        // Controls only in game (original rule). Disc stub labelled.
        text(c, "CH 3  ${f["gameTitle"]}  (stub - no engine yet, Phase 2)", dp(18f), dp(30f), 14f, Color.rgb(126, 224, 140), true)
        btn(c, W - dp(150f), dp(14f), dp(132f), dp(38f), "Close game", 10, 0, true)
        val dx = dp(90f); val dy = H - dp(150f); val s = dp(52f)
        btn(c, dx, dy - s, s, s, "^", 9, 0); btn(c, dx, dy + s, s, s, "v", 9, 0)
        btn(c, dx - s, dy, s, s, "<", 9, 0); btn(c, dx + s, dy, s, s, ">", 9, 0)
        val bx = W - dp(170f); val by = H - dp(150f)
        btn(c, bx, by - s, s, s, "/\\", 9, 0); btn(c, bx + s, by, s, s, "O", 9, 0)
        btn(c, bx, by + s, s, s, "X", 9, 0); btn(c, bx - s, by, s, s, "[]", 9, 0)
    }
}
