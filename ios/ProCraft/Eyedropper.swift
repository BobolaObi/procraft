import SwiftUI
import UIKit

private let loupeOuter: CGFloat = 69
private let loupeInner: CGFloat = 53.5
/// How far above a finger the loupe is centred (points), where the touches don't say.
let fingerLoupeLift: Float = 40

/// The eyedropper while it is open: where it is (window pixels), what it sees and the colour under
/// it, once read; and how far above its point the loupe is centred (points): none on the Pencil's
/// tip, clear above a finger.
struct PickState {
    let x: Float
    let y: Float
    let image: UIImage?
    let rgb: UInt32?
    var fromReference = false
    var lift = fingerLoupeLift
    /// It reads the current layer alone (a second finger's tap switches), not the canvas as shown.
    var fromLayer = false
    /// How often that was switched since it opened: the loupe swells at each.
    var switched = 0

    /// This moved to window point (`x`, `y`).
    func at(x: Float, y: Float) -> PickState {
        PickState(
            x: x, y: y, image: image, rgb: rgb, fromReference: fromReference, lift: lift, fromLayer: fromLayer,
            switched: switched
        )
    }

    /// This with a read's answer, staying where it is: none read, the picture and the colour stay.
    func read(image: UIImage?, rgb: UInt32?, fromLayer: Bool) -> PickState {
        PickState(
            x: x, y: y, image: image ?? self.image, rgb: rgb ?? self.rgb, lift: lift, fromLayer: fromLayer,
            switched: self.image != nil && fromLayer != self.fromLayer ? switched + 1 : switched
        )
    }

    /// Whether the colour is named after `before` (Color Description Notifications): it changed, or
    /// what is read did.
    func names(after before: PickState) -> Bool {
        rgb != nil && (rgb != before.rgb || switched != before.switched)
    }
}

/// One opening of the eyedropper on the canvas: a read begun in one says nothing in the next.
final class CanvasPick {
    var seen: PickState
    /// The newest point not yet read.
    var wanted: (x: Float, y: Float)?
    var reading = false
    var lettingGo = false
    var cancelled = false

    init(_ seen: PickState) {
        self.seen = seen
    }
}

let pickingBarHeight: CGFloat = 24

/// The bar under the top bar while the eyedropper is open.
struct PickingBar: View {
    var fromReference = false
    var fromLayer = false

    var body: some View {
        Text(verbatim: fromReference ? tr("Picking color from reference") : fromLayer ? tr("Picking color from active layer") : tr("Picking color from canvas"))
            .font(.system(size: 14))
            .foregroundStyle(Pc.messageText)
            .frame(maxWidth: .infinity, minHeight: pickingBarHeight, maxHeight: pickingBarHeight)
            .background(Pc.messageBar)
    }
}

/// The eyedropper's loupe, centred on the Pencil's tip or above the finger: a ring whose top half
/// is the colour under the point and bottom half the current colour, around what is shown there at
/// twice the size.
struct Loupe: View {
    let pick: PickState
    let current: Color
    /// Window pixels to a point.
    let pixels: CGFloat
    @State private var swell: CGFloat = 1

    var body: some View {
        let area = (loupeOuter + 6) * 2
        Canvas { context, size in
            let c = CGPoint(x: size.width / 2, y: size.height / 2)
            var shadow = context
            shadow.addFilter(.blur(radius: 3))
            shadow.fill(circle(c.x, c.y + 1.5, loupeOuter), with: .color(Color(argb: 0x4000_0000)))
            let mid = (loupeOuter + loupeInner) / 2
            let ring = StrokeStyle(lineWidth: loupeOuter - loupeInner)
            let picked = pick.rgb.map { CanvasSpace.shared.color($0) } ?? current
            var top = Path()
            top.addArc(center: c, radius: mid, startAngle: .degrees(180), endAngle: .degrees(360), clockwise: false)
            context.stroke(top, with: .color(picked), style: ring)
            var bottom = Path()
            bottom.addArc(center: c, radius: mid, startAngle: .degrees(0), endAngle: .degrees(180), clockwise: false)
            context.stroke(bottom, with: .color(current), style: ring)
            if let image = pick.image {
                var inside = context
                inside.clip(to: circle(c.x, c.y, loupeInner))
                inside.draw(
                    Image(uiImage: image).interpolation(.none),
                    in: CGRect(x: c.x - loupeInner, y: c.y - loupeInner, width: loupeInner * 2, height: loupeInner * 2)
                )
            }
            context.stroke(circle(c.x, c.y, loupeOuter), with: .color(Pc.loupeEdge), lineWidth: 0.5)
            context.stroke(circle(c.x, c.y, loupeInner), with: .color(Pc.loupeEdge), lineWidth: 0.5)
            // the crosshair inverts what is under it
            let arm = CGSize(width: 2, height: 1)
            let gap: CGFloat = 1.75
            var cross = context
            cross.blendMode = .difference
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let size = dx != 0 ? arm : CGSize(width: arm.height, height: arm.width)
                let x = dx > 0 ? c.x + gap : dx < 0 ? c.x - gap - arm.width : c.x - arm.height / 2
                let y = dy > 0 ? c.y + gap : dy < 0 ? c.y - gap - arm.width : c.y - arm.height / 2
                cross.fill(Path(CGRect(origin: CGPoint(x: x, y: y), size: size)), with: .color(.white))
            }
        }
        .frame(width: area, height: area)
        // switched between the canvas and the current layer, it swells and settles back, as filmed
        .scaleEffect(swell)
        .onChange(of: pick.switched) { _, switched in
            guard switched > 0 else { return }
            withAnimation(.easeOut(duration: 0.08)) { swell = 1.17 } completion: {
                withAnimation(.easeInOut(duration: 0.12)) { swell = 1 }
            }
        }
        .position(x: CGFloat(pick.x) / pixels, y: CGFloat(pick.y) / pixels - CGFloat(pick.lift))
        .allowsHitTesting(false)
    }

    private func circle(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> Path {
        Path(ellipseIn: CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2))
    }
}
