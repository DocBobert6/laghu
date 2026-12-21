package app.channel3l

import android.app.Dialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.Window
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import java.net.URLEncoder
import java.util.Locale
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// Channel 3L 0.6.0 hybrid face: original Channel 3 UI
// ported directly as real Android Views (MainActivity
// settings panel / video OSD, LibraryActivity library,
// OsdPort theme, TouchControlsPort gestures, green in-tube
// OSD from BedroomRenderer.makeChannelTexture adapted).
// Laghu brain owns policy (catalogue/SAF, channels/tuner/
// shuffle bag, settings, resume/onPause, persistence) and
// pushes ui| snapshots; this view sends uicmd batches and
// never recomputes Laghu policy. Command codes mirror the
// table in channel3l.laghu — keep the two in step.
object Cmd {
    const val HOME = 1; const val LIBRARY = 2; const val CHANNELS = 3
    const val SETTINGS = 4; const val POWER = 5; const val PLAY_PAUSE = 6
    const val PREV = 7; const val NEXT = 8; const val POLL_MEDIA = 9
    const val CLOSE_GAME = 10; const val GRANT = 11; const val SCAN = 12
    const val POLL_SAF = 13; const val PLAY_ENTRY = 14; const val FAVOURITE = 15
    const val ADD_TO_PLAYLIST = 16; const val CYCLE_KIND = 17
    const val CYCLE_SORT = 18; const val FAVS_ONLY = 19
    const val CREATE_PLAYLIST = 20; const val DELETE_PLAYLIST = 21
    const val SHUFFLE = 22; const val REPEAT = 23; const val TUNE_PLAYLIST = 24
    const val TUNE_ITEM = 25; const val REMOVE_ITEM = 26
    const val MOVE_ITEM_UP = 27; const val MOVE_ITEM_DOWN = 28
    const val CYCLE_PRESET = 29; const val SET_ROOM = 30
    const val READ_STATS = 39; const val SELECT_PLAYLIST = 40
    const val SELECT_ENTRY = 41; const val SURF = 42; const val ZOOM_PRESET = 43
    const val ZOOM_MILLI = 44; const val SEEK = 45; const val SKIP = 46
    const val ASSIGN_CH = 47; const val RENAME_PLAYLIST = 48
    const val SEARCH = 49; const val SET_SLIDER = 50; const val SET_SIGNAL = 51
    const val SET_MASK_TYPE = 52; const val LETTERBOX = 53
    const val SKIP_SECONDS = 54; const val TOUCH_CONTROLS = 55
    const val SNAP = 56; const val GROUPED = 57
    const val CONTROL_OPACITY = 58; const val CONTROL_SCALE = 59
    const val TUNE_CHANNEL = 60; const val PLAY_ALL = 61
    const val CLEAR_PLAYLIST = 62; const val PLAY_ALL_VIDEOS_INTO = 63
    const val SET_PRESET = 64; const val FRAMING_PAN = 65
    const val SNAPSHOT = 66
}

class EntryRec(val idx: Int, val title: String, val kind: String,
    val sizeKb: Long, val fav: Boolean, val resumeMs: Long, val playCount: Int)
class PlaylistRec(val idx: Int, val channel: Int, val name: String,
    val itemCount: Int, val shuffle: Boolean, val repeat: Boolean,
    val itemIndex: Int, val playedCount: Int)
class ItemRec(val channel: Int, val position: Int, val title: String, val kind: String)

class Snapshot(raw: String) {
    val fields = HashMap<String, String>()
    val entries = ArrayList<EntryRec>()
    val playlists = ArrayList<PlaylistRec>()
    val items = ArrayList<ItemRec>()
    init {
        for (line in raw.split("\n")) {
            if (line.isEmpty() || line == "ui|") continue
            val p = line.split("\t")
            when (p[0]) {
                "E" -> if (p.size >= 8) entries.add(EntryRec(
                    p[1].toIntOrNull() ?: 0, p[2], p[3],
                    p[4].toLongOrNull() ?: 0L, p[5] == "true",
                    p[6].toLongOrNull() ?: 0L, p[7].toIntOrNull() ?: 0))
                "P" -> if (p.size >= 9) playlists.add(PlaylistRec(
                    p[1].toIntOrNull() ?: 0, p[2].toIntOrNull() ?: 0, p[3],
                    p[4].toIntOrNull() ?: 0, p[5] == "true", p[6] == "true",
                    p[7].toIntOrNull() ?: 0, p[8].toIntOrNull() ?: 0))
                "I" -> if (p.size >= 5) items.add(ItemRec(
                    p[1].toIntOrNull() ?: 0, p[2].toIntOrNull() ?: 0, p[3], p[4]))
                else -> if (p.size >= 2) fields[p[0]] = p.subList(1, p.size).joinToString("\t")
            }
        }
    }
    fun s(key: String): String = fields[key] ?: ""
    fun b(key: String): Boolean = fields[key] == "true"
    fun i(key: String): Int = fields[key]?.toIntOrNull() ?: 0
    fun f(key: String): Float = fields[key]?.toFloatOrNull() ?: 0f
}

object HybridUi {
    @Volatile var view: HostUiView? = null
    fun update(snapshot: String) {
        val v = view ?: return
        v.post { v.applySnapshot(Snapshot(snapshot)) }
    }
}

/** Green in-tube OSD, adapted from BedroomRenderer
 *  makeChannelTexture: monospace bold, right-aligned at the
 *  aperture top-right, CH label + name + sub in
 *  rgb(40,255,90) with dark shadow. No pill, ever. Fade:
 *  static/home full then settle faint; video full then out;
 *  OFF and game show nothing (brain empties the fields). */
class GreenOsdView(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    var apertureX = 0f; var apertureY = 0f
    var apertureW = 0f; var apertureH = 0f
    private var label = ""
    private var name = ""
    private var sub = ""
    private var producer = 0
    private var shownAtMs = 0L
    private var signature = ""

    init { isClickable = false; isFocusable = false }

    fun setOsd(label: String, name: String, sub: String, producer: Int) {
        val sig = "$label|$name|$sub|$producer"
        if (sig != signature) {
            signature = sig
            this.label = label; this.name = name; this.sub = sub
            this.producer = producer
            shownAtMs = System.currentTimeMillis()
        }
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (label.isEmpty() || apertureW <= 0f) return
        val age = System.currentTimeMillis() - shownAtMs
        val alpha = when {
            producer == 3 -> when {
                age < 2500 -> 0.92f
                age < 3300 -> 0.92f * (1f - (age - 2500) / 800f)
                else -> 0f
            }
            age < 4000 -> 0.92f
            age < 4800 -> 0.92f - 0.52f * ((age - 4000) / 800f)
            else -> 0.40f
        }
        if (alpha <= 0.01f) return
        if (age < 5000) postInvalidateDelayed(80)
        val scale = max(width / 360f, height / 203f)
        val right = (width - 360f * scale) / 2f + (apertureX + apertureW) * scale
        val top = (height - 203f * scale) / 2f + apertureY * scale
        val apH = apertureH * scale
        val pad = apH * 0.045f
        paint.typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
        paint.textAlign = Paint.Align.RIGHT
        fun line(text: String, frac: Float, yOff: Float) {
            if (text.isEmpty()) return
            paint.textSize = apH * frac
            paint.color = Color.argb((alpha * 200).roundToInt(), 0, 24, 8)
            canvas.drawText(text, right - pad + 2f, top + pad + yOff + 2f, paint)
            paint.color = Color.argb((alpha * 255).roundToInt(), 40, 255, 90)
            canvas.drawText(text, right - pad, top + pad + yOff, paint)
        }
        line(label, 46f / 480f, apH * 46f / 480f)
        line(name, 30f / 480f, apH * (46f + 36f) / 480f)
        line(sub, 24f / 480f, apH * (46f + 36f + 30f) / 480f)
    }
}

class HostUiView(
    context: Context,
    @Suppress("UNUSED_PARAMETER") label: String,
    private val send: (String) -> Unit
) : FrameLayout(context), TouchControlsPort.Listener {

    private val handler = Handler(Looper.getMainLooper())
    private val touch = TouchControlsPort(context)
    private val greenOsd = GreenOsdView(context)
    private var snap: Snapshot? = null
    private var hintShown = false

    private var panel: FrameLayout? = null
    private var railBox: LinearLayout? = null
    private var pageBox: LinearLayout? = null
    private var pageScroll: ScrollView? = null
    private var helpView: TextView? = null
    private var headerTitle: TextView? = null
    private var currentCat = "Picture"
    private var lastBuiltCat: String? = null
    private var panelIsPause = false
    private var panelIsVideoPause = false
    private var hilitedRow: View? = null
    private var selectedSlider: View? = null
    private var deselectSliderAction: (() -> Unit)? = null
    private var panelSignature = ""

    private var libraryWrap: FrameLayout? = null
    private var listBox: LinearLayout? = null
    private var listScroll: ScrollView? = null
    private var statusLabel: TextView? = null
    private var channelsRailBtn: TextView? = null
    private var channelsView = false
    private var librarySignature = ""

    private var videoOsd: LinearLayout? = null
    private var vidTitleLabel: TextView? = null
    private var vidPlayBtn: TextView? = null
    private var vidPrevBtn: TextView? = null
    private var vidNextBtn: TextView? = null
    private var vidSkipBackBtn: TextView? = null
    private var vidSkipFwdBtn: TextView? = null
    private var vidTime: TextView? = null
    private var vidSeek: SeekBar? = null
    private var framingPanel: LinearLayout? = null
    private var framingEdit = false
    private var framingLocked = false
    private var frameMode = "Fit"
    private var frameZoomPct = 100
    private var vidOsdHideAt = 0L
    private var seeking = false

    private var editBar: LinearLayout? = null
    private var editBarLabel: TextView? = null

    private val pollMedia = object : Runnable {
        override fun run() {
            val s = snap
            if (s != null && s.i("producer") == 3 && s.s("screen") == "home") {
                cmd(Cmd.POLL_MEDIA)
            }
            handler.postDelayed(this, 2000)
        }
    }
    private val pollSaf = object : Runnable {
        override fun run() {
            if (libraryWrap != null) cmd(Cmd.POLL_SAF)
            handler.postDelayed(this, 1500)
        }
    }

    init {
        HybridUi.view = this
        touch.setListener(this)
        addView(touch, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        addView(greenOsd, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        buildVideoOsd()
        buildEditBar()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        handler.removeCallbacks(pollMedia)
        handler.removeCallbacks(pollSaf)
        handler.postDelayed(pollMedia, 2000)
        handler.postDelayed(pollSaf, 1500)
        cmd(Cmd.SNAPSHOT)
    }

    override fun onDetachedFromWindow() {
        handler.removeCallbacks(pollMedia)
        handler.removeCallbacks(pollSaf)
        super.onDetachedFromWindow()
    }

    private fun dp(v: Int): Int =
        (v * resources.displayMetrics.density).roundToInt()

    fun cmd(code: Int, arg: Int = 0, arg2: Int = 0, text: String = "") {
        val pct = if (text.isEmpty()) "" else
            " text=" + URLEncoder.encode(text, "UTF-8").replace("+", "%20")
        send("uicmd=$code arg=$arg arg2=$arg2$pct ended=1")
    }

    fun applySnapshot(s: Snapshot) {
        snap = s
        touch.roomIndex = s.i("room")
        touch.plateX = s.f("plateX"); touch.plateY = s.f("plateY")
        touch.plateW = s.f("plateW"); touch.plateH = s.f("plateH")
        if (!touch.zoomAnimating) {
            touch.zoomMilli = s.i("zoomMilli")
            touch.zoomProminent = s.b("zoomProminent")
        }
        touch.touchControlsEnabled = s.b("touchControls")
        touch.controlOpacity = s.i("controlOpacityMilli") / 1000f
        touch.controlScale = s.i("controlScaleMilli") / 1000f
        touch.snapToGrid = s.b("snap")
        touch.groupedButtons = s.b("grouped")
        val game = s.b("game")
        val video = s.i("producer") == 3
        touch.setGameRunning(game)
        touch.setVideoMode(video)
        touch.setMenuShortcutsEnabled(!game)
        touch.invalidate()

        greenOsd.apertureX = s.f("apertureX"); greenOsd.apertureY = s.f("apertureY")
        greenOsd.apertureW = s.f("apertureW"); greenOsd.apertureH = s.f("apertureH")
        val showOsd = s.b("power") && !game
        greenOsd.setOsd(
            if (showOsd) s.s("channelLabel") else "",
            if (showOsd) s.s("osdName") else "",
            if (showOsd) s.s("osdSub") else "",
            s.i("producer")
        )

        val status = s.s("status")
        if (!hintShown && status.startsWith("Swipe up/down on the cabinet sides")) {
            hintShown = true
            Toast.makeText(context, status, Toast.LENGTH_LONG).show()
        }

        when (s.s("screen")) {
            "library" -> {
                deferredTeardownPanel()
                if (libraryWrap == null) openLibrary()
                refreshLibrary(s)
            }
            "settings", "channels" -> {
                deferredTeardownLibrary()
                if (panel == null) {
                    openPanel(
                        pauseMenu = game || video,
                        videoPause = video && !game,
                        startCat = if (s.s("screen") == "channels") "Channels"
                        else if (game) "Game" else if (video) "Video" else "Picture"
                    )
                }
                refreshPanel(s)
            }
            else -> {
                deferredTeardownPanel()
                deferredTeardownLibrary()
            }
        }
        updateVideoOsd(s)
    }

    /** Panel/library teardown deferred out of touch dispatch
     *  (post{}): removing views inside the click that closed
     *  them re-enters dispatch on some devices. */
    private fun deferredTeardownPanel() {
        val p = panel ?: return
        panel = null
        panelSignature = ""
        touch.setPanelOpen(false)
        touch.setPlateGesturesEnabled(true)
        post { removeView(p) }
    }

    private fun deferredTeardownLibrary() {
        val l = libraryWrap ?: return
        libraryWrap = null
        librarySignature = ""
        touch.setPanelOpen(false)
        touch.setPlateGesturesEnabled(true)
        post { removeView(l) }
    }

    override fun onCaseStackTapped() { cmd(Cmd.LIBRARY) }
    override fun onConsoleLidTapped() { cmd(Cmd.SETTINGS) }
    override fun onLampTapped() {
        val s = snap ?: return
        cmd(Cmd.SET_ROOM, if (s.i("room") == 0) 1 else 0)
    }
    override fun onScreenTapped() {
        val s = snap ?: return
        when {
            !s.b("power") -> cmd(Cmd.POWER)
            s.i("producer") == 3 -> {
                cmd(Cmd.PLAY_PAUSE)
                showVideoOsd()
            }
            s.b("game") -> Unit
            else -> cmd(Cmd.POWER)
        }
    }
    override fun onEditSelectionChanged() { refreshEditBar() }
    override fun onVideoPan(dxFrac: Float, dyFrac: Float) {
        val s = snap ?: return
        val nx = (s.i("frameX") + dxFrac * 1000).roundToInt().coerceIn(-1000, 1000)
        val ny = (s.i("frameY") + dyFrac * 1000).roundToInt().coerceIn(-1000, 1000)
        cmd(Cmd.FRAMING_PAN, nx, ny)
    }
    override fun onVideoPinch(ratio: Float) {
        frameZoomPct = (frameZoomPct * ratio).roundToInt().coerceIn(50, 300)
        refreshFramingPanel()
    }
    override fun onChannelSwipe(direction: Int) { cmd(Cmd.SURF, direction) }
    override fun onZoomMilli(milli: Int) { cmd(Cmd.ZOOM_MILLI, milli) }
    override fun onZoomSettled(prominent: Boolean) {
        cmd(Cmd.ZOOM_PRESET, if (prominent) 1 else 0)
    }

    // ---- settings panel (original openPanel/buildRail/buildPage) ----
    private fun openPanel(pauseMenu: Boolean, videoPause: Boolean, startCat: String) {
        touch.releaseAll()
        touch.setPanelOpen(true)
        touch.setPlateGesturesEnabled(false)
        panelIsPause = pauseMenu
        panelIsVideoPause = videoPause
        currentCat = startCat
        lastBuiltCat = null

        val wrap = FrameLayout(context)
        val dim = View(context)
        dim.setBackgroundColor(Color.argb(56, 4, 8, 9))
        dim.setOnClickListener { cmd(Cmd.HOME) }
        wrap.addView(dim, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))

        val osd = LinearLayout(context)
        osd.orientation = LinearLayout.VERTICAL
        osd.background = OsdPort.panel(context)
        osd.setPadding(dp(3), dp(3), dp(3), dp(3))

        val header = LinearLayout(context)
        header.orientation = LinearLayout.HORIZONTAL
        header.gravity = Gravity.CENTER_VERTICAL
        header.background = OsdPort.header(context)
        header.setPadding(dp(14), dp(3), dp(14), dp(3))
        headerTitle = TextView(context).apply {
            setTextColor(OsdPort.TEXT); textSize = 17f
            typeface = OsdPort.condensed(true)
        }
        header.addView(headerTitle, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val s = snap
        val headerInfo = when {
            panelIsVideoPause -> s?.s("currentTitle")
            s?.b("game") == true -> s.s("gameTitle")
            else -> null
        }
        if (!headerInfo.isNullOrEmpty()) {
            header.addView(TextView(context).apply {
                text = headerInfo; setTextColor(OsdPort.DIM_TEXT); textSize = 13f
                typeface = OsdPort.condensed(false); isSingleLine = true
            })
        }
        osd.addView(header)

        val body = LinearLayout(context)
        body.orientation = LinearLayout.HORIZONTAL
        railBox = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(OsdPort.RAIL_BG)
            setPadding(dp(6), dp(8), dp(6), dp(8))
        }
        val railScroll = ScrollView(context)
        railScroll.setBackgroundColor(OsdPort.RAIL_BG)
        railScroll.addView(railBox, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        body.addView(railScroll, LinearLayout.LayoutParams(dp(148), LinearLayout.LayoutParams.MATCH_PARENT))
        pageScroll = ScrollView(context).apply {
            isVerticalScrollBarEnabled = true
            isScrollbarFadingEnabled = false
        }
        pageBox = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        pageScroll!!.addView(pageBox, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        body.addView(pageScroll, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f))
        osd.addView(body, LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

        helpView = TextView(context).apply {
            setTextColor(OsdPort.ACCENT); textSize = 13f
            typeface = OsdPort.condensed(false); isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
            setPadding(dp(14), dp(4), dp(14), 0)
        }
        osd.addView(helpView)
        val footer = LinearLayout(context)
        footer.orientation = LinearLayout.HORIZONTAL
        footer.gravity = Gravity.CENTER_VERTICAL
        footer.setPadding(dp(14), dp(2), dp(14), dp(6))
        footer.addView(OsdPort.Glyph(context, OsdPort.Glyph.TRIANGLE, OsdPort.DIM_TEXT))
        footer.addView(footerText(" Back    "))
        footer.addView(OsdPort.Glyph(context, OsdPort.Glyph.CROSS, OsdPort.DIM_TEXT))
        footer.addView(footerText(" Select"))
        osd.addView(footer)

        val rootW = if (width > 0) width else dp(800)
        val panelW = min(dp(700), (rootW * 0.68f).roundToInt())
        val params = LayoutParams(panelW, LayoutParams.MATCH_PARENT, Gravity.END)
        params.setMargins(dp(10), dp(12), dp(10), dp(12))
        wrap.addView(osd, params)
        panel = wrap
        addView(wrap, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        buildRail()
        buildPage()
        panelSignature = panelSig(snap)
    }

    private fun footerText(text: String): TextView = TextView(context).apply {
        this.text = text; setTextColor(OsdPort.DIM_TEXT); textSize = 13f
        typeface = OsdPort.condensed(false)
    }

    private fun categories(): List<String> {
        val cats = ArrayList<String>()
        if (panelIsPause) cats.add(if (panelIsVideoPause) "Video" else "Game")
        cats.addAll(CATEGORIES)
        return cats
    }

    private fun buildRail() {
        val rail = railBox ?: return
        rail.removeAllViews()
        for (cat in categories()) {
            val selected = cat == currentCat
            val item = TextView(context).apply {
                text = cat.uppercase(Locale.US); textSize = 15f
                typeface = OsdPort.condensed(true)
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(12), 0, dp(6), 0)
                minHeight = dp(36)
                setTextColor(if (selected) OsdPort.SELECT else OsdPort.TEXT)
                background = if (selected) OsdPort.selectedRow(context, OsdPort.ROW_HILITE)
                else OsdPort.box(Color.TRANSPARENT, 0, dp(2).toFloat())
                setOnClickListener {
                    currentCat = cat
                    buildRail()
                    buildPage()
                }
            }
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            lp.bottomMargin = dp(2)
            rail.addView(item, lp)
        }
        rail.addView(View(context), LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(10)))
        val close = TextView(context).apply {
            text = if (panelIsPause) "RESUME" else "CLOSE"
            textSize = 15f; typeface = OsdPort.condensed(true)
            setTextColor(OsdPort.TEXT); gravity = Gravity.CENTER
            minHeight = dp(36)
            background = OsdPort.box(OsdPort.PLASTIC_DARK, OsdPort.PLASTIC, dp(2).toFloat())
            setOnClickListener { cmd(Cmd.HOME) }
        }
        rail.addView(close, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
    }

    private fun panelSig(s: Snapshot?): String {
        if (s == null) return ""
        // Slider values and status excluded: rebuilding mid-drag
        // would break the drag; status updates help line in place.
        return listOf(
            s.s("screen"), s.s("preset"), s.s("signal"), s.i("room").toString(),
            s.b("zoomProminent").toString(), s.i("maskType").toString(),
            s.b("letterbox").toString(), s.i("skipSeconds").toString(),
            s.b("touchControls").toString(), s.b("snap").toString(),
            s.b("grouped").toString(), s.i("channel").toString(),
            s.b("game").toString(), s.i("producer").toString(),
            s.i("plSel").toString(), s.i("catCount").toString(),
            s.playlists.joinToString(";") {
                "${it.channel},${it.name},${it.itemCount},${it.shuffle},${it.repeat},${it.itemIndex},${it.playedCount}"
            },
            s.items.joinToString(";") { "${it.channel},${it.position},${it.title}" }
        ).joinToString("|")
    }

    private fun refreshPanel(s: Snapshot) {
        if (panel == null) return
        val sig = panelSig(s)
        if (sig != panelSignature) {
            panelSignature = sig
            buildRail()
            buildPage()
        }
    }

    private fun buildPage() {
        val box = pageBox ?: return
        hilitedRow = null
        selectedSlider = null
        deselectSliderAction = null
        box.removeAllViews()
        headerTitle?.text = (if (panelIsPause) "PAUSE" else "MENU") +
            "  —  " + currentCat.uppercase(Locale.US)
        setHelp(defaultHelp())
        when (currentCat) {
            "Game" -> pageGame()
            "Video" -> pageVideo()
            "Picture" -> pagePicture()
            "Sound" -> noteRow("TV sound arrives with the Phase 2 core (labelled stub). Video sound plays through the phone speakers.")
            "Controls" -> pageControls()
            "Haptics" -> noteRow("DualShock-feel haptics arrive with the Phase 2 core (labelled stub). Touch presses use platform tap feedback.")
            "Saves" -> noteRow("Memory-card slots arrive with the Phase 2 core (labelled stub — no engine yet).")
            "Core" -> noteRow("SwanStation core options arrive with the Phase 2 core (labelled stub — disc stub only, no engine).")
            "Video Player" -> pageVideoPlayer()
            "Channels" -> pagePlaylist()
            "Library & System" -> pageLibrarySystem()
            "Diagnostics" -> pageDiagnostics()
            else -> pageAbout()
        }
        // Retained-offset blank-panel trap (original 0.2.47):
        // new category starts at top, same-page clamps.
        val catChanged = currentCat != lastBuiltCat
        lastBuiltCat = currentCat
        val sc = pageScroll
        if (sc != null) {
            sc.post {
                if (catChanged) {
                    sc.scrollTo(0, 0)
                } else {
                    val maxScroll = max(0, box.height - sc.height)
                    if (sc.scrollY > maxScroll) sc.scrollTo(0, maxScroll)
                }
            }
        }
    }

    private fun defaultHelp(): String = when (currentCat) {
        "Game" -> "Resume, save, load, or leave the game."
        "Video" -> "Resume, framing, or stop the video."
        "Picture" -> "Changes preview live on the TV at left."
        "Sound" -> "Era TV speakers, across the bedroom."
        "Controls" -> "Touch overlay layout and behaviour."
        "Haptics" -> "DualShock-feel touch feedback. No audio haptics."
        "Saves" -> "Memory-card slots and smart autosave."
        "Core" -> "SwanStation core options; tap a value to change it."
        "Video Player" -> "MP4/MKV playback on the TV (Media3)."
        "Channels" -> "CH 3 home (3.x reserved too); playlists on CH 4-99.9, decimals like 33.1, play continuously."
        "Library & System" -> "Games folder, BIOS and current disc."
        "Diagnostics" -> "Developer diagnostics (labelled seams and ceilings)."
        else -> "Version, licences and diagnostics."
    }

    private fun setHelp(text: String) { helpView?.text = text }

    private fun row(label: String, help: String): LinearLayout {
        val row = LinearLayout(context)
        row.orientation = LinearLayout.HORIZONTAL
        row.gravity = Gravity.CENTER_VERTICAL
        row.minimumHeight = dp(36)
        row.setPadding(dp(12), dp(1), dp(8), dp(1))
        row.background = OsdPort.box(OsdPort.ROW_BG, 0, dp(2).toFloat())
        val text = TextView(context).apply {
            this.text = label; setTextColor(OsdPort.TEXT); textSize = 15f
            typeface = OsdPort.condensed(false); isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
        }
        row.addView(text, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        row.setOnTouchListener { _, e ->
            if (e.action == MotionEvent.ACTION_DOWN) {
                if (row !== selectedSlider) deselectSlider()
                hilite(row)
                setHelp(help)
            }
            false
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(2)
        row.layoutParams = lp
        pageBox?.addView(row)
        return row
    }

    private fun hilite(row: View) {
        val old = hilitedRow
        if (old != null && old !== row && old !== selectedSlider) {
            old.background = OsdPort.box(OsdPort.ROW_BG, 0, dp(2).toFloat())
        }
        hilitedRow = row
        row.background = OsdPort.selectedRow(context, OsdPort.ROW_HILITE)
    }

    private fun deselectSlider() {
        deselectSliderAction?.invoke()
        selectedSlider = null
        deselectSliderAction = null
    }

    private fun stylePill(pill: TextView, on: Boolean) {
        pill.setTextColor(if (on) OsdPort.SELECT else OsdPort.DIM_TEXT)
        pill.background = OsdPort.box(
            OsdPort.PILL_BG, if (on) OsdPort.SELECT else OsdPort.PILL_EDGE, dp(2).toFloat())
    }

    private fun valuePill(text: String, on: Boolean): TextView =
        TextView(context).apply {
            this.text = text; textSize = 14f
            typeface = OsdPort.condensed(true)
            gravity = Gravity.CENTER
            minWidth = dp(64); minHeight = dp(30)
            setPadding(dp(10), dp(3), dp(10), dp(3))
            stylePill(this, on)
        }

    private fun toggleRow(label: String, help: String, initial: Boolean, sink: (Boolean) -> Unit) {
        val row = row(label, help)
        var state = initial
        val pill = valuePill(if (state) "ON" else "OFF", state)
        val tap = View.OnClickListener {
            deselectSlider()
            state = !state
            sink(state)
            pill.text = if (state) "ON" else "OFF"
            stylePill(pill, state)
        }
        pill.setOnClickListener(tap)
        row.addView(pill)
        row.setOnClickListener(tap)
    }

    /** Era bar-graph slider, tap-to-select-then-drag (original). */
    private fun sliderRow(label: String, help: String, initial: Float, sink: (Float) -> Unit) {
        val row = row(label, help)
        val text = row.getChildAt(0) as TextView
        text.layoutParams = LinearLayout.LayoutParams(dp(118), LinearLayout.LayoutParams.WRAP_CONTENT)
        val bar = OsdPort.BarGraph(context, (initial.coerceIn(0f, 1f) * 100).roundToInt())
        val pct = TextView(context).apply {
            this.text = bar.progress().toString()
            setTextColor(OsdPort.DIM_TEXT); textSize = 13f
            typeface = OsdPort.condensed(true)
            minWidth = dp(30)
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
        }
        row.addView(bar, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(pct)
        var selected = false
        var downX = 0f; var downY = 0f
        var dragging = false
        row.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = e.x; downY = e.y; dragging = false
                    if (selected) {
                        row.parent?.requestDisallowInterceptTouchEvent(true)
                        hilite(row)
                    }
                    setHelp("Tap to select, drag to adjust — $help")
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    if (!selected) return@setOnTouchListener true
                    if (!dragging && hypot(e.x - downX, e.y - downY) < dp(4)) {
                        return@setOnTouchListener true
                    }
                    dragging = true
                    if (bar.width > 0) {
                        val frac = (e.x - bar.left) / bar.width.toFloat()
                        val value = (frac.coerceIn(0f, 1f) * 100).roundToInt()
                        if (value != bar.progress()) {
                            bar.setProgress(value)
                            pct.text = value.toString()
                            sink(value / 100f)
                        }
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!selected && hypot(e.x - downX, e.y - downY) <= dp(12)) {
                        deselectSlider()
                        selected = true
                        selectedSlider = row
                        deselectSliderAction = {
                            selected = false
                            text.setTextColor(OsdPort.TEXT)
                            pct.setTextColor(OsdPort.DIM_TEXT)
                            bar.setBarSelected(false)
                            row.background = OsdPort.box(OsdPort.ROW_BG, 0, dp(2).toFloat())
                        }
                        text.setTextColor(OsdPort.SELECT)
                        pct.setTextColor(OsdPort.SELECT)
                        bar.setBarSelected(true)
                        hilite(row)
                    }
                    row.parent?.requestDisallowInterceptTouchEvent(false)
                    true
                }
                MotionEvent.ACTION_CANCEL -> {
                    row.parent?.requestDisallowInterceptTouchEvent(false)
                    true
                }
                else -> true
            }
        }
    }

    private fun segmentedRow(label: String, help: String, names: Array<String>,
                             selected: Int, sink: (Int) -> Unit) {
        val row = row(label, help)
        val text = row.getChildAt(0) as TextView
        text.layoutParams = LinearLayout.LayoutParams(dp(92), LinearLayout.LayoutParams.WRAP_CONTENT)
        val seg = LinearLayout(context)
        seg.orientation = LinearLayout.HORIZONTAL
        for (i in names.indices) {
            val b = valuePill(names[i], i == selected)
            b.minWidth = dp(52)
            b.textSize = 13f
            b.setOnClickListener {
                deselectSlider()
                sink(i)
            }
            val lp = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            if (i > 0) lp.leftMargin = dp(4)
            seg.addView(b, lp)
        }
        row.addView(seg)
    }

    private fun cycleRow(label: String, help: String, value: String, onTap: (TextView) -> Unit) {
        val row = row(label, help)
        val pill = valuePill(value, false)
        pill.setTextColor(OsdPort.TEXT)
        pill.setOnClickListener { deselectSlider(); onTap(pill) }
        row.addView(pill)
        row.setOnClickListener { onTap(pill) }
    }

    private fun actionRow(label: String, help: String, onTap: () -> Unit) {
        val row = row(label, help)
        row.addView(TextView(context).apply {
            text = "›"; setTextColor(OsdPort.SELECT); textSize = 20f
            typeface = OsdPort.condensed(true)
        })
        row.setOnClickListener { deselectSlider(); onTap() }
    }

    private fun noteRow(text: String) {
        val note = TextView(context).apply {
            this.text = text; setTextColor(OsdPort.DIM_TEXT); textSize = 13f
            typeface = OsdPort.condensed(false)
            setPadding(dp(10), dp(4), dp(10), dp(6))
        }
        pageBox?.addView(note)
    }

    private fun miniBtn(text: String, enabled: Boolean, onTap: () -> Unit): TextView {
        val b = valuePill(text, false)
        b.minWidth = dp(42)
        b.setTextColor(if (enabled) OsdPort.TEXT else OsdPort.DIM_TEXT)
        b.alpha = if (enabled) 1f else 0.35f
        if (enabled) b.setOnClickListener { deselectSlider(); onTap() }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.leftMargin = dp(4)
        b.layoutParams = lp
        return b
    }

    // ---- pages ----
    private fun pageGame() {
        val s = snap ?: return
        actionRow("Resume", "Back to the game.") { cmd(Cmd.HOME) }
        noteRow("Now: ${s.s("channelLabel")} — ${s.s("gameTitle")} (disc stub, no engine yet — Phase 2). Channel 3 is locked while a game is loaded; close the game to surf.")
        actionRow("Close game", "Leave the game; CH 3 unlocks.") { cmd(Cmd.CLOSE_GAME) }
        actionRow("Library", "Games and videos.") { cmd(Cmd.LIBRARY) }
        actionRow("Channels / playlists", "Named playlists on CH 4-99.9.") {
            currentCat = "Channels"; buildRail(); buildPage()
        }
    }

    private fun pageVideo() {
        val s = snap ?: return
        val skip = s.i("skipSeconds")
        actionRow("Resume", "Back to the video.") { cmd(Cmd.HOME); cmd(Cmd.PLAY_PAUSE) }
        actionRow("Skip back ${skip}s", "Interval is set on the Video Player page.") {
            cmd(Cmd.SKIP, -skip)
        }
        actionRow("Skip forward ${skip}s", "Interval is set on the Video Player page.") {
            cmd(Cmd.SKIP, skip)
        }
        noteRow("Now: ${s.s("channelLabel")}${if (s.s("osdName").isEmpty()) "" else " — " + s.s("osdName")}. Swipe up/down on the cabinet sides to change channel (each playlist resumes where it left off; unassigned channels are static).")
        actionRow("Next video", "Skip to the next queued video and play it.") { cmd(Cmd.NEXT) }
        actionRow("Previous video", "Previous queued video.") { cmd(Cmd.PREV) }
        actionRow("Channels / playlists",
            "Named playlists on CH 4-99.9, decimals like 33.1; queues, shuffle, repeat.") {
            currentCat = "Channels"; buildRail(); buildPage()
        }
        actionRow("Video Player settings", "Skip interval and framing.") {
            currentCat = "Video Player"; buildRail(); buildPage()
        }
        actionRow("Framing", "Pan, crop, zoom and lock — stays paused while you frame.") {
            framingEdit = true
            touch.setFramingEdit(true, framingLocked)
            cmd(Cmd.HOME)
            showVideoOsd()
            refreshFramingPanel()
        }
        actionRow("Stop video", "Stop playback; TV stays on Channel 3.") {
            cmd(Cmd.TUNE_CHANNEL, ChannelNumPort.HOME)
        }
        actionRow("Library", "Games and videos; video stays paused.") { cmd(Cmd.LIBRARY) }
        noteRow(s.s("currentTitle").ifEmpty { "Video" })
    }

    private fun pagePicture() {
        val s = snap ?: return
        cycleRow("TV power", "Tap the TV screen, or here. A loaded game must close first.",
            if (s.b("power")) "ON" else "OFF") { cmd(Cmd.POWER) }
        segmentedRow("Room", "Bedroom is the default; Basement Den selectable, persisted.",
            arrayOf("Bedroom", "Den"), s.i("room")) { cmd(Cmd.SET_ROOM, it) }
        cycleRow("Preset", "Picture presets; sliders below fine-tune.",
            s.s("preset")) { cmd(Cmd.CYCLE_PRESET) }
        segmentedRow("Signal", "Composite / S-Video / RGB (Phase 2 renderer float, labelled).",
            arrayOf("Composite", "S-Video", "RGB"),
            when (s.s("signal")) { "S-Video" -> 1; "RGB" -> 2; else -> 0 }) {
            cmd(Cmd.SET_SIGNAL, it)
        }
        segmentedRow("TV zoom", "Pinch on the TV, or here. No custom zoom levels.",
            arrayOf("Bedroom", "Prominent"), if (s.b("zoomProminent")) 1 else 0) {
            touch.animateZoomPreset(it == 1)
        }
        segmentedRow("Mask type", "Aperture grille / slot mask / shadow mask (Phase 2 renderer, labelled).",
            arrayOf("Grille", "Slot", "Shadow"), s.i("maskType").coerceIn(0, 2)) {
            cmd(Cmd.SET_MASK_TYPE, it)
        }
        val sliders = listOf(
            Triple("Scanlines", "scan", 0), Triple("Curvature", "curv", 1),
            Triple("Vignette", "vig", 2), Triple("Overscan", "crop", 3),
            Triple("Aperture grille", "mask", 4), Triple("Bloom", "bloom", 5),
            Triple("Convergence", "convergence", 6), Triple("Chroma", "chroma", 7),
            Triple("Sharpness", "sharpness", 8), Triple("Gamma", "gamma", 9),
            Triple("Saturation", "saturation", 10), Triple("Black level", "black", 11),
            Triple("Room glow", "glow", 12), Triple("Glass", "glass", 13)
        )
        for ((label, key, which) in sliders) {
            sliderRow(label, "$label (Phase 2 renderer float, labelled; saved now).",
                s.f(key)) { v -> cmd(Cmd.SET_SLIDER, which, (v * 1000).roundToInt()) }
        }
        toggleRow("Letterbox", "Letterbox the tube picture (Phase 2 renderer, labelled).",
            s.b("letterbox")) { cmd(Cmd.LETTERBOX) }
        noteRow("Camera reflection / glass tilt are not in 0.6.0 (no camera permission; Phase 2 labelled).")
    }

    private fun pageControls() {
        val s = snap ?: return
        toggleRow("Touch controls", "Overlay controls appear only in game.",
            s.b("touchControls")) { cmd(Cmd.TOUCH_CONTROLS) }
        toggleRow("Snap to grid", "8dp grid while arranging controls.",
            s.b("snap")) { cmd(Cmd.SNAP) }
        toggleRow("Grouped buttons", "Face cluster, shoulders and Select+Start move together.",
            s.b("grouped")) { cmd(Cmd.GROUPED) }
        sliderRow("Control opacity", "Overlay opacity in game.",
            s.i("controlOpacityMilli") / 1000f) { v ->
            cmd(Cmd.CONTROL_OPACITY, (v * 1000).roundToInt())
        }
        sliderRow("Control size", "Global overlay size (0.7-1.4x).",
            (s.i("controlScaleMilli") - 700) / 700f) { v ->
            cmd(Cmd.CONTROL_SCALE, 700 + (v * 700).roundToInt())
        }
        actionRow("Move / resize controls", "Drag to move; tap to select, -/+ resizes.") {
            cmd(Cmd.HOME)
            touch.setEditMode(true)
            refreshEditBar()
        }
        actionRow("Reset layout", "Positions and sizes only; toggles stay.") {
            touch.resetLayout()
        }
        noteRow("Controls are screen-space and never move or resize with zoom. Layout is stored on this phone (channel3l-touchlayout).")
    }

    private fun pageVideoPlayer() {
        val s = snap ?: return
        val skipOpts = intArrayOf(5, 10, 15, 30)
        var skipIdx = 1
        for (i in skipOpts.indices) if (skipOpts[i] == s.i("skipSeconds")) skipIdx = i
        segmentedRow("Skip interval", "Skip back/forward buttons in the video OSD.",
            arrayOf("5s", "10s", "15s", "30s"), skipIdx) {
            cmd(Cmd.SKIP_SECONDS, skipOpts[it])
        }
        cycleRow("Channels / playlists",
            "Named playlists on CH 4-99.9, decimals like 33.1 included (CH 3 and every 3.x reserved home).",
            if (s.playlists.isEmpty()) "None yet"
            else "${s.playlists.size} channel${if (s.playlists.size == 1) "" else "s"}") {
            currentCat = "Channels"; buildRail(); buildPage()
        }
        noteRow("Now: ${s.s("channelLabel")}. Swipe up/down on the cabinet sides to change channel (unassigned channels are static). While a game is playing, Channel 3 is locked.")
        noteRow("Resume position is always on: reopening a video continues where you left it. Framing (Fit/Fill/Crop, pan, zoom, lock) lives in the playback OSD; per-file framing memory is Phase 3 (labelled). Optimize copies are Phase 3 (labelled).")
    }

    private fun pagePlaylist() {
        val s = snap ?: return
        noteRow("Channels — CH 3 (and every 3.x) is the console/static home; playlists live on CH 4-99.9, decimals like 33.1 included, and play continuously, each remembering its video and position. Tap a channel to tune; Queue selects it for the actions below.")
        val home = row("CH 3 — Console / static (home)",
            "Reserved channel. Games and static live here.")
        home.setOnClickListener {
            deselectSlider()
            cmd(Cmd.TUNE_CHANNEL, ChannelNumPort.HOME)
        }
        if (s.playlists.isEmpty()) {
            noteRow("No playlist channels yet. Create one below — it takes CH 4. Then add videos with \"+ Playlist\" in the library, or Play all into it. Swipe up/down on the cabinet sides to surf; each channel remembers where it left off. Channels can be decimals like 33.1; CH 3 and every 3.x are reserved for the console.")
        }
        for (pl in s.playlists) {
            val playingThis = s.i("channel") == pl.channel && s.i("producer") == 3
            val shuffleLabel = if (pl.shuffle)
                "Shuffle ON - ${pl.playedCount} of ${pl.itemCount} played" else "Shuffle OFF"
            val r = row(
                (if (playingThis) "▶ " else "") + ChannelNumPort.label(pl.channel) +
                    " — " + pl.name + "  (" + pl.itemCount + " video" +
                    (if (pl.itemCount == 1) "" else "s") + ", " + shuffleLabel +
                    ", Repeat " + (if (pl.repeat) "ON" else "OFF") + ")",
                "Tap to tune " + ChannelNumPort.label(pl.channel) +
                    " (resumes where it left off" +
                    (if (pl.itemCount == 0) "; empty = static" else "") +
                    "). Queue edits it below."
            )
            if (playingThis || pl.idx == s.i("plSel")) {
                (r.getChildAt(0) as TextView).setTextColor(OsdPort.SELECT)
            }
            r.setOnClickListener {
                deselectSlider()
                cmd(Cmd.TUNE_PLAYLIST, pl.idx)
            }
            val queueBtn = miniBtn("Queue", true) { cmd(Cmd.SELECT_PLAYLIST, pl.idx) }
            queueBtn.minWidth = dp(64)
            r.addView(queueBtn)
        }
        actionRow("+ New playlist",
            "Name it; takes the lowest free channel (CH 4 up). Rename / CH… / Delete are under Queue below.") {
            textDialog("New playlist", "", false) { name ->
                cmd(Cmd.CREATE_PLAYLIST, 0, 0, name)
            }
        }
        val sel = s.playlists.firstOrNull { it.idx == s.i("plSel") }
            ?: s.playlists.firstOrNull() ?: return
        val selItems = s.items.filter { it.channel == sel.channel }
            .sortedBy { it.position }
        noteRow("QUEUE — " + ChannelNumPort.label(sel.channel) + " " + sel.name +
            (if (sel.itemCount == 0) " (empty)"
            else ", at " + (sel.itemIndex + 1) + " of " + sel.itemCount) +
            (if (sel.shuffle) ". Shuffle ON - ${sel.playedCount} of ${sel.itemCount} played" else "") +
            ". Tap a video to play from there.")
        if (sel.itemCount > 0) {
            actionRow("Play all — " + ChannelNumPort.label(sel.channel),
                "Fresh lap from the top, continuously" +
                    if (sel.shuffle) " (shuffle starts on a random video)." else ".") {
                cmd(Cmd.PLAY_ALL, sel.idx)
            }
            actionRow("Resume — " + ChannelNumPort.label(sel.channel),
                "Continue where this channel left off.") {
                cmd(Cmd.TUNE_PLAYLIST, sel.idx)
            }
        }
        toggleRow("Shuffle — " + ChannelNumPort.label(sel.channel),
            "Every video plays once before any repeat; toggling on keeps the current video and bags the unplayed ones.",
            sel.shuffle) { cmd(Cmd.SHUFFLE, sel.idx) }
        toggleRow("Repeat all — " + ChannelNumPort.label(sel.channel),
            "Loop this playlist instead of returning to CH 3.",
            sel.repeat) { cmd(Cmd.REPEAT, sel.idx) }
        if (sel.itemCount > 0) {
            actionRow("Clear playlist — " + ChannelNumPort.label(sel.channel),
                "Remove every queued video from this playlist.") {
                confirmDialog("Clear playlist?",
                    "${sel.itemCount} queued video${if (sel.itemCount == 1) "" else "s"} will be removed from ${ChannelNumPort.label(sel.channel)} ${sel.name}. Files untouched.") {
                    cmd(Cmd.CLEAR_PLAYLIST, sel.idx)
                }
            }
        }
        actionRow("Rename — " + ChannelNumPort.label(sel.channel),
            "Rename " + sel.name + ".") {
            textDialog("Rename playlist", sel.name, false) { name ->
                cmd(Cmd.RENAME_PLAYLIST, sel.idx, 0, name)
            }
        }
        actionRow("CH… — " + ChannelNumPort.label(sel.channel),
            "Assign a channel 4-99.9, decimals like 33.1. CH 3 and every 3.x are reserved.") {
            textDialog("Channel number (4-99.9, like 33.1)",
                ChannelNumPort.format(sel.channel), true) { text ->
                val ch = ChannelNumPort.parse(text)
                if (ch < 0) {
                    Toast.makeText(context, ChannelNumPort.formatMessage(),
                        Toast.LENGTH_LONG).show()
                } else {
                    cmd(Cmd.ASSIGN_CH, ch, sel.idx)
                }
            }
        }
        actionRow("Delete playlist — " + ChannelNumPort.label(sel.channel),
            "Delete " + sel.name + "; video files untouched.") {
            confirmDialog("Delete playlist?",
                "${ChannelNumPort.label(sel.channel)} ${sel.name} (${sel.itemCount} queued) will be deleted. Video files are untouched.") {
                cmd(Cmd.DELETE_PLAYLIST, sel.idx)
            }
        }
        for ((i, item) in selItems.withIndex()) {
            val current = s.i("channel") == sel.channel &&
                s.i("producer") == 3 && item.position == sel.itemIndex
            val r = row((if (current) "▶ " else "") + (i + 1) + ". " + item.title,
                if (current) "Now playing." else "Tap to play from here; arrows reorder, ✕ removes.")
            if (current) (r.getChildAt(0) as TextView).setTextColor(OsdPort.SELECT)
            r.setOnClickListener {
                deselectSlider()
                cmd(Cmd.SELECT_PLAYLIST, sel.idx)
                cmd(Cmd.TUNE_ITEM, item.position)
            }
            r.addView(miniBtn("▲", i > 0) {
                cmd(Cmd.SELECT_PLAYLIST, sel.idx)
                cmd(Cmd.MOVE_ITEM_UP, item.position)
            })
            r.addView(miniBtn("▼", i < selItems.size - 1) {
                cmd(Cmd.SELECT_PLAYLIST, sel.idx)
                cmd(Cmd.MOVE_ITEM_DOWN, item.position)
            })
            r.addView(miniBtn("✕", true) {
                cmd(Cmd.SELECT_PLAYLIST, sel.idx)
                cmd(Cmd.REMOVE_ITEM, item.position)
            })
        }
    }

    private fun pageLibrarySystem() {
        val s = snap ?: return
        actionRow("Games folder", "Grant a folder; catalogue scans metadata only, never file bytes.") {
            cmd(Cmd.GRANT)
        }
        actionRow("Rescan", "Rescan the granted folder.") { cmd(Cmd.SCAN) }
        actionRow("Open library", "Game cases and videos.") { cmd(Cmd.LIBRARY) }
        noteRow("Catalogue: ${s.i("catCount")} entries, ${s.i("visCount")} shown. BIOS file and Optimize are Phase 2/3 (labelled stub).")
        noteRow("SAF: " + s.s("saf"))
    }

    private fun pageAbout() {
        val s = snap ?: return
        noteRow("Channel 3L 0.6.0 (code 15) — hybrid rebuild: original Channel 3 UI ported directly, Laghu brain inside. Parity target Channel 3 0.2.49.")
        noteRow("Status: " + s.s("status"))
        actionRow("Diagnostics", "Developer section: seams, ceilings, stats.") {
            currentCat = "Diagnostics"; buildRail(); buildPage()
        }
    }

    private fun pageDiagnostics() {
        val s = snap ?: return
        noteRow("Diagnostics / Developer (labelled seams): media events poll-only (~2s); SAF scan poll-only; snapshot caps 300 entries / 400 items; disc stub, no engine (Phase 2); framing values saved, renderer consumer Phase 3; picture floats saved, renderer Phase 2.")
        noteRow("Status: " + s.s("status"))
        noteRow("Media: " + s.s("media"))
        noteRow("SAF: " + s.s("saf"))
        noteRow("Gesture: " + s.s("gesture"))
        noteRow("Restore: " + s.s("restore"))
        noteRow("Stats: " + s.s("stats"))
        actionRow("Read stats", "Refresh extFrame stats.") { cmd(Cmd.READ_STATS) }
        actionRow("Poll media", "Poll player status now.") { cmd(Cmd.POLL_MEDIA) }
        actionRow("Poll SAF", "Poll folder scan now.") { cmd(Cmd.POLL_SAF) }
    }

    // ---- library (original LibraryActivity frame) ----
    private fun openLibrary() {
        touch.releaseAll()
        touch.setPanelOpen(true)
        touch.setPlateGesturesEnabled(false)
        val wrap = FrameLayout(context)
        val root = LinearLayout(context)
        root.orientation = LinearLayout.VERTICAL
        root.setPadding(dp(18), dp(14), dp(18), dp(10))
        root.setBackgroundColor(Color.rgb(6, 10, 11))
        val osd = LinearLayout(context)
        osd.orientation = LinearLayout.VERTICAL
        osd.background = OsdPort.panel(context)
        osd.setPadding(dp(3), dp(3), dp(3), dp(3))
        root.addView(osd, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.MATCH_PARENT))

        val header = LinearLayout(context)
        header.orientation = LinearLayout.HORIZONTAL
        header.gravity = Gravity.CENTER_VERTICAL
        header.background = OsdPort.header(context)
        header.setPadding(dp(14), dp(3), dp(14), dp(3))
        header.addView(TextView(context).apply {
            text = "LIBRARY  —  GAME CASES"
            setTextColor(OsdPort.TEXT); textSize = 17f
            typeface = OsdPort.condensed(true)
        })
        statusLabel = TextView(context).apply {
            setTextColor(OsdPort.DIM_TEXT); textSize = 13f
            typeface = OsdPort.condensed(false)
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
            setPadding(0, dp(6), 0, dp(6))
        }
        val statusLp = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        statusLp.leftMargin = dp(14)
        header.addView(statusLabel, statusLp)
        osd.addView(header)

        val body = LinearLayout(context)
        body.orientation = LinearLayout.HORIZONTAL
        body.setPadding(dp(10), dp(8), dp(10), dp(4))
        val rail = LinearLayout(context)
        rail.orientation = LinearLayout.VERTICAL
        rail.setBackgroundColor(OsdPort.RAIL_BG)
        rail.setPadding(dp(6), dp(8), dp(6), dp(8))
        rail.addView(railButton("GAMES FOLDER") { cmd(Cmd.GRANT) })
        rail.addView(railButton("RESCAN") { cmd(Cmd.SCAN) })
        channelsRailBtn = railButton(if (channelsView) "LIBRARY" else "CHANNELS") {
            channelsView = !channelsView
            channelsRailBtn?.text = if (channelsView) "LIBRARY" else "CHANNELS"
            resetListScroll()
            librarySignature = ""
            snap?.let { refreshLibrary(it) }
        }
        rail.addView(channelsRailBtn)
        rail.addView(View(context), LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        val back = railButton("BACK TO BEDROOM") { cmd(Cmd.HOME) }
        back.setTextColor(OsdPort.TEXT)
        back.background = OsdPort.box(OsdPort.PLASTIC_DARK, OsdPort.PLASTIC, dp(2).toFloat())
        back.gravity = Gravity.CENTER
        rail.addView(back)
        val railScroll = ScrollView(context)
        railScroll.setBackgroundColor(OsdPort.RAIL_BG)
        railScroll.addView(rail, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        body.addView(railScroll, LinearLayout.LayoutParams(dp(168), LinearLayout.LayoutParams.MATCH_PARENT))

        val right = LinearLayout(context)
        right.orientation = LinearLayout.VERTICAL
        right.setPadding(dp(12), 0, 0, 0)
        listBox = LinearLayout(context)
        listBox!!.orientation = LinearLayout.VERTICAL
        listScroll = ScrollView(context).apply {
            isVerticalScrollBarEnabled = true
            isScrollbarFadingEnabled = false
        }
        listScroll!!.addView(listBox, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        right.addView(listScroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        body.addView(right, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f))
        osd.addView(body, LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

        val footer = LinearLayout(context)
        footer.orientation = LinearLayout.HORIZONTAL
        footer.gravity = Gravity.CENTER_VERTICAL
        footer.setPadding(dp(14), dp(2), dp(14), dp(6))
        footer.addView(OsdPort.Glyph(context, OsdPort.Glyph.TRIANGLE, OsdPort.DIM_TEXT))
        footer.addView(footerText(" Back    "))
        footer.addView(OsdPort.Glyph(context, OsdPort.Glyph.CROSS, OsdPort.DIM_TEXT))
        footer.addView(footerText(" Play    + Playlist queues a video"))
        osd.addView(footer)

        wrap.addView(root, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        libraryWrap = wrap
        addView(wrap, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        librarySignature = ""
    }

    private fun railButton(text: String, onTap: () -> Unit): TextView {
        val b = TextView(context).apply {
            this.text = text
            setTextColor(OsdPort.TEXT); textSize = 15f
            typeface = OsdPort.condensed(true)
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(10), 0, dp(6), 0)
            minHeight = dp(38)
            background = OsdPort.box(OsdPort.ROW_BG, 0, dp(2).toFloat())
            setOnClickListener { onTap() }
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(2)
        b.layoutParams = lp
        return b
    }

    private fun smallBtn(text: String, onTap: () -> Unit): TextView {
        val b = TextView(context).apply {
            this.text = text
            setTextColor(OsdPort.TEXT); textSize = 13f
            typeface = OsdPort.condensed(true)
            gravity = Gravity.CENTER
            minHeight = dp(30)
            setPadding(dp(8), dp(3), dp(8), dp(3))
            background = OsdPort.box(OsdPort.PILL_BG, OsdPort.PILL_EDGE, dp(2).toFloat())
            setOnClickListener { onTap() }
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.leftMargin = dp(4)
        b.layoutParams = lp
        return b
    }

    private fun resetListScroll() {
        val sc = listScroll ?: return
        sc.scrollTo(0, 0)
        sc.post { sc.scrollTo(0, 0) }
    }

    private fun clampListScroll() {
        val sc = listScroll ?: return
        val box = listBox ?: return
        sc.post {
            val maxScroll = max(0, box.height - sc.height)
            if (sc.scrollY > maxScroll) sc.scrollTo(0, maxScroll)
        }
    }

    private fun librarySig(s: Snapshot): String = listOf(
        channelsView.toString(), s.s("status"), s.s("query"),
        s.s("kindFilter"), s.s("sortMode"), s.b("favOnly").toString(),
        s.i("catCount").toString(), s.i("visCount").toString(),
        s.i("channel").toString(), s.i("plSel").toString(),
        s.entries.joinToString(";") { "${it.idx},${it.title},${it.kind},${it.fav},${it.resumeMs}" },
        s.playlists.joinToString(";") {
            "${it.channel},${it.name},${it.itemCount},${it.shuffle},${it.repeat},${it.itemIndex}"
        },
        s.items.joinToString(";") { "${it.channel},${it.position},${it.title}" }
    ).joinToString("|")

    private fun refreshLibrary(s: Snapshot) {
        if (libraryWrap == null) return
        val sig = librarySig(s)
        if (sig == librarySignature) return
        librarySignature = sig
        statusLabel?.text = s.s("status")
        if (channelsView) showChannels(s) else showEntries(s)
        clampListScroll()
    }

    private fun listRow(): LinearLayout {
        val item = LinearLayout(context)
        item.orientation = LinearLayout.HORIZONTAL
        item.gravity = Gravity.CENTER_VERTICAL
        item.minimumHeight = dp(38)
        item.setPadding(dp(12), dp(1), dp(8), dp(1))
        item.background = OsdPort.box(OsdPort.ROW_BG, 0, dp(2).toFloat())
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(3)
        item.layoutParams = lp
        listBox?.addView(item)
        return item
    }

    private fun chip(text: String): TextView = TextView(context).apply {
        this.text = text
        setTextColor(OsdPort.DIM_TEXT); textSize = 12f
        typeface = OsdPort.condensed(true)
        gravity = Gravity.CENTER
        minWidth = dp(52)
        setPadding(dp(8), dp(3), dp(8), dp(3))
        background = OsdPort.box(OsdPort.PLASTIC_DARK, OsdPort.PLASTIC, dp(2).toFloat())
    }

    private fun showEntries(s: Snapshot) {
        val box = listBox ?: return
        box.removeAllViews()
        // Search / filter row (adapted addition: brain query,
        // kind filter, sort, favourites from 0.3.5).
        val headRow = LinearLayout(context)
        headRow.orientation = LinearLayout.HORIZONTAL
        headRow.gravity = Gravity.CENTER_VERTICAL
        val head = TextView(context).apply {
            text = "CASES — tap to play; + Playlist queues a video"
            setTextColor(OsdPort.ACCENT); textSize = 14f
            typeface = OsdPort.condensed(true)
            setPadding(0, dp(6), 0, dp(6))
        }
        headRow.addView(head, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        headRow.addView(smallBtn("Search") {
            textDialog("Search catalogue", s.s("query"), false) { q ->
                cmd(Cmd.SEARCH, 0, 0, q)
            }
        })
        headRow.addView(smallBtn("Kind: ${s.s("kindFilter").ifEmpty { "all" }}") {
            cmd(Cmd.CYCLE_KIND)
        })
        headRow.addView(smallBtn("Sort: ${s.s("sortMode").ifEmpty { "name" }}") {
            cmd(Cmd.CYCLE_SORT)
        })
        headRow.addView(smallBtn(if (s.b("favOnly")) "★ Favs" else "☆ Favs") {
            cmd(Cmd.FAVS_ONLY)
        })
        headRow.addView(smallBtn("▶ Play all") {
            choosePlaylist("Play all videos into", allowNew = true) { plIdx ->
                if (plIdx >= 0) cmd(Cmd.PLAY_ALL_VIDEOS_INTO, plIdx)
            }
        })
        headRow.addView(smallBtn("Channels (${s.playlists.size})") {
            channelsView = true
            channelsRailBtn?.text = "LIBRARY"
            resetListScroll()
            librarySignature = ""
            refreshLibrary(s)
        })
        box.addView(headRow)
        if (s.entries.isEmpty()) {
            val empty = TextView(context).apply {
                text = if (s.i("catCount") == 0)
                    "No catalogue yet — GAMES FOLDER to grant, then RESCAN. Metadata only; file bytes are never read by the scan."
                else "Nothing matches the current search/filter."
                setTextColor(OsdPort.DIM_TEXT); textSize = 14f
                typeface = OsdPort.condensed(false)
                setPadding(dp(10), dp(8), dp(10), dp(8))
            }
            box.addView(empty)
            return
        }
        for (e in s.entries) {
            val item = listRow()
            val name = TextView(context).apply {
                text = (if (e.fav) "★ " else "") + e.title
                setTextColor(OsdPort.TEXT); textSize = 16f
                typeface = OsdPort.condensed(false)
                isSingleLine = true
                ellipsize = TextUtils.TruncateAt.END
            }
            item.addView(name, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            item.addView(smallBtn("★") { cmd(Cmd.FAVOURITE, e.idx) })
            if (e.kind == "video" || e.kind == "disc") {
                item.addView(smallBtn("+ Playlist") {
                    choosePlaylist("Add to playlist", allowNew = true) { plIdx ->
                        if (plIdx >= 0) cmd(Cmd.ADD_TO_PLAYLIST, e.idx, plIdx)
                    }
                })
            }
            item.addView(chip(e.kind.uppercase(Locale.US)))
            item.setOnClickListener { cmd(Cmd.PLAY_ENTRY, e.idx) }
        }
        if (s.i("visCount") > s.entries.size) {
            val more = TextView(context).apply {
                text = "Showing ${s.entries.size} of ${s.i("visCount")} (snapshot cap 300, labelled). Narrow the search to see the rest."
                setTextColor(OsdPort.DIM_TEXT); textSize = 13f
                typeface = OsdPort.condensed(false)
                setPadding(dp(10), dp(6), dp(10), dp(6))
            }
            box.addView(more)
        }
    }

    private fun showChannels(s: Snapshot) {
        val box = listBox ?: return
        box.removeAllViews()
        val headRow = LinearLayout(context)
        headRow.orientation = LinearLayout.HORIZONTAL
        headRow.gravity = Gravity.CENTER_VERTICAL
        val head = TextView(context).apply {
            text = "CHANNELS — CH 3 home; playlists CH 4-99.9, decimals like 33.1"
            setTextColor(OsdPort.ACCENT); textSize = 14f
            typeface = OsdPort.condensed(true)
            setPadding(0, dp(6), 0, dp(6))
        }
        headRow.addView(head, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        headRow.addView(smallBtn("+ New playlist") {
            textDialog("New playlist", "", false) { name ->
                cmd(Cmd.CREATE_PLAYLIST, 0, 0, name)
            }
        })
        box.addView(headRow)
        val home = listRow()
        home.addView(TextView(context).apply {
            text = "CH 3 — Console / static (home)"
            setTextColor(OsdPort.TEXT); textSize = 16f
            typeface = OsdPort.condensed(false)
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        home.setOnClickListener { cmd(Cmd.TUNE_CHANNEL, ChannelNumPort.HOME) }
        for (pl in s.playlists) {
            val item = listRow()
            val playingThis = s.i("channel") == pl.channel && s.i("producer") == 3
            item.addView(TextView(context).apply {
                text = (if (playingThis) "▶ " else "") +
                    ChannelNumPort.label(pl.channel) + " — " + pl.name +
                    "  (" + pl.itemCount + " queued)"
                setTextColor(if (playingThis) OsdPort.SELECT else OsdPort.TEXT)
                textSize = 16f
                typeface = OsdPort.condensed(false)
                isSingleLine = true
                ellipsize = TextUtils.TruncateAt.END
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            item.addView(smallBtn("▶ Play") { cmd(Cmd.PLAY_ALL, pl.idx) })
            item.addView(smallBtn("Add") {
                channelsView = false
                channelsRailBtn?.text = "CHANNELS"
                resetListScroll()
                librarySignature = ""
                refreshLibrary(s)
            })
            item.addView(smallBtn("Rename") {
                textDialog("Rename playlist", pl.name, false) { name ->
                    cmd(Cmd.RENAME_PLAYLIST, pl.idx, 0, name)
                }
            })
            item.addView(smallBtn("CH…") {
                textDialog("Channel number (4-99.9, like 33.1)",
                    ChannelNumPort.format(pl.channel), true) { text ->
                    val ch = ChannelNumPort.parse(text)
                    if (ch < 0) {
                        Toast.makeText(context, ChannelNumPort.formatMessage(),
                            Toast.LENGTH_LONG).show()
                    } else {
                        cmd(Cmd.ASSIGN_CH, ch, pl.idx)
                    }
                }
            })
            item.addView(smallBtn(if (pl.shuffle) "Shuf ON" else "Shuf") {
                cmd(Cmd.SHUFFLE, pl.idx)
            })
            item.addView(smallBtn(if (pl.repeat) "Rep ON" else "Rep") {
                cmd(Cmd.REPEAT, pl.idx)
            })
            item.addView(smallBtn("Delete") {
                confirmDialog("Delete playlist?",
                    "${ChannelNumPort.label(pl.channel)} ${pl.name} (${pl.itemCount} queued) will be deleted. Video files are untouched.") {
                    cmd(Cmd.DELETE_PLAYLIST, pl.idx)
                }
            })
            item.setOnClickListener { cmd(Cmd.TUNE_PLAYLIST, pl.idx) }
            val items = s.items.filter { it.channel == pl.channel }.sortedBy { it.position }
            for ((i, qi) in items.withIndex()) {
                val qrow = listRow()
                qrow.setPadding(dp(28), dp(1), dp(8), dp(1))
                qrow.addView(TextView(context).apply {
                    text = "${i + 1}. ${qi.title}"
                    setTextColor(OsdPort.DIM_TEXT); textSize = 14f
                    typeface = OsdPort.condensed(false)
                    isSingleLine = true
                    ellipsize = TextUtils.TruncateAt.END
                }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                qrow.addView(smallBtn("▲") {
                    cmd(Cmd.SELECT_PLAYLIST, pl.idx)
                    cmd(Cmd.MOVE_ITEM_UP, qi.position)
                })
                qrow.addView(smallBtn("▼") {
                    cmd(Cmd.SELECT_PLAYLIST, pl.idx)
                    cmd(Cmd.MOVE_ITEM_DOWN, qi.position)
                })
                qrow.addView(smallBtn("✕") {
                    cmd(Cmd.SELECT_PLAYLIST, pl.idx)
                    cmd(Cmd.REMOVE_ITEM, qi.position)
                })
                qrow.setOnClickListener {
                    cmd(Cmd.SELECT_PLAYLIST, pl.idx)
                    cmd(Cmd.TUNE_ITEM, qi.position)
                }
            }
        }
    }

    // ---- dialogs (original dialogBox/dialogRow/textDialog) ----
    private fun dialogBox(title: String): LinearLayout {
        val box = LinearLayout(context)
        box.orientation = LinearLayout.VERTICAL
        box.background = OsdPort.panel(context)
        box.setPadding(dp(18), dp(14), dp(18), dp(14))
        box.addView(TextView(context).apply {
            text = title.uppercase(Locale.US)
            setTextColor(OsdPort.SELECT); textSize = 18f
            typeface = OsdPort.condensed(true)
            setPadding(0, 0, 0, dp(8))
        })
        return box
    }

    private fun showOsdDialog(box: LinearLayout): Dialog {
        val dialog = Dialog(context)
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
        dialog.setContentView(box)
        dialog.window?.setBackgroundDrawable(
            android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
        dialog.show()
        return dialog
    }

    private fun dialogRow(text: String, onTap: () -> Unit): TextView {
        val b = TextView(context).apply {
            this.text = text
            setTextColor(OsdPort.TEXT); textSize = 16f
            typeface = OsdPort.condensed(false)
            gravity = Gravity.CENTER_VERTICAL
            minHeight = dp(42)
            setPadding(dp(12), dp(4), dp(12), dp(4))
            background = OsdPort.box(OsdPort.ROW_BG, OsdPort.PLASTIC, dp(2).toFloat())
            setOnClickListener { onTap() }
        }
        val lp = LinearLayout.LayoutParams(dp(460), LinearLayout.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(5)
        b.layoutParams = lp
        return b
    }

    private fun choosePlaylist(title: String, allowNew: Boolean, sink: (Int) -> Unit) {
        val s = snap ?: return
        val box = dialogBox(title)
        val dialog = showOsdDialog(box)
        val scroll = ScrollView(context)
        val list = LinearLayout(context)
        list.orientation = LinearLayout.VERTICAL
        for (pl in s.playlists) {
            list.addView(dialogRow(
                ChannelNumPort.label(pl.channel) + " — " + pl.name +
                    "  (" + pl.itemCount + " queued)") {
                dialog.dismiss()
                sink(pl.idx)
            })
        }
        if (allowNew) {
            list.addView(dialogRow("+ New playlist") {
                dialog.dismiss()
                cmd(Cmd.CREATE_PLAYLIST, 0, 0, "")
                Toast.makeText(context,
                    "Playlist created on the lowest free channel — tap + Playlist again to add.",
                    Toast.LENGTH_LONG).show()
                sink(-1)
            })
        }
        list.addView(dialogRow("Cancel") { dialog.dismiss() })
        scroll.addView(list)
        box.addView(scroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, dp(300)))
    }

    private fun textDialog(title: String, initial: String, numeric: Boolean,
                           sink: (String) -> Unit) {
        val box = dialogBox(title)
        val input = EditText(context).apply {
            setText(initial)
            setTextColor(OsdPort.TEXT)
            setHintTextColor(OsdPort.DIM_TEXT)
            textSize = 17f
            isSingleLine = true
            if (numeric) {
                inputType = InputType.TYPE_CLASS_NUMBER or
                    InputType.TYPE_NUMBER_FLAG_DECIMAL
            }
            background = OsdPort.box(OsdPort.ROW_BG, OsdPort.PLASTIC, dp(2).toFloat())
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        box.addView(input, LinearLayout.LayoutParams(dp(460), LinearLayout.LayoutParams.WRAP_CONTENT))
        val dialog = showOsdDialog(box)
        box.addView(dialogRow("OK") {
            dialog.dismiss()
            sink(input.text.toString())
        })
        box.addView(dialogRow("Cancel") { dialog.dismiss() })
        input.requestFocus()
    }

    private fun confirmDialog(title: String, message: String, action: () -> Unit) {
        val box = dialogBox(title)
        box.addView(TextView(context).apply {
            text = message
            setTextColor(OsdPort.TEXT); textSize = 15f
            typeface = OsdPort.condensed(false)
            setPadding(0, 0, 0, dp(10))
        }, LinearLayout.LayoutParams(dp(460), LinearLayout.LayoutParams.WRAP_CONTENT))
        val dialog = showOsdDialog(box)
        box.addView(dialogRow("Yes") {
            dialog.dismiss()
            action()
        })
        box.addView(dialogRow("Cancel") { dialog.dismiss() })
    }

    // ---- video OSD (original buildVideoOsd, compact 68dp) ----
    private fun osdBtn(text: String, onTap: () -> Unit): TextView {
        val b = TextView(context).apply {
            this.text = text
            setTextColor(OsdPort.TEXT)
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, 13f)
            typeface = OsdPort.condensed(true)
            gravity = Gravity.CENTER
            isSingleLine = true
            setPadding(dp(8), dp(2), dp(8), dp(2))
            background = OsdPort.box(OsdPort.ROW_BG, OsdPort.PLASTIC, dp(2).toFloat())
            setOnClickListener { onTap() }
        }
        val lp = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(26))
        lp.rightMargin = dp(5)
        b.layoutParams = lp
        return b
    }

    private fun buildVideoOsd() {
        val box = LinearLayout(context)
        box.orientation = LinearLayout.VERTICAL
        box.background = OsdPort.box(Color.argb(172, 10, 18, 20), OsdPort.PLASTIC, dp(3).toFloat())
        box.setPadding(dp(8), dp(3), dp(8), dp(3))
        vidTitleLabel = TextView(context).apply {
            setTextColor(OsdPort.DIM_TEXT)
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, 12f)
            typeface = OsdPort.condensed(false)
            isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
            gravity = Gravity.CENTER_VERTICAL
            isClickable = false
            isFocusable = false
        }
        box.addView(vidTitleLabel, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(14)))
        val row1 = LinearLayout(context)
        row1.orientation = LinearLayout.HORIZONTAL
        row1.gravity = Gravity.CENTER_VERTICAL
        vidPrevBtn = osdBtn("Prev") { cmd(Cmd.PREV); showVideoOsd() }
        vidSkipBackBtn = osdBtn("-10s") {
            cmd(Cmd.SKIP, -(snap?.i("skipSeconds") ?: 10)); showVideoOsd()
        }
        vidPlayBtn = osdBtn("Pause") { cmd(Cmd.PLAY_PAUSE); showVideoOsd() }
        vidSkipFwdBtn = osdBtn("+10s") {
            cmd(Cmd.SKIP, snap?.i("skipSeconds") ?: 10); showVideoOsd()
        }
        vidNextBtn = osdBtn("Next") { cmd(Cmd.NEXT); showVideoOsd() }
        val framingBtn = osdBtn("Framing") {
            framingEdit = !framingEdit
            touch.setFramingEdit(framingEdit, framingLocked)
            showVideoOsd()
            refreshFramingPanel()
        }
        val stopBtn = osdBtn("Stop") { cmd(Cmd.TUNE_CHANNEL, ChannelNumPort.HOME) }
        row1.addView(vidPrevBtn); row1.addView(vidSkipBackBtn)
        row1.addView(vidPlayBtn); row1.addView(vidSkipFwdBtn)
        row1.addView(vidNextBtn)
        row1.addView(View(context), LinearLayout.LayoutParams(0, dp(1), 1f))
        row1.addView(framingBtn)
        (stopBtn.layoutParams as LinearLayout.LayoutParams).rightMargin = 0
        row1.addView(stopBtn)
        box.addView(row1, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(28)))
        val seekRow = LinearLayout(context)
        seekRow.orientation = LinearLayout.HORIZONTAL
        seekRow.gravity = Gravity.CENTER_VERTICAL
        vidTime = TextView(context).apply {
            setTextColor(OsdPort.TEXT)
            setTextSize(TypedValue.COMPLEX_UNIT_DIP, 12f)
            typeface = OsdPort.condensed(false)
            isSingleLine = true
        }
        seekRow.addView(vidTime, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, dp(20)))
        vidSeek = SeekBar(context).apply {
            max = 1000
            minimumHeight = 0
            setPadding(dp(6), 0, dp(6), 0)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar, progress: Int, fromUser: Boolean) {
                    if (fromUser) {
                        val dur = mediaLong(snap?.s("media") ?: "", "durMs")
                        if (dur > 0) cmd(Cmd.SEEK, (dur * progress / 1000).toInt())
                    }
                    vidOsdHideAt = System.currentTimeMillis() + 4000
                }
                override fun onStartTrackingTouch(bar: SeekBar) { seeking = true }
                override fun onStopTrackingTouch(bar: SeekBar) { seeking = false }
            })
        }
        seekRow.addView(vidSeek, LinearLayout.LayoutParams(0, dp(20), 1f))
        box.addView(seekRow, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(20)))
        box.visibility = View.GONE
        videoOsd = box
        val lp = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT, Gravity.BOTTOM)
        lp.leftMargin = dp(48); lp.rightMargin = dp(48); lp.bottomMargin = dp(8)
        addView(box, lp)
        buildFramingPanel()
    }

    private fun buildFramingPanel() {
        val box = LinearLayout(context)
        box.orientation = LinearLayout.VERTICAL
        box.background = OsdPort.box(Color.argb(172, 10, 18, 20), OsdPort.PLASTIC, dp(3).toFloat())
        box.setPadding(dp(8), dp(4), dp(8), dp(4))
        box.visibility = View.GONE
        framingPanel = box
        val lp = LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        lp.bottomMargin = dp(84)
        addView(box, lp)
    }

    private fun refreshFramingPanel() {
        val box = framingPanel ?: return
        box.removeAllViews()
        if (!framingEdit) {
            box.visibility = View.GONE
            return
        }
        box.visibility = View.VISIBLE
        val row1 = LinearLayout(context)
        row1.orientation = LinearLayout.HORIZONTAL
        row1.gravity = Gravity.CENTER_VERTICAL
        for (mode in arrayOf("Fit", "Fill", "Crop")) {
            val b = osdBtn(mode) { frameMode = mode; refreshFramingPanel() }
            if (mode == frameMode) b.setTextColor(OsdPort.SELECT)
            row1.addView(b)
        }
        row1.addView(osdBtn("Zoom -") {
            frameZoomPct = max(50, frameZoomPct - 5); refreshFramingPanel()
        })
        row1.addView(TextView(context).apply {
            text = "$frameZoomPct%"
            setTextColor(OsdPort.TEXT); textSize = 13f
            typeface = OsdPort.condensed(true)
            gravity = Gravity.CENTER
            minWidth = dp(48)
        })
        row1.addView(osdBtn("Zoom +") {
            frameZoomPct = min(300, frameZoomPct + 5); refreshFramingPanel()
        })
        row1.addView(osdBtn("Reset") {
            frameMode = "Fit"; frameZoomPct = 100
            cmd(Cmd.FRAMING_PAN, 0, 0)
            refreshFramingPanel()
        })
        row1.addView(osdBtn(if (framingLocked) "Unlock" else "Lock") {
            framingLocked = !framingLocked
            touch.setFramingEdit(framingEdit, framingLocked)
            refreshFramingPanel()
        })
        box.addView(row1)
        val row2 = LinearLayout(context)
        row2.orientation = LinearLayout.HORIZONTAL
        row2.gravity = Gravity.CENTER_VERTICAL
        row2.addView(osdBtn("◀") { nudgePan(-60, 0) })
        row2.addView(osdBtn("▲") { nudgePan(0, -60) })
        row2.addView(osdBtn("▼") { nudgePan(0, 60) })
        row2.addView(osdBtn("▶") { nudgePan(60, 0) })
        row2.addView(TextView(context).apply {
            text = "Drag to pan, pinch to zoom. Framing saved; renderer applies it in Phase 3 (labelled)."
            setTextColor(OsdPort.DIM_TEXT); textSize = 12f
            typeface = OsdPort.condensed(false)
        })
        box.addView(row2)
    }

    private fun nudgePan(dxMilli: Int, dyMilli: Int) {
        val s = snap ?: return
        cmd(Cmd.FRAMING_PAN,
            (s.i("frameX") + dxMilli).coerceIn(-1000, 1000),
            (s.i("frameY") + dyMilli).coerceIn(-1000, 1000))
    }

    private fun showVideoOsd() {
        vidOsdHideAt = System.currentTimeMillis() + 4000
        videoOsd?.visibility = View.VISIBLE
    }

    private fun mediaLong(media: String, key: String): Long {
        val idx = media.indexOf("$key=")
        if (idx < 0) return 0L
        val rest = media.substring(idx + key.length + 1)
        val num = rest.takeWhile { it.isDigit() || it == '-' }
        return num.toLongOrNull() ?: 0L
    }

    private fun fmtTime(ms: Long): String {
        if (ms < 0) return "0:00"
        val totalSec = ms / 1000
        val h = totalSec / 3600
        val m = (totalSec % 3600) / 60
        val sec = totalSec % 60
        return if (h > 0) String.format(Locale.US, "%d:%02d:%02d", h, m, sec)
        else String.format(Locale.US, "%d:%02d", m, sec)
    }

    private fun updateVideoOsd(s: Snapshot) {
        val box = videoOsd ?: return
        val video = s.i("producer") == 3 && s.s("screen") == "home"
        if (!video) {
            box.visibility = View.GONE
            if (framingEdit) {
                framingEdit = false
                touch.setFramingEdit(false, framingLocked)
                refreshFramingPanel()
            }
            return
        }
        val skip = s.i("skipSeconds")
        vidSkipBackBtn?.text = "-${skip}s"
        vidSkipFwdBtn?.text = "+${skip}s"
        vidTitleLabel?.text = s.s("currentTitle")
        vidPlayBtn?.text = if (s.b("play")) "Pause" else "Play"
        val pl = s.playlists.firstOrNull { it.channel == s.i("channel") }
        val hasQueue = pl != null && pl.itemCount > 1
        vidPrevBtn?.alpha = if (hasQueue) 1f else 0.35f
        vidNextBtn?.alpha = if (hasQueue) 1f else 0.35f
        val pos = mediaLong(s.s("media"), "posMs")
        val dur = mediaLong(s.s("media"), "durMs")
        vidTime?.text = fmtTime(pos) + " / " + fmtTime(dur)
        if (!seeking && dur > 0) {
            vidSeek?.progress = (pos * 1000 / dur).toInt().coerceIn(0, 1000)
        }
        if (!s.b("play") || framingEdit ||
            System.currentTimeMillis() < vidOsdHideAt
        ) {
            box.visibility = View.VISIBLE
        } else {
            box.visibility = View.GONE
        }
    }

    // ---- control edit bar ----
    private fun buildEditBar() {
        val bar = LinearLayout(context)
        bar.orientation = LinearLayout.HORIZONTAL
        bar.gravity = Gravity.CENTER_VERTICAL
        bar.background = OsdPort.box(Color.argb(200, 10, 18, 20), OsdPort.PLASTIC, dp(3).toFloat())
        bar.setPadding(dp(10), dp(4), dp(10), dp(4))
        bar.visibility = View.GONE
        editBarLabel = TextView(context).apply {
            setTextColor(OsdPort.TEXT); textSize = 14f
            typeface = OsdPort.condensed(true)
        }
        bar.addView(editBarLabel, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        bar.addView(osdBtn("-") { touch.stepSelectedSize(-1) })
        bar.addView(osdBtn("+") { touch.stepSelectedSize(1) })
        bar.addView(osdBtn("Reset") { touch.resetLayout() })
        val done = osdBtn("Done") {
            touch.setEditMode(false)
            refreshEditBar()
        }
        (done.layoutParams as LinearLayout.LayoutParams).rightMargin = 0
        bar.addView(done)
        editBar = bar
        val lp = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT, Gravity.BOTTOM)
        lp.leftMargin = dp(48); lp.rightMargin = dp(48); lp.bottomMargin = dp(8)
        addView(bar, lp)
    }

    private fun refreshEditBar() {
        val bar = editBar ?: return
        if (!touch.isEditMode()) {
            bar.visibility = View.GONE
            return
        }
        bar.visibility = View.VISIBLE
        editBarLabel?.text = touch.selectedName() + "  " +
            touch.selectedSizePercent() + "% — drag to move, tap to select"
    }

    companion object {
        // Original categories + Diagnostics (brief: Diagnostics/
        // Developer section inside Settings, labelled addition).
        private val CATEGORIES = arrayOf(
            "Picture", "Sound", "Controls", "Haptics", "Saves", "Core",
            "Video Player", "Channels", "Library & System", "About",
            "Diagnostics"
        )
    }
}
