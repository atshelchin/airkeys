package app.airkeys

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.hardware.camera2.params.StreamConfigurationMap
import android.util.Log
import android.util.Range
import android.util.Size
import androidx.annotation.OptIn
import androidx.camera.camera2.interop.Camera2CameraControl
import androidx.camera.camera2.interop.Camera2CameraInfo
import androidx.camera.camera2.interop.Camera2Interop
import androidx.camera.camera2.interop.CaptureRequestOptions
import androidx.camera.camera2.interop.ExperimentalCamera2Interop
import androidx.camera.core.Camera
import androidx.camera.core.CameraInfo
import androidx.camera.core.CameraSelector
import androidx.camera.core.FocusMeteringAction
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceOrientedMeteringPointFactory
import androidx.camera.core.resolutionselector.AspectRatioStrategy
import androidx.camera.core.resolutionselector.ResolutionFilter
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import app.airkeys.core.CameraAbilities
import app.airkeys.core.CameraControl
import app.airkeys.core.CameraExposure
import app.airkeys.core.CameraPlanes
import app.airkeys.core.PlaneAt
import com.sun.jna.Native
import com.sun.jna.Pointer
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** What the camera needs of the core: frames in, what the camera can do, what to set. */
interface CameraLink {
    fun frame(planes: CameraPlanes)
    fun cameraOpened(abilities: CameraAbilities)
    fun cameraControl(): CameraControl
    /** What happened to the exposure and the focus since last asked, one line each (debug logs). */
    fun cameraEvents(): List<String>
}

/**
 * The back camera for reading codes (the web app's, or a SeedQR): a preview to aim with, and
 * Y′CbCr frames the core reads where they lie (their buffers' addresses, no copy), deciding
 * everything else. When the core is still busy with one frame, CameraX drops the next
 * (keep-only-latest), so scanning paces itself.
 *
 * Frames are as large as the camera gives at a full frame rate, up to about nine megapixels:
 * a laptop's code at the web app's default speed is 313 cells across, and the phone held
 * upright puts them on the picture's short side, which must be about 1900 pixels for six a
 * cell ([rank]). The core reads only the part with the code, scaled to six pixels a cell.
 *
 * The frame rate is steady (a fixed range where the camera has one), and the exposure, focus
 * and a faster rate are the core's call ([CameraLink.cameraControl]): the core holds the
 * exposure short while a code is in view, and gives it back when the code has gone.
 *
 * The preview has the frames' shape, so the core's outline of the code, a fraction of the
 * frame, lies on the code in the preview.
 */
@OptIn(ExperimentalCamera2Interop::class)
class ScanCamera(private val owner: LifecycleOwner, private val link: CameraLink, private val onError: (detail: String) -> Unit) {
    private val worker = Executors.newSingleThreadExecutor()
    private var provider: ProcessCameraProvider? = null
    @Volatile private var camera: Camera? = null
    @Volatile private var analysis: ImageAnalysis? = null
    /** Set by [stop], on the main thread like the start below: a camera stopped before it was ready never starts. */
    private var stopped = false

    // what the last capture result said (the session's callback thread)
    @Volatile private var exposureNs = 0L
    @Volatile private var iso = 0
    @Volatile private var skewNs = 0L
    @Volatile private var frameNs = 0L

    /**
     * What the last few capture results said, by sensor timestamp (`results` guards it): the
     * core meters only frames taken with the exposure it last asked for, and the newest result
     * may be another frame's.
     */
    private val results = Any()
    private val resultAt = LongArray(16)
    private val resultExp = LongArray(16)
    private val resultIso = IntArray(16)
    private var resultNext = 0

    /**
     * Debug builds: an exposure forced from adb, whatever the core wants, to try a camera's
     * manual exposure with no code in view (µs and ISO; null: the core's).
     *
     *     adb shell am broadcast -a app.airkeys.debug.EXPOSURE -p app.airkeys --ei us 1000 --ei iso 1600
     *     adb shell am broadcast -a app.airkeys.debug.EXPOSURE -p app.airkeys --ei us 0
     */
    @Volatile private var forced: Pair<Long, Int>? = null
    private var forcedLogAt = 0L
    private var forcedFrames = 0
    private var receiver: BroadcastReceiver? = null

    // what was last set (the analyzer thread)
    private var abilities: CameraAbilities? = null
    private var ranges: List<Range<Int>> = emptyList()
    private var applied: Pair<CameraExposure, Int>? = null
    private var compensation = 0
    private var focusTurn = 0u
    private var frames = 0

    private val captured = object : CameraCaptureSession.CaptureCallback() {
        override fun onCaptureCompleted(session: CameraCaptureSession, request: CaptureRequest, result: TotalCaptureResult) {
            result.get(CaptureResult.SENSOR_EXPOSURE_TIME)?.let { exposureNs = it }
            result.get(CaptureResult.SENSOR_SENSITIVITY)?.let { iso = it }
            result.get(CaptureResult.SENSOR_ROLLING_SHUTTER_SKEW)?.let { skewNs = it }
            result.get(CaptureResult.SENSOR_FRAME_DURATION)?.let { frameNs = it }
            val ts = result.get(CaptureResult.SENSOR_TIMESTAMP) ?: return
            synchronized(results) {
                resultAt[resultNext] = ts
                resultExp[resultNext] = exposureNs
                resultIso[resultNext] = iso
                resultNext = (resultNext + 1) % resultAt.size
            }
        }
    }

    fun start(view: PreviewView) {
        val context = view.context
        if (BuildConfig.TEST_HOOKS) listenForForcedExposure(context)
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            if (stopped) return@addListener
            try {
                val p = future.get()
                provider = p
                val info = CameraSelector.DEFAULT_BACK_CAMERA.filter(p.availableCameraInfos).firstOrNull()
                    ?: throw IllegalStateException("no back camera")
                val map = runCatching { Camera2CameraInfo.from(info).getCameraCharacteristic(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) }.getOrNull()
                ranges = runCatching { Camera2CameraInfo.from(info).getCameraCharacteristic(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)?.toList() }.getOrNull().orEmpty()
                val steady = rangeFor(30)
                val ranked = map?.let { rank(it) }.orEmpty()
                bind(p, view, info, map, ranked, steady, ranked.firstOrNull()?.let { aspectOf(it) })
            } catch (e: Exception) {
                onError(e.message ?: e.javaClass.simpleName)
            }
        }, ContextCompat.getMainExecutor(context))
    }

    /**
     * Binds the preview and the analysis. The analysis takes the first of [ranked] the camera
     * can run with a preview (CameraX tries them in order); the preview takes `aspect`, and
     * when the analysis ended up in another shape, both are bound again in the analysis's.
     */
    private fun bind(p: ProcessCameraProvider, view: PreviewView, info: CameraInfo, map: StreamConfigurationMap?, ranked: List<Size>, steady: Range<Int>?, aspect: Int?, again: Boolean = false) {
        val shape = aspect ?: AspectRatioStrategy.RATIO_4_3_FALLBACK_AUTO_STRATEGY.preferredAspectRatio
        val ratio = AspectRatioStrategy(shape, AspectRatioStrategy.FALLBACK_RULE_AUTO)
        val preview = Preview.Builder()
            .setResolutionSelector(ResolutionSelector.Builder().setAspectRatioStrategy(ratio).build())
            .also { b -> steady?.let { Camera2Interop.Extender(b).setCaptureRequestOption(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) } }
            .build()
        preview.surfaceProvider = view.surfaceProvider
        val selector = ResolutionSelector.Builder().setAspectRatioStrategy(ratio)
        if (ranked.isNotEmpty()) {
            // our order first; what CameraX offers besides, in its order, after it
            selector.setResolutionFilter(ResolutionFilter { sizes, _ -> ranked.filter { it in sizes } + sizes.filter { it !in ranked } })
        }
        val analysis = ImageAnalysis.Builder()
            .setResolutionSelector(selector.build())
            .setOutputImageFormat(ImageAnalysis.OUTPUT_IMAGE_FORMAT_YUV_420_888)
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .also { b ->
                steady?.let { Camera2Interop.Extender(b).setCaptureRequestOption(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
                Camera2Interop.Extender(b).setSessionCaptureCallback(captured)
            }
            .build()
        analysis.setAnalyzer(worker) { image -> image.use { analyse(it) } }
        p.unbindAll()
        val cam = p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
        val size = analysis.resolutionInfo?.resolution
        val shown = preview.resolutionInfo?.resolution
        if (!again && size != null && shown != null && abs(ratioOf(size) - ratioOf(shown)) > 0.02) {
            // the outline would not lie on the code: the preview in the frames' shape
            bind(p, view, info, map, listOf(size), steady, aspectOf(size), again = true)
            return
        }
        camera = cam
        this.analysis = analysis
        applied = null
        compensation = 0
        focusTurn = 0u
        val a = abilitiesOf(info, map, size, steady)
        abilities = a
        link.cameraOpened(a)
        if (BuildConfig.TEST_HOOKS) {
            Log.d(TAG, "camera: analysis $size, preview $shown, steady ${steady ?: "none"} of ${ranges.joinToString { "[${it.lower},${it.upper}]" }}, " +
                "manual ${a.manual} iso ${a.isoMin}-${a.isoMax} exposure ${a.exposureMinNs / 1000u}-${a.exposureMaxNs / 1000u} µs, fast ${a.fastFps}, ranked ${ranked.joinToString(" ") { "${it.width}x${it.height}" }}")
        }
    }

    /** A steady `fps` if the camera has it, else the range up to it that dips the least. */
    private fun rangeFor(fps: Int): Range<Int>? =
        ranges.firstOrNull { it.lower == fps && it.upper == fps } ?: ranges.filter { it.upper == fps }.maxByOrNull { it.lower }

    private fun abilitiesOf(info: CameraInfo, map: StreamConfigurationMap?, size: Size?, steady: Range<Int>?): CameraAbilities {
        val c2 = Camera2CameraInfo.from(info)
        val caps = runCatching { c2.getCameraCharacteristic(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES) }.getOrNull()
        val isoRange = runCatching { c2.getCameraCharacteristic(CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE) }.getOrNull()
        val expRange = runCatching { c2.getCameraCharacteristic(CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE) }.getOrNull()
        val fps = steady?.upper ?: 30
        // 60 a second, if the camera has a steady 60 and this frame size can be made that fast
        val fast = ranges.any { it.lower == 60 && it.upper == 60 } && size != null && map != null &&
            runCatching { map.getOutputMinFrameDuration(ImageFormat.YUV_420_888, size) }.getOrDefault(Long.MAX_VALUE) <= 16_700_000L
        val ex = info.exposureState
        return CameraAbilities(
            manual = caps?.contains(CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES_MANUAL_SENSOR) == true && isoRange != null && expRange != null,
            isoMin = (isoRange?.lower ?: 100).toUInt(),
            isoMax = (isoRange?.upper ?: 800).toUInt(),
            exposureMinNs = (expRange?.lower ?: 100_000L).toULong(),
            exposureMaxNs = (expRange?.upper ?: 33_000_000L).toULong(),
            fps = fps.toUInt(),
            fastFps = if (fast && fps < 60) 60u else 0u,
            evStep = if (ex.isExposureCompensationSupported) ex.exposureCompensationStep.toFloat() else 0f,
            evMin = ex.exposureCompensationRange.lower,
            evMax = ex.exposureCompensationRange.upper,
        )
    }

    private fun analyse(image: ImageProxy) {
        val pl = image.planes
        if (BuildConfig.TEST_HOOKS && forced != null) logForced(image)
        // this frame's own settings when its result has come; else the newest
        val ts = image.imageInfo.timestamp
        var exp = exposureNs
        var gain = iso
        synchronized(results) {
            val i = resultAt.indexOf(ts)
            if (i >= 0) {
                exp = resultExp[i]
                gain = resultIso[i]
            }
        }
        link.frame(
            CameraPlanes(
                width = image.width.toUInt(),
                height = image.height.toUInt(),
                y = at(pl[0]),
                u = at(pl[1]),
                v = at(pl[2]),
                // the turn that shows the frame upright, as the preview does; the sensor's clock (ns)
                rotation = image.imageInfo.rotationDegrees.toUInt(),
                timeMs = (image.imageInfo.timestamp / 1_000_000).toULong(),
                exposureNs = exp.toULong(),
                iso = gain.toUInt(),
            ),
        )
        steer()
        if (BuildConfig.TEST_HOOKS && ++frames % 150 == 0) Log.d(TAG, "capture: ${captureLine()}")
    }

    /** Applies what the core wants of the camera, where it changed. */
    private fun steer() {
        val cam = camera ?: return
        val a = abilities ?: return
        val core = link.cameraControl()
        val fps = core.fps.toInt()
        val f = forced
        val exposure = if (f != null) CameraExposure.Manual((f.first * 1000).toULong(), f.second.toUInt(), (1_000_000_000L / fps).toULong()) else core.exposure
        if (BuildConfig.TEST_HOOKS) {
            for (line in link.cameraEvents()) Log.d(TAG, line)
            val was = applied?.first
            if (was is CameraExposure.Manual && exposure is CameraExposure.Auto && f == null) Log.d(TAG, "exposure: the camera's own again")
        }
        if (applied != exposure to fps) {
            applied = exposure to fps
            val b = CaptureRequestOptions.Builder()
            (rangeFor(fps) ?: rangeFor(a.fps.toInt()))?.let { b.setCaptureRequestOption(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
            if (exposure is CameraExposure.Manual) {
                b.setCaptureRequestOption(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_OFF)
                b.setCaptureRequestOption(CaptureRequest.SENSOR_EXPOSURE_TIME, exposure.exposureNs.toLong())
                b.setCaptureRequestOption(CaptureRequest.SENSOR_SENSITIVITY, exposure.iso.toInt())
                b.setCaptureRequestOption(CaptureRequest.SENSOR_FRAME_DURATION, exposure.frameNs.toLong())
            }
            val done = Camera2CameraControl.from(cam.cameraControl).setCaptureRequestOptions(b.build())
            if (exposure is CameraExposure.Manual && f == null) {
                done.addListener({
                    val failure = runCatching { done.get() }.exceptionOrNull() ?: return@addListener
                    // a request replaced by a newer one before it reached the camera is cancelled:
                    // that is not a refusal (the hold changes its gain every few frames)
                    val cause = (failure as? java.util.concurrent.ExecutionException)?.cause ?: failure
                    if (cause is androidx.camera.core.CameraControl.OperationCanceledException || cause is java.util.concurrent.CancellationException) return@addListener
                    if (BuildConfig.TEST_HOOKS) Log.d(TAG, "exposure: request failed (${cause.javaClass.simpleName}: ${cause.message})")
                    // refused: the camera keeps its own exposure from now on
                    link.cameraOpened(a.copy(manual = false).also { abilities = it })
                }, worker)
            }
        }
        val ev = (exposure as? CameraExposure.Auto)?.compensation ?: compensation
        if (ev != compensation) {
            compensation = ev
            runCatching { cam.cameraControl.setExposureCompensationIndex(ev) }
        }
        if (core.focusTurn != focusTurn) {
            focusTurn = core.focusTurn
            val at = core.focus
            val use = analysis
            if (at != null && use != null) {
                val point = SurfaceOrientedMeteringPointFactory(1f, 1f, use).createPoint(at.x, at.y, 0.25f)
                runCatching { cam.cameraControl.startFocusAndMetering(FocusMeteringAction.Builder(point, FocusMeteringAction.FLAG_AF).disableAutoCancel().build()) }
            } else {
                runCatching { cam.cameraControl.cancelFocusAndMetering() }
            }
        }
    }

    /** Debug builds: the broadcast that forces an exposure (see [forced]). */
    private fun listenForForcedExposure(context: Context) {
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) {
                val us = intent.getIntExtra("us", 0)
                val iso = intent.getIntExtra("iso", 800)
                forced = if (us > 0) us.toLong() to iso else null
                forcedLogAt = 0L
                Log.d(TAG, if (us > 0) "forced: exposure $us us iso $iso" else "forced: off, the core's exposure again")
            }
        }
        ContextCompat.registerReceiver(context, r, IntentFilter(DEBUG_EXPOSURE), ContextCompat.RECEIVER_EXPORTED)
        receiver = r
        appContext = context.applicationContext
    }

    private var appContext: Context? = null

    /**
     * Debug builds, while an exposure is forced: once a second, what was asked for, what the
     * capture results report, the frame rate, and the brightness of the middle of the picture
     * (median and 99th percentile of the luma, 0–255).
     */
    private fun logForced(image: ImageProxy) {
        forcedFrames++
        val now = System.nanoTime()
        if (now - forcedLogAt < 1_000_000_000L) return
        val f = forced ?: return
        val fps = if (forcedLogAt == 0L) 0.0 else forcedFrames * 1e9 / (now - forcedLogAt)
        forcedLogAt = now
        forcedFrames = 0
        val y = image.planes[0]
        val buf = y.buffer
        val hist = IntArray(256)
        var n = 0
        val (w, h) = image.width to image.height
        for (j in 0 until 64) {
            val yy = h / 4 + j * (h / 2) / 64
            for (i in 0 until 64) {
                val xx = w / 4 + i * (w / 2) / 64
                hist[buf.get(yy * y.rowStride + xx).toInt() and 0xff]++
                n++
            }
        }
        fun pct(p: Int): Int {
            var acc = 0
            for (v in 0..255) {
                acc += hist[v]
                if (acc * 100 >= n * p) return v
            }
            return 255
        }
        Log.d(TAG, "forced: req ${f.first} us iso ${f.second} | got exp ${exposureNs / 1000} us iso $iso frame ${frameNs / 100_000 / 10.0} ms | ${"%.1f".format(java.util.Locale.ROOT, fps)} fps | luma p50 ${pct(50)} p99 ${pct(99)}")
    }

    /** Debug builds: what the camera last reported. */
    fun captureLine(): String = "exp ${exposureNs / 1000} µs iso $iso skew ${skewNs / 1_000_000} ms"

    fun stop() {
        stopped = true
        receiver?.let { r -> runCatching { appContext?.unregisterReceiver(r) } }
        receiver = null
        forced = null
        analysis?.clearAnalyzer()
        camera?.let { runCatching { Camera2CameraControl.from(it.cameraControl).clearCaptureRequestOptions() } }
        provider?.unbindAll()
        provider = null
        camera = null
        worker.shutdown()
    }

    companion object {
        const val TAG = "airkeys-scan"
        /** Debug builds: the broadcast that forces an exposure. */
        const val DEBUG_EXPOSURE = "app.airkeys.debug.EXPOSURE"

        /**
         * The frame sizes to ask for, best first, from what the camera offers in Y′CbCr at 30
         * frames a second or more: shapes from 4:3 to 16:9, at most about nine megapixels (more
         * costs memory and the camera's power for cells the scanner scales down anyway), the
         * longest short side first. A Redmi K40 offers 4000×2250, 3840×2160, 1920×1440 and
         * 1920×1080 at 30 (its 4000×3000 only at 15): 4000×2250 gives a laptop's Fast code 7.1
         * camera pixels a cell with the phone upright. A camera without those sizes falls back
         * to 1440 or 1080 lines, and CameraX to what it offers.
         */
        fun rank(map: StreamConfigurationMap): List<Size> {
            val sizes = map.getOutputSizes(ImageFormat.YUV_420_888)?.toList().orEmpty()
            return sizes.filter { s ->
                val r = ratioOf(s)
                val frame = runCatching { map.getOutputMinFrameDuration(ImageFormat.YUV_420_888, s) }.getOrDefault(0L)
                r in 1.30..1.80 && s.width.toLong() * s.height <= 9_500_000L && min(s.width, s.height) >= 720 && frame <= 33_400_000L
            }.sortedWith(compareByDescending<Size> { min(it.width, it.height) }.thenBy { it.width.toLong() * it.height })
        }

        fun ratioOf(s: Size): Double = max(s.width, s.height).toDouble() / min(s.width, s.height)

        @Suppress("DEPRECATION")
        fun aspectOf(s: Size): Int = if (ratioOf(s) > 1.55) androidx.camera.core.AspectRatio.RATIO_16_9 else androidx.camera.core.AspectRatio.RATIO_4_3

        /** A plane where it lies: its direct buffer's address and size. */
        private fun at(p: ImageProxy.PlaneProxy): PlaneAt {
            val b: ByteBuffer = p.buffer
            return PlaneAt(Pointer.nativeValue(Native.getDirectBufferPointer(b)).toULong(), b.capacity().toULong(), p.rowStride.toUInt(), p.pixelStride.toUInt())
        }
    }
}
