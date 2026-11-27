import AirkeysCore
import SwiftUI

/// The code's outline over the camera picture, where the core says it is: a green frame on the
/// code while it is in view, filled and ticked once the message is complete. The core places
/// the corners on a view of this size that the preview fills (`outlineInView`), so the frame
/// sits on the code on both phones alike.
struct CodeLock: View {
    let outline: CodeOutline
    let done: Bool

    var body: some View {
        Canvas { ctx, size in
            let corners = outlineInView(outline: outline, width: Float(size.width), height: Float(size.height))
            guard corners.count == 4 else { return }
            let pts = corners.map { CGPoint(x: CGFloat($0.x), y: CGFloat($0.y)) }
            var path = Path()
            path.addLines(pts)
            path.closeSubpath()
            if done { ctx.fill(path, with: .color(Ink.safe.opacity(0.22))) }
            // a soft glow under a firm line, so the frame reads on a light code and a dark room
            ctx.stroke(path, with: .color(Ink.safe.opacity(0.35)), style: StrokeStyle(lineWidth: 9, lineJoin: .round))
            ctx.stroke(path, with: .color(Ink.safe), style: StrokeStyle(lineWidth: 3, lineJoin: .round))
            guard done else { return }
            let c = CGPoint(x: pts.map(\.x).reduce(0, +) / 4, y: pts.map(\.y).reduce(0, +) / 4)
            let side = min(hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y), hypot(pts[3].x - pts[0].x, pts[3].y - pts[0].y))
            let r = min(34, max(18, side * 0.16))
            ctx.fill(Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)), with: .color(Ink.safe))
            // a check on a 24-unit grid centred at (12, 12), as Android's
            let k = r * 1.2 / 12
            var tick = Path()
            tick.move(to: CGPoint(x: c.x + (5 - 12) * k, y: c.y + (12.5 - 12) * k))
            tick.addLine(to: CGPoint(x: c.x + (9.5 - 12) * k, y: c.y + (17 - 12) * k))
            tick.addLine(to: CGPoint(x: c.x + (19 - 12) * k, y: c.y + (7.5 - 12) * k))
            ctx.stroke(tick, with: .color(Ink.bg), style: StrokeStyle(lineWidth: r * 0.22, lineCap: .round, lineJoin: .round))
        }
        .allowsHitTesting(false)
    }
}

/// Under the camera: a dot that turns green while a code is in view, the core's word for where
/// the scan stands, and for a request its percentage over a bar that fills as it arrives.
struct ScanPanel: View {
    let state: ScanState
    let status: String
    let progress: ScanProgress?

    var body: some View {
        let live = state != .searching
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                ZStack {
                    if live { Circle().fill(Ink.safe.opacity(0.15)).frame(width: 16, height: 16) }
                    Circle().fill(live ? Ink.safe : Ink.faint).frame(width: 8, height: 8)
                }
                .frame(width: 16, height: 16)
                Text(status).font(.system(size: 17, weight: .semibold)).foregroundStyle(Ink.text).lineLimit(1)
                Spacer(minLength: 8)
                if let progress {
                    Text(progress.label).font(.system(size: 22, weight: .bold, design: .monospaced)).foregroundStyle(Ink.text)
                }
            }
            // no animation: the core moves the bar as the code arrives, the same on both phones
            if let progress {
                GeometryReader { g in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.white.opacity(0.08))
                        Capsule()
                            .fill(state == .done
                                ? AnyShapeStyle(Ink.safe)
                                : AnyShapeStyle(LinearGradient(colors: [Ink.lamp, Ink.safe], startPoint: .leading, endPoint: .trailing)))
                            .frame(width: g.size.width * CGFloat(min(1, max(0, progress.fraction))))
                    }
                }
                .frame(height: 8)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}
