import SwiftUI

/// A plugin's colour whose wheel is open: the control, its swatch in the interface's points, and the
/// colour it had as the wheel opened.
struct PluginColorAsk {
    let pick: PluginColorPick
    let swatch: CGRect
    let before: UInt32
}

/// A plugin's colour as the pickers show and change one: no further than its sliders go, each change
/// set at once, so the interface shows it as it goes.
@Observable
final class PluginColorPick: ColorPick {
    // as its sliders have it, so a grey or black keeps its hue
    private(set) var hue: Float
    private(set) var saturation: Float
    private(set) var brightness: Float
    @ObservationIgnored private let colour: PluginColour

    init(_ colour: PluginColour) {
        self.colour = colour
        hue = colour.hue.value / 360
        saturation = colour.saturation.value
        brightness = colour.brightness.value
    }

    func rgb() -> UInt32 {
        CanvasModel.rgb(hue: hue, saturation: saturation, brightness: brightness)
    }

    func setHsv(_ h: Float, _ s: Float, _ v: Float) {
        let within = pluginColourWithin(colour: colour, hue: h, saturation: s, brightness: v)
        guard within.count == 3 else { return }
        hue = within[0]
        saturation = within[1]
        brightness = within[2]
        PluginsModel.shared.setColour(colour.key, hue: hue, saturation: saturation, brightness: brightness)
    }

    func setRgb(_ rgb: UInt32) {
        // back to the colour it had: exactly as its sliders were
        if rgb == pluginColourRgb(colour: colour) {
            setHsv(colour.hue.value / 360, colour.saturation.value, colour.brightness.value)
            return
        }
        let held = HeldColor(rgb: rgb) { _ in }
        setHsv(held.saturation > 0 ? held.hue : hue, held.saturation, held.brightness)
    }
}

/// A plugin's colour on its card: its label and a round swatch of it; a tap opens the app's colour
/// wheel by the swatch.
struct PluginColourRow: View {
    let colour: PluginColour

    /// The swatch on the window.
    @State private var swatch = CGRect.zero

    var body: some View {
        let rgb = pluginColourRgb(colour: colour)
        HStack(spacing: 0) {
            Text(verbatim: colour.label)
                .font(.system(size: 17))
                .foregroundStyle(Pc.actionsRow)
                .lineLimit(1)
            Spacer(minLength: 12)
            Circle()
                .fill(canvasColor(rgb))
                .overlay(Circle().strokeBorder(Pc.swatchEdge, lineWidth: 1))
                .frame(width: 28, height: 28)
                .background {
                    GeometryReader { place in
                        Color.clear.onChange(of: place.frame(in: .global), initial: true) { _, frame in
                            swatch = frame
                        }
                    }
                }
        }
        .padding(.horizontal, 16)
        .frame(height: 44)
        .contentShape(Rectangle())
        .onTapGesture {
            PluginsModel.shared.colouring = PluginColorAsk(
                pick: PluginColorPick(colour), swatch: Interface.shared.rect(swatch), before: rgb
            )
        }
    }
}

/// The app's colour wheel for the plugin's colour asked about, by its swatch, over all else on the
/// canvas; a touch beside it closes it.
struct PluginColourWheel: View {
    let model: CanvasModel
    let screen: CGSize

    /// The compact picker's tallest page (its values), for the side of the swatch it opens on.
    private static let tallest: CGFloat = 396

    var body: some View {
        if let ask = PluginsModel.shared.colouring {
            let place = colourWheelPlace(
                x: Float(ask.swatch.midX), top: Float(ask.swatch.minY), bottom: Float(ask.swatch.maxY),
                width: Float(compactColorsWidth), height: Float(Self.tallest),
                windowWidth: Float(screen.width), windowHeight: Float(screen.height)
            )
            ZStack(alignment: .topLeading) {
                Color.clear
                    .contentShape(Rectangle())
                    .onTapGesture { PluginsModel.shared.colouring = nil }
                switch place.side {
                case .above:
                    wheel(ask, tip: place.tip, side: .bottom)
                        .frame(width: compactColorsWidth, height: ask.swatch.minY, alignment: .bottomLeading)
                        .offset(x: CGFloat(place.left))
                case .below:
                    wheel(ask, tip: place.tip, side: .top)
                        .offset(x: CGFloat(place.left), y: ask.swatch.maxY)
                case .over:
                    wheel(ask, tip: place.tip, side: .none)
                        .offset(x: CGFloat(place.left), y: CGFloat(place.top))
                }
            }
        }
    }

    private func wheel(_ ask: PluginColorAsk, tip: Float, side: ArrowSide) -> some View {
        CompactColors(
            c: ask.pick, arrowX: CGFloat(tip), screen: screen, side: side,
            harmonyKind: model.harmonyKind, before: ask.before, brightnessSlider: true
        )
    }
}
