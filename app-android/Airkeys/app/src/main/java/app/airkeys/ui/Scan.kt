package app.airkeys.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.airkeys.core.CodeOutline
import app.airkeys.core.ScanProgress
import app.airkeys.core.ScanState
import app.airkeys.core.outlineInView

/**
 * The code's outline over the camera picture, where the core says it is: a green frame on the
 * code while it is in view, filled and ticked once the message is complete. The core places
 * the corners on a view of this size that the preview fills (`outlineInView`), so the frame
 * sits on the code on both phones alike.
 */
@Composable
fun CodeLock(outline: CodeOutline, done: Boolean) {
    Canvas(Modifier.fillMaxSize()) {
        val corners = outlineInView(outline, size.width, size.height)
        if (corners.size != 4) return@Canvas
        val pts = corners.map { Offset(it.x, it.y) }
        val path = Path().apply {
            pts.forEachIndexed { i, p -> if (i == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y) }
            close()
        }
        if (done) drawPath(path, Ink.safe.copy(alpha = 0.22f))
        // a soft glow under a firm line, so the frame reads on a light code and a dark room
        drawPath(path, Ink.safe.copy(alpha = 0.35f), style = Stroke(width = 9.dp.toPx(), join = StrokeJoin.Round))
        drawPath(path, Ink.safe, style = Stroke(width = 3.dp.toPx(), join = StrokeJoin.Round))
        if (done) {
            val c = Offset(pts.sumOf { it.x.toDouble() }.toFloat() / 4, pts.sumOf { it.y.toDouble() }.toFloat() / 4)
            val side = minOf((pts[1] - pts[0]).getDistance(), (pts[3] - pts[0]).getDistance())
            val r = (side * 0.16f).coerceIn(18.dp.toPx(), 34.dp.toPx())
            drawCircle(Ink.safe, r, c)
            // the check of Icons.check, on its 24-unit grid centred at (12, 12)
            val k = r * 1.2f / 12f
            val tick = Path().apply {
                moveTo(c.x + (5f - 12f) * k, c.y + (12.5f - 12f) * k)
                lineTo(c.x + (9.5f - 12f) * k, c.y + (17f - 12f) * k)
                lineTo(c.x + (19f - 12f) * k, c.y + (7.5f - 12f) * k)
            }
            drawPath(tick, Ink.bg, style = Stroke(width = r * 0.22f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

/**
 * Under the camera: a dot that turns green while a code is in view, the core's word for where
 * the scan stands, and for a request its percentage over a bar that fills as it arrives.
 */
@Composable
fun ScanPanel(state: ScanState, status: String, progress: ScanProgress?) {
    val live = state != ScanState.SEARCHING
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(16.dp), contentAlignment = Alignment.Center) {
                if (live) Box(Modifier.size(16.dp).clip(CircleShape).background(Ink.safe.copy(alpha = 0.15f)))
                Box(Modifier.size(8.dp).clip(CircleShape).background(if (live) Ink.safe else Ink.faint))
            }
            Text(status, style = Type.heading.copy(fontSize = 17.sp), maxLines = 1, modifier = Modifier.weight(1f).padding(start = 10.dp))
            progress?.let { Text(it.label, style = Type.mono.copy(fontSize = 22.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold)) }
        }
        // no animation: the core moves the bar as the code arrives, the same on both phones
        progress?.let { p ->
            Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.08f))) {
                val fill = if (state == ScanState.DONE) Brush.horizontalGradient(listOf(Ink.safe, Ink.safe)) else Brush.horizontalGradient(listOf(Ink.lamp, Ink.safe))
                Box(Modifier.fillMaxHeight().fillMaxWidth(p.fraction.coerceIn(0f, 1f)).clip(CircleShape).background(fill))
            }
        }
    }
}
