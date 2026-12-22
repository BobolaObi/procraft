import SwiftUI

private let noticeFill = Color(argb: 0xC242_4242)
private let noticeInk = Color(argb: 0xFFC5_C5C5)
private let noticeHeight: CGFloat = 24
/// The band's top and bottom edges: a point a little lighter than the rest, as measured.
private let noticeEdge = Color(argb: 0x0AFF_FFFF)

/// What undo or redo did (and other passing messages), in a band across the screen just under the
/// top bar: it slides down from behind the bar, stays a moment and slides back up. A new message
/// takes the place of the one there: down, its text changes in place; moving, the band goes on
/// down from where it is. Either way it stays its full time from the new message.
struct NoticeBand: View {
    let model: CanvasModel
    /// How far down the band is (0 hidden behind the bar, 1 all the way).
    @State private var shown: CGFloat = 0
    @State private var text = ""
    /// The page of Gesture controls the message has a way to, if any.
    @State private var page: GesturePurpose?

    var body: some View {
        ZStack {
            // frosted over the canvas, as measured
            Group {
                Rectangle().fill(.ultraThinMaterial)
                    .environment(\.colorScheme, .dark)
                Rectangle().fill(noticeFill)
                VStack(spacing: 0) {
                    Rectangle().fill(noticeEdge).frame(height: 1)
                    Spacer(minLength: 0)
                    Rectangle().fill(noticeEdge).frame(height: 1)
                }
            }
            .allowsHitTesting(false)
            HStack(spacing: 0) {
                Text(verbatim: text)
                    .font(.system(size: 14))
                    .foregroundStyle(noticeInk)
                    .lineLimit(1)
                    .allowsHitTesting(false)
                // only the page's name takes a touch: a stroke begun beside it is the canvas's
                if let page {
                    // (white and underlined: the accent is lost on the band over a white canvas)
                    Text(verbatim: tr("Gesture controls"))
                        .font(.system(size: 14, weight: .medium))
                        .underline()
                        .foregroundStyle(.white)
                        .lineLimit(1)
                        .fixedSize()
                        .padding(.horizontal, 7)
                        .frame(height: noticeHeight)
                        .contentShape(Rectangle())
                        .onTapGesture { model.openGesturePage(page) }
                        .accessibilityAddTraits(.isButton)
                }
            }
            .padding(.horizontal, 8)
        }
        .frame(height: noticeHeight)
        .offset(y: -(1 - shown) * noticeHeight)
        .frame(maxWidth: .infinity)
        .frame(height: noticeHeight)
        .clipped()
        // (under the eyedropper's own bar while that shows)
        .offset(y: Pc.barShown + (model.picking != nil ? pickingBarHeight : 0))
        .opacity(shown > 0 ? 1 : 0)
        .allowsHitTesting(page != nil)
        .task(id: model.notice?.id) {
            guard let n = model.notice else {
                // (gone at once as its page opens)
                if page != nil {
                    (shown, page) = (0, nil)
                }
                return
            }
            (text, page) = (n.text, n.page)
            let start = ContinuousClock.now
            let easeInOut = Animation.timingCurve(0.42, 0, 0.58, 1, duration: 0.3)
            if shown < 1 {
                withAnimation(easeInOut) { shown = 1 }
                try? await Task.sleep(for: .milliseconds(300))
            }
            // its time counts from the message, the slide down included
            // (one with a way to a page: long enough to read it and go there)
            let shownFor: Duration = .milliseconds(n.page != nil ? 5000 : n.warning ? 1500 : 750)
            let left = shownFor - (ContinuousClock.now - start)
            if left > .zero {
                try? await Task.sleep(for: left)
            }
            // a newer message cancels this wait, and stays its own time
            guard !Task.isCancelled else { return }
            withAnimation(easeInOut) { shown = 0 }
            try? await Task.sleep(for: .milliseconds(300))
            model.noticeGone(n)
        }
    }
}
