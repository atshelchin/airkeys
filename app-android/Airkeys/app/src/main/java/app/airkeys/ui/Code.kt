package app.airkeys.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import app.airkeys.core.CodeArea
import app.airkeys.core.CodeFrame
import java.nio.ByteBuffer
import java.util.concurrent.Executors
import java.util.concurrent.Future
import kotlin.math.abs
import kotlin.math.floor

/**
 * The animated code, as large as the phone allows: the whole width of the screen, edge to edge,
 * and the height it is given. The core shapes the code to this area (a tall code on a phone) and
 * sizes its cells from the screen's size in millimetres. One pixel per cell from the core, drawn
 * the core's whole number of pixels a cell with nearest-neighbour filtering, so every cell edge
 * stays sharp.
 *
 * Frames flip on the display's own frames, on the refresh nearest each one's time at the core's
 * rate (up to 60 a second at Ultra), and the next one is built on another thread meanwhile, so
 * building never delays a flip.
 */
@Composable
fun CodeView(next: (CodeArea) -> CodeFrame?, modifier: Modifier = Modifier) {
    val view = LocalView.current
    val frames = remember { CodeFrames(next) }
    var laidOut by remember { mutableStateOf(IntSize.Zero) }
    var tick by remember { mutableIntStateOf(0) }
    val metrics = view.resources.displayMetrics
    val mmPerPx = remember {
        // some phones report a nonsense xdpi: the density bucket then
        val dpi = if (abs(metrics.xdpi - metrics.densityDpi) / metrics.densityDpi < 0.3f) metrics.xdpi else metrics.densityDpi.toFloat()
        25.4f / dpi
    }
    LaunchedEffect(Unit) {
        var due = 0L
        // on the display's frames: nothing while the app is out of sight
        while (true) {
            withFrameNanos { now ->
                val s = laidOut
                if (s.width <= 0 || s.height <= 0) return@withFrameNanos
                val hz = view.display?.refreshRate?.takeIf { it >= 1f } ?: 60f
                frames.area = CodeArea(s.width.toUInt(), s.height.toUInt(), metrics.density, mmPerPx, hz)
                val period = (1_000_000_000.0 / frames.fps).toLong()
                // at the start, or after a stall: from now
                if (due == 0L || now - due > 2 * period) due = now
                // the refresh nearest the frame's time; one still being built shows on the next
                if (now + (500_000_000.0 / hz).toLong() >= due && frames.flip()) {
                    due = maxOf(due + period, now + period / 2)
                    tick++
                }
            }
        }
    }
    DisposableEffect(Unit) { onDispose { frames.release() } }
    Box(
        modifier
            // out of the page's side margins: the whole width of the screen
            .layout { m, c ->
                val wide = c.maxWidth + 2 * PAGE_MARGIN.roundToPx()
                val p = m.measure(c.copy(minWidth = wide, maxWidth = wide))
                layout(c.maxWidth, p.height) { p.place(-PAGE_MARGIN.roundToPx(), 0) }
            }
            .onSizeChanged { laidOut = it }
            .background(Color(0xFF0A0D14)), // the code's own quiet zone (Lumen's ink)
    ) {
        Canvas(Modifier.fillMaxSize()) {
            @Suppress("UNUSED_EXPRESSION") tick
            val img = frames.front ?: return@Canvas
            // the core's pixels a cell, held to the area should it shrink before the next frame
            val fit = floor(minOf(size.width / img.width, size.height / img.height)).toInt()
            val scale = minOf(frames.cellPx, fit).coerceAtLeast(1)
            val w = img.width * scale
            val h = img.height * scale
            drawImage(
                img,
                dstOffset = IntOffset(((size.width - w) / 2).toInt(), ((size.height - h) / 2).toInt()),
                dstSize = IntSize(w, h),
                filterQuality = FilterQuality.None,
            )
        }
    }
}

/**
 * Three bitmaps in turn: the frame on screen, the one before it (the render thread may still be
 * drawing it), and the next, which a background thread fills from the core. No bitmap or pixel
 * array is made per frame, only when the grid changes.
 */
private class CodeFrames(private val next: (CodeArea) -> CodeFrame?) {
    private val builder = Executors.newSingleThreadExecutor { r -> Thread(r, "airkeys-code").apply { priority = Thread.MAX_PRIORITY } }
    private val bitmaps = arrayOfNulls<Bitmap>(3)
    private val images = arrayOfNulls<ImageBitmap>(3)
    private val cells = IntArray(3)
    private var shown = -1
    private var pending: Future<*>? = null

    /** The bitmap built ahead, ready to show; -1 while none is. Written by the builder. */
    @Volatile private var ready = -1

    /** The area to build for, as the screen last laid it out. */
    @Volatile var area: CodeArea? = null

    /** The rate of the last frame built: the speed's, on this display. */
    @Volatile var fps = 12f
        private set

    val front: ImageBitmap? get() = if (shown >= 0) images[shown] else null

    /** Screen pixels a cell of the frame on screen. */
    val cellPx: Int get() = if (shown >= 0) cells[shown] else 1

    /** Shows the frame built ahead, if it is done, and starts building the one after. */
    fun flip(): Boolean {
        val r = ready
        if (r < 0) {
            if (pending?.isDone != false) buildAhead() // none yet, or the last one failed
            return false
        }
        shown = r
        ready = -1
        buildAhead()
        return true
    }

    private fun buildAhead() {
        val a = area ?: return
        val slot = (shown + 1).mod(3)
        pending = builder.submit { if (build(slot, a)) ready = slot }
    }

    private fun build(slot: Int, a: CodeArea): Boolean {
        val f = next(a) ?: return false
        val (w, h) = f.width.toInt() to f.height.toInt()
        var b = bitmaps[slot]
        if (b == null || b.width != w || b.height != h) {
            b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            bitmaps[slot] = b
            images[slot] = b.asImageBitmap()
        }
        // ARGB_8888 holds its pixels as R, G, B, A bytes: the core's order
        b.copyPixelsFromBuffer(ByteBuffer.wrap(f.rgba))
        cells[slot] = f.cellPx.toInt()
        fps = f.fps
        return true
    }

    fun release() {
        builder.shutdownNow()
    }
}
