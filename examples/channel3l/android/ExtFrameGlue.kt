package app.channel3l

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Surface
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.exoplayer.ExoPlayer

// Channel 3L glue (bundle 1.1): app-side producers behind
// Laghu's generic extFrame slot. Kind is opaque to Laghu:
// 0 = none (blank glass: OFF / item error, decided),
// 1 = generated pattern (CH 3 home / game stub),
// 2 = generated snow (unassigned channel: ~380ms static
// burst then snow; plate/static art is bundle 1.2b),
// 3 = Media3
// headless ExoPlayer (seam 0.2, adapted from the device-proven
// bench glue; bench kind 2 MediaPlayer dropped, labelled).
// Laghu owns all policy (catalogue, channels, tuner, resume);
// this glue owns the one player and executes one item at a
// time. Events poll-only (labelled ceiling); background pauses
// (Phase 3 decision deferred, labelled in status).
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
            2 -> startSnow(surface)
            3 -> {
                // The attach surface is handed to the player for
                // this attach only; it is never cached across
                // attaches (the host recreates SurfaceTexture+
                // Surface on producer switch, seam 0.1.2).
                Media3Controller.attach(context, surface)
                status = "glue media3 attached slot=$slot"
            }
            else -> status = "glue kind=$kind none"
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
        // Media3: pause + clear the video surface. The one player
        // is kept across producer switches (paused, surface
        // cleared) and reused per load via setMediaItem, so item
        // and producer switches leak neither players nor surfaces;
        // it is released only with the process in this bench.
        Media3Controller.detach()
    }

    private fun startPattern(surface: Surface) {
        patternRunning = true
        status = "glue pattern running"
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
                        // Moving box: position proves liveness and
                        // makes a frozen or ghost frame obvious.
                        val box = h * 0.18f
                        val travel = (frame % 120).toFloat() / 120f
                        val bx = travel * (w - box)
                        paint.color = Color.WHITE
                        canvas.drawRect(bx, h * 0.74f, bx + box, h * 0.74f + box, paint)
                        paint.color = Color.BLACK
                        paint.textSize = h * 0.09f
                        canvas.drawText("frame " + frame, w * 0.04f, h * 0.95f, paint)
                        paint.color = Color.WHITE
                        canvas.drawText("Channel 3L pattern 640x480", w * 0.04f, h * 0.12f, paint)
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

    // Snow producer (bundle 1.2a): unassigned channel. First
    // ~380ms is a high-contrast static burst, then calmer
    // snow, matching original behaviour timing; the art is
    // generated noise, labelled — plate/static visual parity
    // is bundle 1.2b. Blank glass (kind 0) stays item-error.
    private fun startSnow(surface: Surface) {
        patternRunning = true
        status = "glue snow running (static burst 380ms)"
        val thread = Thread {
            val paint = Paint()
            paint.isFilterBitmap = false
            val rnd = java.util.Random()
            // Small noise bitmap scaled up: first frame posts
            // immediately (the old per-cell drawRect loop was
            // ~8.5k rects/frame and could leave the previous
            // producer's frame up while it ground through).
            val nw = 320
            val nh = 240
            val bmp = android.graphics.Bitmap.createBitmap(nw, nh, android.graphics.Bitmap.Config.ARGB_8888)
            val pixels = IntArray(nw * nh)
            val startMs = System.currentTimeMillis()
            while (patternRunning) {
                val t0 = System.nanoTime()
                var canvas: Canvas? = null
                try {
                    val burst = System.currentTimeMillis() - startMs < 380L
                    // Era snow (original BedroomRenderer uMode=2
                    // adapted): fine grain mixed 0.35 with coarse
                    // blocks, gain 0.62, slow rolling bar.
                    val rollY = ((System.currentTimeMillis() / 28L) % nh).toInt()
                    for (y in 0 until nh) {
                        val bar = if (kotlin.math.abs(y - rollY) < 14) 26 else 0
                        for (x in 0 until nw) {
                            val fine = rnd.nextInt(256)
                            val coarse = ((x / 4 + y / 4 * 80) * 1103515245 +
                                (System.currentTimeMillis() / 90L).toInt() * 12345) ushr 16 and 0xFF
                            var v = ((fine * 0.65f + coarse * 0.35f) * 0.62f).toInt() + bar
                            if (burst) v = if (rnd.nextBoolean()) 235 else 15
                            if (rnd.nextInt(400) == 0) v = 255
                            v = v.coerceIn(0, 255)
                            pixels[y * nw + x] = Color.rgb(v, v, v)
                        }
                    }
                    bmp.setPixels(pixels, 0, nw, 0, 0, nw, nh)
                    canvas = surface.lockCanvas(null)
                    if (canvas != null) {
                        canvas.drawBitmap(bmp, null, android.graphics.Rect(0, 0, canvas.width, canvas.height), paint)
                        // No burst text: green OSD is host-drawn
                        // (GreenOsdView), never baked into snow.
                    }
                } catch (e: Throwable) {
                    if (patternRunning) {
                        status = "glue snow error " + e.javaClass.simpleName + ":" + e.message
                        Log.w("ExtFrameGlue", "snow draw failed", e)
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

// Facade glue (seam 0.2): typed methods on the LaghuAppFacade
// object Laghu's generated host dispatch reflectively calls for
// facade names the host template does not implement (the
// convention from Laghu main: fun <name>(context: Context, ...):
// <ret>). mediaCmd carries load|<uri>|<startMs>|<play 0/1>,
// play|<resumeMs>, pause, seek|<ms>, status and returns the
// status string;
// mediaPosition returns the position in ms as a Long for the
// declared Int. No matching method keeps the host's labelled
// PARTIAL stub.
object LaghuAppFacade {
    fun mediaCmd(context: Context, cmd: String): String {
        // Hybrid face (0.6.0): Laghu pushes ui| snapshots
        // through mediaCmd; route to the ported original UI.
        if (cmd.startsWith("ui|")) {
            HybridUi.update(cmd)
            return "ui snapshot delivered"
        }
        return Media3Controller.command(context, cmd)
    }

    fun mediaPosition(context: Context): Long =
        Media3Controller.positionMs(context)
}

// The one shared Media3 controller: ExtFrameGlue kind-3
// attach/detach and LaghuAppFacade commands act on the same player.
// All player access is serialised onto the main looper (the
// player's looper); facade dispatch already runs there, extFrame
// attach/detach may arrive on the GL thread and are posted in
// order. The attach Surface is never stored in a field.
object Media3Controller {
    private const val TAG = "Media3Controller"
    private val main = Handler(Looper.getMainLooper())

    // Main-thread only.
    private var player: ExoPlayer? = null

    @Volatile var status: String =
        "media3 idle (no load yet) background=pause-on-background(Phase3-deferred) events=poll-only(labelled)"
        private set
    @Volatile private var lastError: String = ""
    @Volatile private var positionSnapshotMs: Long = 0
    @Volatile private var attached: Boolean = false
    @Volatile private var wantPlay: Boolean = false
    @Volatile private var currentUri: String = ""
    // load|<uri>|<startMs>|<play> received while not attached;
    // applied on the next kind-3 attach. Never plays audio-only
    // behind another producer.
    @Volatile private var pendingLoad: String? = null

    fun attach(context: Context, surface: Surface) {
        runOnMain("attach") {
            val p = ensurePlayer(context)
            attached = true
            p.setVideoSurface(surface)
            val pending = pendingLoad
            if (pending != null) {
                pendingLoad = null
                applyLoad(pending)
            } else if (wantPlay && p.currentMediaItem != null &&
                p.playbackState != Player.STATE_ENDED && lastError.isEmpty()
            ) {
                // Background/rotation return: surface re-attached,
                // resume where Laghu's play intent left it.
                p.play()
            }
            refreshStatus("attach")
        }
    }

    fun detach() {
        runOnMain("detach") {
            attached = false
            player?.let { p ->
                positionSnapshotMs = p.currentPosition
                p.pause()
                p.clearVideoSurface()
            }
            refreshStatus("detach-paused")
        }
    }

    fun command(context: Context, cmd: String): String {
        runOnMain("cmd") {
            val parts = cmd.split("|")
            when (parts.getOrElse(0) { "" }) {
                "load" -> {
                    if (parts.size < 4) {
                        lastError = "malformed load cmd: $cmd"
                        Log.w(TAG, lastError)
                    } else if (!attached) {
                        pendingLoad = cmd
                        wantPlay = parts[3] == "1"
                        currentUri = parts[1]
                    } else {
                        ensurePlayer(context)
                        applyLoad(cmd)
                    }
                }
                "play" -> {
                    // Laghu's policy position rides the command
                    // (play|<resumeMs>): PLAY resumes where Laghu
                    // says, never restarts. Bench 0.2.0 sent a bare
                    // "play", so after background return the reload
                    // paths below restarted at posMs=0 with
                    // resumeMs=2505 ignored (device FAIL
                    // 2026-12-20). resumeMs<0 = absent (bare play:
                    // no Laghu position named).
                    wantPlay = true
                    val resumeMs = (parts.getOrNull(1)?.toLongOrNull() ?: -1L)
                    val pending = pendingLoad
                    val p = player
                    if (pending != null) {
                        // Load still queued for attach: PLAY names
                        // the resume position and play intent on it.
                        val pp = pending.split("|").toMutableList()
                        if (pp.size >= 4) {
                            if (resumeMs >= 0) pp[2] = resumeMs.toString()
                            pp[3] = "1"
                            pendingLoad = pp.joinToString("|")
                        }
                    } else if (!attached) {
                        // PLAY while detached (background return
                        // before re-attach): queue the resume load
                        // for attach instead of playing audio-only
                        // behind another producer or losing the
                        // position. Surface is never cached; the
                        // load applies to the fresh attach surface.
                        if (currentUri.isNotEmpty() && resumeMs >= 0) {
                            pendingLoad = "load|" + currentUri + "|" + resumeMs + "|1"
                        } else if (currentUri.isEmpty()) {
                            lastError = "play with no item loaded (labelled)"
                            Log.w(TAG, lastError)
                        }
                    } else if (p != null) {
                        when {
                            p.playbackState == Player.STATE_ENDED -> {
                                p.seekTo(if (resumeMs >= 0) resumeMs else 0L)
                                p.play()
                            }
                            p.playbackState == Player.STATE_IDLE ||
                                lastError.isNotEmpty() -> {
                                // Reload path (error retry, or idle
                                // after background detach): re-prepare
                                // at Laghu's resumeMs, not from 0.
                                if (currentUri.isNotEmpty() && resumeMs >= 0) {
                                    lastError = ""
                                    p.setMediaItem(MediaItem.fromUri(currentUri), resumeMs)
                                }
                                p.prepare()
                                p.play()
                            }
                            else -> {
                                // READY/BUFFERING: Laghu's resumeMs
                                // wins when it names a position (same
                                // bench rule as applyLoad); resumeMs=0
                                // or absent keeps the player's retained
                                // position, so in-app pause/play stays
                                // exact.
                                if (resumeMs > 0) p.seekTo(resumeMs)
                                p.play()
                            }
                        }
                    } else if (currentUri.isEmpty()) {
                        lastError = "play with no item loaded (labelled)"
                        Log.w(TAG, lastError)
                    }
                }
                "pause" -> {
                    wantPlay = false
                    player?.let { p ->
                        positionSnapshotMs = p.currentPosition
                        p.pause()
                    }
                }
                "seek" -> {
                    val ms = (parts.getOrNull(1)?.toLongOrNull() ?: 0L).coerceAtLeast(0L)
                    val pending = pendingLoad
                    if (pending != null) {
                        val pp = pending.split("|").toMutableList()
                        if (pp.size >= 4) {
                            pp[2] = ms.toString()
                            pendingLoad = pp.joinToString("|")
                        }
                    } else {
                        player?.seekTo(ms)
                        positionSnapshotMs = ms
                    }
                }
                "seekrel" -> {
                    // Relative skip (0.6.0 video OSD): Laghu
                    // captures resume first (cmd 46), glue only
                    // moves the player.
                    val delta = parts.getOrNull(1)?.toLongOrNull() ?: 0L
                    val pending = pendingLoad
                    if (pending != null) {
                        val pp = pending.split("|").toMutableList()
                        if (pp.size >= 4) {
                            val cur = pp[2].toLongOrNull() ?: 0L
                            pp[2] = (cur + delta).coerceAtLeast(0L).toString()
                            pendingLoad = pp.joinToString("|")
                        }
                    } else {
                        player?.let { p ->
                            val target = (p.currentPosition + delta)
                                .coerceAtLeast(0L)
                            p.seekTo(target)
                            positionSnapshotMs = target
                        }
                    }
                }
                "status" -> Unit
                else -> {
                    lastError = "unknown media cmd: $cmd"
                    Log.w(TAG, lastError)
                }
            }
            refreshStatus("cmd:" + parts.getOrElse(0) { "" })
        }
        return status
    }

    fun positionMs(context: Context): Long {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            try {
                player?.let { positionSnapshotMs = it.currentPosition }
            } catch (e: Throwable) {
                lastError = "position read failed " + e.javaClass.simpleName + ":" + e.message
                Log.w(TAG, "position read failed", e)
            }
        }
        return positionSnapshotMs
    }

    // Main thread only. One player, reused per load.
    private fun ensurePlayer(context: Context): ExoPlayer {
        player?.let { return it }
        val attrs = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE)
            .build()
        // Audio focus handling is ExoPlayer's default via
        // setAudioAttributes(attrs, handleAudioFocus=true);
        // becoming-noisy pauses (headphone unplug), labelled.
        val p = ExoPlayer.Builder(context.applicationContext)
            .setLooper(Looper.getMainLooper())
            .setAudioAttributes(attrs, true)
            .setHandleAudioBecomingNoisy(true)
            .build()
        p.addListener(object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                lastError = "errorCode=" + error.errorCodeName +
                    " message=" + (error.message ?: "")
                Log.w(TAG, "player error " + lastError, error)
                refreshStatus("player-error")
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_READY) lastError = ""
                if (playbackState == Player.STATE_ENDED) {
                    // No auto-advance in glue: Laghu's tuner
                    // decides next on poll (labelled ceiling).
                    positionSnapshotMs = p.currentPosition
                }
                refreshStatus("state-changed")
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                refreshStatus("playing-changed")
            }

            override fun onVideoSizeChanged(videoSize: VideoSize) {
                refreshStatus("video-size")
            }
        })
        player = p
        return p
    }

    // Main thread only; attached. cmd = load|<uri>|<startMs>|<play>
    private fun applyLoad(cmd: String) {
        val parts = cmd.split("|")
        val uri = parts[1]
        val startMs = (parts[2].toLongOrNull() ?: 0L).coerceAtLeast(0L)
        val play = parts[3] == "1"
        wantPlay = play
        val p = player ?: return
        if (uri == currentUri && startMs == 0L && p.currentMediaItem != null && lastError.isEmpty()) {
            // startMs>0 (restore/resume load) falls through to
            // setMediaItem(uri, startMs) below: a same-item
            // seekTo can be lost if the player was idle/ended/
            // not yet prepared (0.3.2 device FAIL: restored
            // same video at the beginning).
            // Same item re-selected (producer switch back, Media3
            // re-tap): Laghu's resumeMs wins when it names a
            // position; startMs=0 keeps the player's position so
            // a switch away and back resumes instead of
            // restarting (labelled bench rule).
            if (startMs > 0) p.seekTo(startMs)
            if (p.playbackState == Player.STATE_ENDED && play) p.seekTo(startMs)
            if (p.playbackState == Player.STATE_IDLE) p.prepare()
        } else {
            currentUri = uri
            lastError = ""
            p.setMediaItem(MediaItem.fromUri(uri), startMs)
            p.prepare()
        }
        p.playWhenReady = play
        positionSnapshotMs = p.currentPosition
    }

    private fun runOnMain(label: String, block: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            try {
                block()
            } catch (e: Throwable) {
                lastError = label + " failed " + e.javaClass.simpleName + ":" + e.message
                Log.w(TAG, label + " failed", e)
                refreshStatus(label + "-error")
            }
        } else {
            // Posted in order with other attach/detach/cmd work;
            // the returned status is the pre-post snapshot and
            // says so (labelled, never a fake fresh read).
            main.post {
                try {
                    block()
                } catch (e: Throwable) {
                    lastError = label + " failed " + e.javaClass.simpleName + ":" + e.message
                    Log.w(TAG, label + " failed", e)
                    refreshStatus(label + "-error")
                }
            }
            status = status + " queuedToMain=" + label + "(labelled)"
        }
    }

    // Main thread only (listener + runOnMain callers).
    private fun refreshStatus(action: String) {
        val p = player
        val stateName = when (p?.playbackState) {
            Player.STATE_IDLE -> "IDLE"
            Player.STATE_BUFFERING -> "BUFFERING"
            Player.STATE_READY -> "READY"
            Player.STATE_ENDED -> "ENDED"
            else -> "NO-PLAYER"
        }
        if (p != null) positionSnapshotMs = p.currentPosition
        val dur = p?.duration ?: C.TIME_UNSET
        val vs = p?.videoSize
        status = "media3 action=" + action +
            " state=" + stateName +
            " playing=" + (p?.isPlaying ?: false) +
            " posMs=" + positionSnapshotMs +
            " durMs=" + (if (dur == C.TIME_UNSET) "unset" else dur.toString()) +
            " bufferedMs=" + (p?.bufferedPosition ?: 0) +
            " video=" + (vs?.width ?: 0) + "x" + (vs?.height ?: 0) +
            " uri=" + currentUri.ifEmpty { "none" } +
            " attached=" + attached +
            " wantPlay=" + wantPlay +
            " pendingLoad=" + (pendingLoad != null) +
            (if (lastError.isEmpty()) "" else " ERROR " + lastError) +
            " background=pause-on-background(Phase3-deferred)" +
            " events=poll-only(labelled)"
    }
}
