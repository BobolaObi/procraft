import SwiftUI

/// A live slider a finger holds: its row's place on the window as it was taken, how much bigger than
/// laid out it showed, and the value now.
struct HeldPluginSlider {
    let slider: PluginSlider
    let frame: CGRect
    let scale: CGFloat
    var value: Float

    /// How far along its track (0 to 1) a finger at `x` on the window is, wherever the row has gone since.
    func along(_ x: CGFloat) -> Float {
        let inset = 16 * scale
        return Float(min(max((x - frame.minX - inset) / max(frame.width - 2 * inset, 1), 0), 1))
    }
}

/// A live slider on a card: what it sets shows as it is dragged, whatever that moves, its own row too
/// (the interface's size), so until it is let go the row stays where and as big as it was
/// (`HeldSliderOverlay`) and the value goes by where the finger is on that. It is kept once, as it is
/// let go; a touch taken away has it go back.
struct LivePluginSliderRow: View {
    let slider: PluginSlider
    let onSet: (PluginSlider, Float) -> Void

    @State private var frame = CGRect.zero
    @State private var width: CGFloat = 0
    @GestureState private var touched = false

    private var mine: Bool { PluginsModel.shared.holding?.slider.key == slider.key }

    var body: some View {
        ActionSlideLook(
            label: slider.label,
            value: pluginSliderShown(slider: slider, value: slider.value),
            share: pluginSliderAlong(slider: slider, value: slider.value)
        )
        .opacity(mine ? 0 : 1)
        .background {
            GeometryReader { g in
                Color.clear.onChange(of: g.frame(in: .global), initial: true) { _, place in
                    frame = place
                    width = g.size.width
                }
            }
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .global)
                .updating($touched) { _, now, _ in now = true }
                .onChanged { drag in
                    let plugins = PluginsModel.shared
                    var held = plugins.holding.flatMap { $0.slider.key == slider.key ? $0 : nil }
                        ?? HeldPluginSlider(slider: slider, frame: frame, scale: width > 0 ? frame.width / width : 1, value: slider.value)
                    let to = pluginSliderAt(slider: held.slider, along: held.along(drag.location.x))
                    let moved = to != held.value
                    held.value = to
                    plugins.holding = held
                    if moved { plugins.showSlider(held.slider, to) }
                }
                .onEnded { _ in
                    guard mine, let held = PluginsModel.shared.holding else { return }
                    PluginsModel.shared.holding = nil
                    onSet(held.slider, held.value)
                }
        )
        // the touch taken away (the list scrolling, say): back to where it was
        .onChange(of: touched) { _, now in if !now { putBack() } }
        .onDisappear { putBack() }
    }

    private func putBack() {
        guard mine, let held = PluginsModel.shared.holding else { return }
        PluginsModel.shared.holding = nil
        PluginsModel.shared.showSlider(held.slider, held.slider.value)
    }
}

/// The live slider held, over everything where it was taken.
struct HeldSliderOverlay: View {
    var body: some View {
        if let held = PluginsModel.shared.holding {
            let place = Interface.shared.rect(held.frame)
            let k = held.scale / Interface.shared.scale
            ZStack(alignment: .topLeading) {
                Color.clear
                ActionSlideLook(
                    label: held.slider.label,
                    value: pluginSliderShown(slider: held.slider, value: held.value),
                    share: pluginSliderAlong(slider: held.slider, value: held.value)
                )
                .frame(width: held.frame.width / held.scale)
                .background(Pc.actionsGroup)
                .background(Pc.popoverFill)
                .scaleEffect(k, anchor: .topLeading)
                .offset(x: place.minX, y: place.minY)
            }
            .allowsHitTesting(false)
        }
    }
}
