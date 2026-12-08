import SwiftUI

/// A panel a plugin draws itself, while it shows: floating under the bar at the right as its panels
/// of rows do, its title and Done, then its picture painted op by op in its points. Touches on the
/// picture go back to the plugin in its points; the size it shows at (kept to the screen) is told,
/// so the plugin draws for it.
struct DrawnPanelView: View {
    let model: CanvasModel
    let panel: DrawnPanel
    let screen: CGSize
    /// Where a touch on the picture last was, while one is down.
    @State private var touch: CGPoint?

    /// As big as it asked, kept to the screen.
    private var shown: CGSize {
        CGSize(
            width: max(1, min(CGFloat(panel.width), screen.width - 24 - 20)),
            height: max(1, min(CGFloat(panel.height), screen.height - Pc.barShown - 24 - 52 - 10))
        )
    }

    var body: some View {
        let images = PluginsModel.shared.drawnImages(for: panel)
        let ops = panel.ops
        Popover(width: shown.width + 20, arrowX: 0, side: .none) {
            HStack(spacing: 0) {
                Text(verbatim: panel.title)
                    .font(.system(size: 22, weight: .bold))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Text(verbatim: "Done")
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
                    .contentShape(Rectangle())
                    .onTapGesture { model.closePluginPanel() }
            }
            .padding(.horizontal, 24)
            .padding(.top, 12)
            .frame(height: 52)
            Canvas { context, _ in
                DrawnPainter.paint(ops, in: context, images: images)
            }
            .frame(width: shown.width, height: shown.height)
            .clipped()
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0, coordinateSpace: .local)
                    .onChanged { drag in
                        PluginsModel.shared.touchDrawn(touch == nil ? .down : .move, at: drag.location)
                        touch = drag.location
                    }
                    .onEnded { drag in
                        PluginsModel.shared.touchDrawn(.up, at: drag.location)
                        touch = nil
                    }
            )
            .padding(10)
        }
        .onChange(of: shown, initial: true) { _, size in
            PluginsModel.shared.sizeDrawn(size)
        }
        .onDisappear {
            // the touch went with the panel
            if let was = touch {
                PluginsModel.shared.touchDrawn(.cancel, at: was)
                touch = nil
            }
        }
    }
}

/// A drawn panel's picture painted with SwiftUI's graphics context, in its points.
enum DrawnPainter {
    /// A drawn panel's colour, 0xRRGGBBAA.
    static func colour(_ rgba: UInt32) -> Color {
        Color(
            .sRGB,
            red: Double((rgba >> 24) & 0xFF) / 255,
            green: Double((rgba >> 16) & 0xFF) / 255,
            blue: Double((rgba >> 8) & 0xFF) / 255,
            opacity: Double(rgba & 0xFF) / 255
        )
    }

    static func rect(_ r: DrawnRect) -> CGRect {
        CGRect(x: CGFloat(r.x), y: CGFloat(r.y), width: CGFloat(r.width), height: CGFloat(r.height))
    }

    /// `ops` painted in order on `context`, each clip holding for the ops after it (until the next).
    static func paint(_ ops: [DrawnOp], in context: GraphicsContext, images: [String: UIImage]) {
        var layer = context
        for op in ops {
            switch op {
            case let .rect(r, radius, fill, stroke, width):
                let path = Path(roundedRect: rect(r), cornerRadius: CGFloat(radius), style: .circular)
                if let fill {
                    layer.fill(path, with: .color(colour(fill)))
                }
                if let stroke {
                    layer.stroke(path, with: .color(colour(stroke)), lineWidth: CGFloat(width))
                }
            case let .line(x1, y1, x2, y2, lineColour, width):
                var path = Path()
                path.move(to: CGPoint(x: CGFloat(x1), y: CGFloat(y1)))
                path.addLine(to: CGPoint(x: CGFloat(x2), y: CGFloat(y2)))
                layer.stroke(path, with: .color(colour(lineColour)), style: StrokeStyle(lineWidth: CGFloat(width), lineCap: .butt))
            case let .path(points, closed, fill, stroke, width):
                var path = Path()
                var i = 0
                while i + 1 < points.count {
                    let point = CGPoint(x: CGFloat(points[i]), y: CGFloat(points[i + 1]))
                    if i == 0 {
                        path.move(to: point)
                    } else {
                        path.addLine(to: point)
                    }
                    i += 2
                }
                if closed {
                    path.closeSubpath()
                }
                if let fill {
                    layer.fill(path, with: .color(colour(fill)))
                }
                if let stroke {
                    layer.stroke(path, with: .color(colour(stroke)), style: StrokeStyle(lineWidth: CGFloat(width), lineJoin: .round))
                }
            case let .text(x, y, words, size, textColour, align):
                let resolved = layer.resolve(
                    Text(verbatim: words).font(.system(size: CGFloat(size))).foregroundColor(colour(textColour))
                )
                let measured = resolved.measure(in: CGSize(width: CGFloat.infinity, height: CGFloat.infinity))
                // on its baseline at its point
                let baseline = resolved.firstBaseline(in: measured)
                var shift: CGFloat = 0
                switch align {
                case .start: shift = 0
                case .middle: shift = measured.width / 2
                case .end: shift = measured.width
                }
                let at = CGRect(x: CGFloat(x) - shift, y: CGFloat(y) - baseline, width: measured.width, height: measured.height)
                layer.draw(resolved, in: at)
            case let .image(asset, r):
                if let image = images[asset] {
                    layer.draw(Image(uiImage: image), in: rect(r))
                }
            case let .clip(r):
                layer = context
                if let r {
                    layer.clip(to: Path(rect(r)))
                }
            }
        }
    }
}
