package app.airkeys

import android.os.Build
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.WindowManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.airkeys.core.Action
import app.airkeys.core.AirkeysCore
import app.airkeys.core.CameraAbilities
import app.airkeys.core.CameraControl
import app.airkeys.core.CameraPlanes
import app.airkeys.core.CodeArea
import app.airkeys.core.Haptic
import app.airkeys.core.Request
import app.airkeys.core.Update
import app.airkeys.core.ViewModel

/** The core lives as long as the process: the wallet stays open while the app is in the background. */
object Airkeys {
    val core: AirkeysCore by lazy { AirkeysCore() }

    // What the core last asked of the window and the camera. It asks only when that changes,
    // so an Activity made again (a new locale, font size) must start where the last one was —
    // above all, still blocking screenshots of a phrase.
    internal var camera = false
    internal var awake = false
    internal var private = false
}

/**
 * The Android side of the core: performs what it asks (camera, screen), reports the radios,
 * and holds the newest view for Compose. Which screen, what it says and what may be signed
 * are the core's decisions. Nothing is stored: the phrase lives in the core's memory.
 */
class Shell(private val activity: MainActivity) : CameraLink {
    private val core = Airkeys.core

    var view: ViewModel by mutableStateOf(core.view())
        private set
    /** The core wants the camera on (the scan screen shows the preview then). */
    var cameraOn: Boolean by mutableStateOf(Airkeys.camera)
        private set

    init {
        window(awake = Airkeys.awake, private = Airkeys.private)
    }

    /** Sends an action; returns the view it led to (the phrase field reads its text from it). */
    fun dispatch(action: Action): ViewModel {
        apply(core.dispatch(action))
        return view
    }

    /** The next frame of the code on screen, from any thread (the code's builder). */
    fun codeFrame(area: CodeArea) = core.codeFrame(area)

    /** A message that arrived without the camera (test hook, debug builds). */
    fun deliver(message: ByteArray) {
        apply(core.deliver(message))
    }

    private var statsAt = 0L

    /** A camera frame, on the camera thread, read by the core where it lies. */
    override fun frame(planes: CameraPlanes) {
        val update = core.scanPlanes(planes)
        if (BuildConfig.TEST_HOOKS) stats()
        update ?: return
        activity.runOnUiThread { apply(update) }
    }

    override fun cameraOpened(abilities: CameraAbilities) = core.cameraOpened(abilities)

    override fun cameraControl(): CameraControl = core.cameraControl()

    override fun cameraEvents(): List<String> = core.cameraEvents()

    /**
     * Debug builds: once a second while a code is read, one line of numbers (`adb logcat -s
     * airkeys-scan`), never anything of what is read. px/cell is the camera pixels a cell;
     * cw the codewords decoded of those in the frames first seen in the last second.
     */
    private fun stats() {
        val now = System.nanoTime()
        if (now - statsAt < 1_000_000_000L) return
        statsAt = now
        val r = core.scanReport() ?: return
        val grid = if (r.gridX > 0u) "${r.gridX}x${r.gridY}" else "-"
        val cw = if (r.codewordsTotal > 0u) "${r.codewordsOk}/${r.codewordsTotal} (${r.codewordsOk.toLong() * 100 / r.codewordsTotal.toLong()}%)" else "-"
        // no format pattern: a value with a % in it (the share above, a tip) cannot break the line
        fun d(v: Float, places: Int = 1) = java.math.BigDecimal(v.toDouble()).setScale(places, java.math.RoundingMode.HALF_UP).toPlainString()
        val held = if (r.exposureHeld) "held req ${r.exposureReqNs.toLong() / 1000} us iso ${r.isoReq}" else "auto"
        val tip = if (r.tip.isNotEmpty()) " | tip: ${r.tip}" else ""
        Log.d(
            ScanCamera.TAG,
            "frame ${r.frameWidth}x${r.frameHeight} cam ${d(r.cameraFps)} fps dropped ${r.dropped} | got exp ${r.exposureNs.toLong() / 1000} us iso ${r.iso} $held | " +
                "located ${r.located}/${r.scans} grid $grid px/cell ${d(r.cellPx)} sender ${d(r.senderFps)} fps seen ${(r.captured * 100).toInt()}% | cw $cw | " +
                "scan ${d(r.scanMsMean)}/${d(r.scanMsMax)} ms on ${r.scannedWidth}x${r.scannedHeight} x${d(r.scannedScale, 2)} | ${r.received}/${r.needed}$tip",
        )
    }

    private fun apply(update: Update) {
        if (update.view.rev >= view.rev) view = update.view
        for (r in update.requests) perform(r)
    }

    private fun perform(r: Request) {
        when (r) {
            is Request.Camera -> {
                Airkeys.camera = r.on
                cameraOn = r.on
            }
            is Request.KeepScreenOn -> {
                Airkeys.awake = r.on
                window(awake = r.on, private = Airkeys.private)
            }
            is Request.Private -> {
                Airkeys.private = r.on
                window(awake = Airkeys.awake, private = r.on)
            }
            is Request.Haptic -> activity.window.decorView.performHapticFeedback(
                when {
                    Build.VERSION.SDK_INT < 30 -> HapticFeedbackConstants.LONG_PRESS
                    r.kind == Haptic.SUCCESS -> HapticFeedbackConstants.CONFIRM
                    r.kind == Haptic.ERROR -> HapticFeedbackConstants.REJECT
                    else -> HapticFeedbackConstants.LONG_PRESS
                },
            )
        }
    }

    private fun window(awake: Boolean, private: Boolean) {
        val window = activity.window
        val flags = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (awake) window.addFlags(flags) else window.clearFlags(flags)
        // full brightness helps a camera read the code on this screen
        window.attributes = window.attributes.apply {
            screenBrightness = if (awake) WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_FULL else WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
        // debug builds too: the store screenshots never show a phrase, and the check of this
        // protection (scripts/check-protections.sh) runs on a debug build
        val secure = WindowManager.LayoutParams.FLAG_SECURE
        if (private) window.addFlags(secure) else window.clearFlags(secure)
    }

    /** Reports the radios to the core while the app is in sight (see [Radios]). */
    val radios = Radios(activity) { dispatch(it) }
}
