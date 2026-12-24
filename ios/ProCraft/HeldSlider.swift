import Observation
import SwiftUI
import UIKit

/// The room round a held slider in its window, and how near the screen's edges that comes.
private let heldRoom: CGFloat = 8
private let heldInset: CGFloat = 4
/// How long a slider takes out of its row into its window, and back (s).
private let heldLift = 0.15

/// What a row on a panel lies on, as it shows: down its left end and down its right, clear of all that is
/// drawn on it. A slider lifted off the panel is drawn on that, to be the same colour out of it.
struct RowGround {
    let left: UIImage
    let right: UIImage

    /// The ground of the row at `row` on the window (`scale`: how much bigger than laid out it shows).
    @MainActor init?(_ row: CGRect, scale: CGFloat) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard let window = scenes.compactMap(\.keyWindow).first else { return nil }
        let (wide, inset) = (1 * scale, 2 * scale)
        let size = CGSize(width: wide, height: row.height - inset * 2)
        guard size.height > 0, window.bounds.contains(row) else { return nil }
        func strip(_ x: CGFloat) -> UIImage? {
            var drawn = false
            let image = UIGraphicsImageRenderer(size: size).image { _ in
                let whole = window.bounds.offsetBy(dx: -x, dy: -(row.minY + inset))
                drawn = window.drawHierarchy(in: whole, afterScreenUpdates: false)
            }
            return drawn ? image : nil
        }
        guard let left = strip(row.minX + inset), let right = strip(row.maxX - inset - wide) else { return nil }
        (self.left, self.right) = (left, right)
    }
}

/// A live slider a finger holds: its row's place on the window as it was taken, how much bigger than
/// laid out it showed, and the value now. A slider that sizes the interface has the size shown follow
/// it smoothly, a frame at a time (`size`); no plugin is told until it is let go.
@Observable
final class HeldPluginSlider: NSObject {
    let slider: PluginSlider
    let frame: CGRect
    let scale: CGFloat
    let ground: RowGround?
    /// Where the finger has the slider.
    private(set) var value: Float
    /// How far out of its row the slider is (0 to 1).
    private(set) var lift: Double = 0
    /// Let go, to keep what it is at or to go back.
    private(set) var letGo: Bool?
    /// That done: only on its way back into its row.
    private(set) var over = false
    /// Whether it is out of its row: one that lifts, once the finger moved (a tap alone lifts nothing).
    private(set) var floats = false
    /// Where the row is laid out by now, on the window.
    var home: CGRect
    /// Where the row was as the slider left it.
    @ObservationIgnored private(set) var from: CGRect
    @ObservationIgnored private let size: SizeDrag?
    @ObservationIgnored private var told: Float
    @ObservationIgnored private var link: CADisplayLink?
    @ObservationIgnored private var last: CFTimeInterval = 0

    @MainActor init(slider: PluginSlider, frame: CGRect, scale: CGFloat) {
        ground = slider.lifts ? RowGround(frame, scale: scale) : nil
        self.slider = slider
        self.frame = frame
        self.scale = scale
        home = frame
        from = frame
        value = slider.value
        told = slider.value
        size = PluginsModel.shared.sizeDrag(slider)
        super.init()
    }

    /// Where the slider goes: back to what it had if it was taken away.
    var goal: Float { letGo == false ? slider.value : value }

    /// The finger at `x` on the window, wherever the row has gone since; `dragged`: it moved to get there.
    func move(_ x: CGFloat, dragged: Bool) {
        guard letGo == nil else { return }
        if dragged, slider.lifts, !floats {
            from = home
            floats = true
        }
        let inset = 16 * scale
        let along = Float(min(max((x - frame.minX - inset) / max(frame.width - 2 * inset, 1), 0), 1))
        value = size?.valueAt(along: along) ?? pluginSliderAt(slider: slider, along: along)
        run()
    }

    func end(keep: Bool) {
        guard letGo == nil else { return }
        letGo = keep
        run()
    }

    /// Done at once: another slider is taken, or its row is gone.
    func finish() {
        if !over { settle() }
        stop()
    }

    private func run() {
        guard link == nil else { return }
        let made = CADisplayLink(target: self, selector: #selector(step(_:)))
        made.add(to: .main, forMode: .common)
        last = 0
        link = made
    }

    private func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func step(_ link: CADisplayLink) {
        let seconds = last == 0 ? 1.0 / 120 : link.timestamp - last
        last = link.timestamp
        let there = over || follow(Float(seconds))
        if there, letGo != nil, !over { settle() }
        let by = min(max(seconds, 0), 1.0 / 30) / heldLift
        lift = floats ? min(max(lift + (over ? -by : by), 0), 1) : 0
        if over, lift == 0 {
            stop()
            if PluginsModel.shared.holding === self { PluginsModel.shared.holding = nil }
        } else if !over, there, lift == 1 || !floats {
            // resting, until the finger moves or lifts
            stop()
        }
    }

    /// What it sets a frame on; whether that is where the slider is.
    private func follow(_ seconds: Float) -> Bool {
        if let size {
            size.aim(value: goal)
            show(size.shown(seconds: seconds))
            return size.there()
        }
        // (any but a live one only as it is let go)
        if slider.live, goal != told, letGo == nil {
            told = goal
            PluginsModel.shared.showSlider(slider, goal)
        }
        return true
    }

    /// Told once as it is let go, or put back.
    private func settle() {
        over = true
        let plugins = PluginsModel.shared
        if size != nil {
            show(nil)
            if letGo == true { plugins.setSize(slider, value) } else { Interface.shared.ask() }
        } else if letGo == true {
            plugins.setSlider(slider, value)
        } else if told != slider.value {
            plugins.showSlider(slider, slider.value)
        }
    }

    private func show(_ to: Float?) {
        if let part = size?.part() {
            Look.shared.heldPart = to.map { (part, CGFloat($0)) }
        } else {
            Interface.shared.hold(to)
        }
    }

    /// The window round the row `place` big at its place in the interface, whole in a screen `screen` big.
    static func window(_ place: CGRect, _ k: CGFloat, _ screen: CGSize) -> CGRect {
        let round = CGRect(
            x: place.minX - heldRoom * k, y: place.minY - heldRoom * k,
            width: place.width + 2 * heldRoom * k, height: place.height + 2 * heldRoom * k
        )
        func shift(_ from: CGFloat, _ to: CGFloat, _ most: CGFloat) -> CGFloat {
            let inset = heldInset * k
            return to - from > most - 2 * inset ? 0 : max(inset - from, 0) - max(to - most + inset, 0)
        }
        return round.offsetBy(dx: shift(round.minX, round.maxX, screen.width), dy: shift(round.minY, round.maxY, screen.height))
    }
}

/// How near its middle a finger takes a slider's knob, how far it moves before that is a drag, and how
/// soon after a tap there another makes the two a double-tap (s).
private let knobReach: Float = 16
private let knobSlack: CGFloat = 8
private let knobAgain = 0.3

/// A slider on a card: the value goes by where the finger is on its row as that was when it was taken,
/// whatever it moves, its own row too, and is kept once, as it is let go; a live one's shows as it is
/// dragged. A touch taken away has it go back. One that lifts is meanwhile in a small floating window
/// where and as big as its row was (`HeldSliderOverlay`).
///
/// A press sends the knob there, but one on the knob itself does nothing until it moves, and a
/// double-tap there takes the slider back to what it starts at, if it says so.
struct PluginSliderRow: View {
    let slider: PluginSlider

    /// The press under way: whether it began on the knob and has not moved since.
    @State private var resting: Bool?
    /// When the knob was last tapped.
    @State private var tapped: Date?
    @State private var frame = CGRect.zero
    @State private var width: CGFloat = 0
    @GestureState private var touched = false

    private var held: HeldPluginSlider? {
        PluginsModel.shared.holding.flatMap { $0.slider.key == slider.key ? $0 : nil }
    }

    /// Where the slider shows: under the finger, or on its way.
    private var value: Float { held.map { $0.over ? slider.value : $0.goal } ?? slider.value }

    var body: some View {
        ActionSlideLook(
            label: slider.label,
            value: pluginSliderShown(slider: slider, value: value),
            share: pluginSliderAlong(slider: slider, value: value)
        )
        .opacity(held?.floats == true ? 0 : 1)
        .background {
            GeometryReader { g in
                Color.clear.onChange(of: g.frame(in: .global), initial: true) { _, place in
                    frame = place
                    width = g.size.width
                    held?.home = place
                }
            }
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .global)
                .updating($touched) { _, now, _ in now = true }
                .onChanged(touch)
                .onEnded { _ in lifted() }
        )
        // the touch taken away (the list scrolling, say): back to where it was
        .onChange(of: touched) { _, now in
            if !now {
                resting = nil
                held?.end(keep: false)
            }
        }
        .onDisappear {
            if let held {
                held.end(keep: false)
                held.finish()
                PluginsModel.shared.holding = nil
            }
        }
    }

    private func touch(_ drag: DragGesture.Value) {
        let moved = max(abs(drag.translation.width), abs(drag.translation.height)) > knobSlack
        if resting == nil {
            let k = width > 0 ? frame.width / width : 1
            let at = CGPoint(x: (drag.startLocation.x - frame.minX) / k, y: (drag.startLocation.y - frame.minY) / k)
            resting = pluginSliderOnKnob(
                x: Float(at.x), y: Float(at.y), width: Float(width),
                along: pluginSliderAlong(slider: slider, value: value), reach: knobReach
            )
        }
        if resting == true {
            guard moved else { return }
            resting = false
        }
        tapped = nil
        take().move(drag.location.x, dragged: moved)
    }

    /// The finger lifted: a slider held is let go; on the knob it was a tap, or the second of two.
    private func lifted() {
        defer { resting = nil }
        guard resting == true else {
            held?.end(keep: true)
            return
        }
        let again = tapped.map { Date().timeIntervalSince($0) <= knobAgain } ?? false
        tapped = again ? nil : Date()
        if again, let start = slider.resetsTo {
            // at once: one still on its way is there, and in no window
            PluginsModel.shared.holding?.finish()
            PluginsModel.shared.holding = nil
            PluginsModel.shared.setSlider(slider, start)
        }
    }

    /// The slider held: this one, taken now if it wasn't.
    private func take() -> HeldPluginSlider {
        if let held, held.letGo == nil { return held }
        PluginsModel.shared.holding?.finish()
        // (as the plugin has it by now)
        let now = PluginsModel.shared.sliderNow(slider)
        let made = HeldPluginSlider(slider: now, frame: frame, scale: width > 0 ? frame.width / width : 1)
        PluginsModel.shared.holding = made
        return made
    }
}

/// The live slider held, in its window over everything: lifted out of its row, and back into it.
struct HeldSliderOverlay: View {
    var body: some View {
        if let held = PluginsModel.shared.holding, held.floats {
            let whole = Interface.shared
            let screen = CGSize(width: whole.window.width, height: whole.window.height)
            let window = HeldPluginSlider.window(held.frame, held.scale, screen)
            let out = CGFloat(1 - (1 - held.lift) * (1 - held.lift))
            // the slider in it, between its row, where that is by now, and there (on the window)
            let there = CGPoint(x: window.minX + heldRoom * held.scale, y: window.minY + heldRoom * held.scale)
            let home = held.over ? held.home : held.from
            let k = held.scale * (1 + (home.width / max(held.frame.width, 1) - 1) * (1 - out))
            let at = CGPoint(x: home.minX + (there.x - home.minX) * out, y: home.minY + (there.y - home.minY) * out)
            let size = CGSize(width: held.frame.width / held.scale, height: held.frame.height / held.scale)
            let shape = RoundedRectangle(cornerRadius: Pc.popoverCorner, style: .circular)
            ZStack(alignment: .topLeading) {
                Color.clear
                ActionSlideLook(
                    label: held.slider.label,
                    value: pluginSliderShown(slider: held.slider, value: held.goal),
                    share: pluginSliderAlong(slider: held.slider, value: held.goal)
                )
                .frame(width: size.width)
                .padding(heldRoom * out)
                .background {
                    // a floating window's look, solid (it lies over the bars and panels), in the colour of
                    // the row's own ground
                    ZStack {
                        shape.fill(Color.black)
                            .shadow(color: Pc.popoverShadow, radius: Pc.popoverShadowRadius / 2)
                        Group {
                            if let ground = held.ground {
                                Image(uiImage: ground.left).resizable()
                                Image(uiImage: ground.right).resizable()
                                    .mask(LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing))
                            } else {
                                Pc.popoverSolid
                                Pc.actionsGroup
                            }
                        }
                        .clipShape(shape)
                    }
                    .opacity(Double(out))
                }
                .offset(x: -heldRoom * out, y: -heldRoom * out)
                .scaleEffect(k / whole.scale, anchor: .topLeading)
                .offset(x: at.x / whole.scale, y: at.y / whole.scale)
            }
            .allowsHitTesting(false)
        }
    }
}
