import AVFoundation
import Foundation
import Observation
import SwiftUI
import UIKit
import UniformTypeIdentifiers
import WebKit

/// How big the interface shows, as a plugin says (1: as measured). SwiftUI has no density to turn,
/// so each screen is laid out in a window smaller or larger by this and scaled to fill the real one
/// (`sized`): their points are this much bigger than the window's. A view drawing pixels (the
/// canvas's) is scaled with them, and takes this many more pixels to its point to stay at the
/// screen's own. It is done inside each screen's reader of its geometry, which pins its corner: done
/// around them it goes by the safe area, and a size under 1 grows what measures the window.
@Observable
final class Interface {
    static let shared = Interface()

    private(set) var scale: CGFloat = 1
    /// The real window, in its own points.
    private(set) var window = CGSize.zero

    /// How big it shows while a slider that sizes it is held, no plugin told (`HeldPluginSlider`).
    @ObservationIgnored private var held: Float?
    /// How big each part is to show, as the plugins say.
    @ObservationIgnored private var parts: [InterfacePart: CGFloat] = [:]
    /// On its way to a size a plugin's switch gave it.
    @ObservationIgnored private var glide: InterfaceGlide?

    func hold(_ size: Float?) {
        glide?.stop()
        glide = nil
        held = size
        if let size, size.isFinite, size > 0, CGFloat(size) != scale {
            scale = CGFloat(size)
        }
        fitParts()
    }

    /// Each part of the interface no bigger than the window has the room for.
    func fitParts() {
        guard window.width > 0, window.height > 0 else { return }
        Look.shared.fitParts(CGSize(width: window.width / scale, height: window.height / scale), scale: scale)
    }

    /// Each part is to show as big as `parts` say; `smoothly`: once asked (`ask`), on its way there.
    func take(parts: [InterfacePart: CGFloat], smoothly: Bool) {
        self.parts = parts
        if !smoothly || held != nil { show(scale, parts) }
    }

    /// Asks the plugins again, for the window as it stands; `smoothly`: what they moved goes there as
    /// the bars hide and show, from where it is, but where the system asks for less motion.
    func ask(smoothly: Bool = false) {
        guard held == nil, window.width > 0, window.height > 0 else {
            show(scale, parts)
            return
        }
        let asked = PluginsModel.shared.store.interfaceScale(width: Float(window.width), height: Float(window.height))
        let to = asked.isFinite && asked > 0 ? CGFloat(asked) : scale
        // (already on its way there)
        if let glide, glide.scale == to, glide.parts == parts { return }
        glide?.stop()
        glide = nil
        guard smoothly, !UIAccessibility.isReduceMotionEnabled, to != scale || parts != Look.shared.partScales else {
            show(to, parts)
            return
        }
        glide = InterfaceGlide(
            from: (scale, Look.shared.partScales), to: (to, parts),
            show: { [weak self] in self?.show($0, $1) },
            there: { [weak self] in
                self?.glide = nil
                // (what hit-tests the canvas's handles goes by the size shown)
                PluginsModel.shared.onChange()
            }
        )
    }

    private func show(_ size: CGFloat, _ parts: [InterfacePart: CGFloat]) {
        if size != scale { scale = size }
        if parts != Look.shared.partScales { Look.shared.partScales = parts }
        fitParts()
    }

    func fit(_ size: CGSize) {
        if size != window {
            window = size
        }
        let was = scale
        ask()
        // a plugin may fit itself to the window: what hit-tests the canvas's handles goes with it
        if scale != was {
            PluginsModel.shared.onChange()
        }
    }


    /// A place on the window, in the interface's points.
    func point(_ p: CGPoint) -> CGPoint {
        CGPoint(x: p.x / scale, y: p.y / scale)
    }

    func rect(_ r: CGRect) -> CGRect {
        CGRect(x: r.minX / scale, y: r.minY / scale, width: r.width / scale, height: r.height / scale)
    }

    /// The way back: a place in the interface's points, on the window.
    func onWindow(_ p: CGPoint) -> CGPoint {
        CGPoint(x: p.x * scale, y: p.y * scale)
    }

    func onWindow(_ r: CGRect) -> CGRect {
        CGRect(x: r.minX * scale, y: r.minY * scale, width: r.width * scale, height: r.height * scale)
    }

    /// A screen `size` points on the window, in the interface's points.
    func screen(_ size: CGSize) -> InterfaceScreen {
        InterfaceScreen(size: CGSize(width: size.width / scale, height: size.height / scale))
    }
}

/// The interface on its way from one size to another, all of it and its parts, a frame at a time.
private final class InterfaceGlide: NSObject {
    typealias Sizes = (scale: CGFloat, parts: [InterfacePart: CGFloat])

    var scale: CGFloat { to.scale }
    var parts: [InterfacePart: CGFloat] { to.parts }

    private let from: Sizes
    private let to: Sizes
    private let show: (CGFloat, [InterfacePart: CGFloat]) -> Void
    private let there: () -> Void
    private var link: CADisplayLink?
    private var since: CFTimeInterval?
    /// How long it takes, as the bars do to hide and show (s).
    private static let seconds = 0.3

    init(
        from: Sizes, to: Sizes,
        show: @escaping (CGFloat, [InterfacePart: CGFloat]) -> Void, there: @escaping () -> Void
    ) {
        (self.from, self.to, self.show, self.there) = (from, to, show, there)
        super.init()
        let made = CADisplayLink(target: self, selector: #selector(step(_:)))
        made.add(to: .main, forMode: .common)
        link = made
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func step(_ link: CADisplayLink) {
        let began = since ?? link.timestamp
        since = began
        let along = min(max((link.timestamp - began) / Self.seconds, 0), 1)
        guard along < 1 else {
            stop()
            show(to.scale, to.parts)
            there()
            return
        }
        let t = CGFloat(along * along * (3 - 2 * along))
        var parts: [InterfacePart: CGFloat] = [:]
        for part in Set(from.parts.keys).union(to.parts.keys) {
            let start = from.parts[part] ?? 1
            parts[part] = start + ((to.parts[part] ?? 1) - start) * t
        }
        show(from.scale + (to.scale - from.scale) * t, parts)
    }
}

/// A screen as what is on it sees it.
struct InterfaceScreen {
    let size: CGSize
}

extension View {
    /// Laid out in `screen`, then scaled to fill what it came from. As measured, this changes nothing.
    func sized(_ screen: InterfaceScreen) -> some View {
        frame(width: screen.size.width, height: screen.size.height, alignment: .topLeading)
            .scaleEffect(Interface.shared.scale, anchor: .topLeading)
    }
}

/// The plugins kept in the app's folder, each value kept as text, as the core reads it; and what
/// their page and the one screen that asks about a file draw.
@Observable
final class PluginsModel {
    static let shared = PluginsModel()

    private static let keptKey = "pluginValues"

    @ObservationIgnored let store: Plugins
    private(set) var plugins: [PluginInfo] = []
    /// Goes up with any change that may move what a plugin answers, for what asks it again.
    private(set) var changes = 0
    /// Words for someone who changed a setting that now comes as a plugin, said once.
    private(set) var movedNotice: String?
    /// A plugin file waiting on the one screen that asks about it, and what it holds.
    private(set) var offer: PluginOffer?
    /// A plugin whose Remove was tapped, waiting on the alert that asks first.
    var removing: PluginInfo?
    /// A texture control whose Textures sheet is open.
    var texturing: TextureAsk?
    /// A plugin's colour whose wheel is open.
    var colouring: PluginColorAsk?
    /// The live slider a finger holds, its row shown where it was taken.
    var holding: HeldPluginSlider?
    /// The panel a plugin's action showed, while it is open.
    private(set) var panel: PluginPanel?
    /// The panel a plugin draws itself, while it shows (`DrawnPanelView` paints its picture).
    private(set) var drawn: DrawnPanel?
    /// Its pictures' images, decoded once, by plugin and path (nil: none, or it doesn't decode).
    @ObservationIgnored private var drawnImages: [String: UIImage?] = [:]
    /// The panel of a plugin's own page, while it shows (`WebPanelView` shows it in a WKWebView).
    private(set) var web: WebPanel?
    /// The web view the web panel's page shows in, while it is there (set by it).
    @ObservationIgnored weak var webPanelPage: WKWebView?
    @ObservationIgnored private var offered: Data?
    @ObservationIgnored private var kept: [String: String]
    /// What the artwork open does about a change.
    @ObservationIgnored var onChange: () -> Void = {}
    /// What the artwork open does when a version 2 plugin changed something off the main thread
    /// (its panel, what it said, the app's commands it ran).
    @ObservationIgnored var onWake: () -> Void = {}
    /// The plugins' generation as their looks were last read (`followLooks`).
    @ObservationIgnored private var looksAt: UInt64?
    /// Restricted mode (the Plugins page): while it's on, plugins from outside the app don't run.
    private(set) var restricted = true
    /// Restricted mode being turned off, while its warning asks first.
    var askingRestrictedOff = false
    /// What to ask on this start, if the app last ended in the foreground with plugins running.
    private(set) var safeModeOffer: SafeModeOffer?

    private init() {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        // those the app comes with added there first, once, and off
        store = Plugins.withBundled(dir: support.appendingPathComponent("plugins").path)
        // the folders picked for plugins, reached through their bookmarks; files made for them first
        // in the app's caches
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        store.useFolderAccess(access: SystemFolders(), work: caches.appendingPathComponent("folders").path)
        kept = UserDefaults.standard.dictionary(forKey: Self.keptKey) as? [String: String] ?? [:]
        for (key, value) in kept {
            store.readKept(key: key, value: value)
        }
        movedNotice = store.takeMovedNotice()
        // version 2 plugins run on threads of their own: woken here to read what they changed
        store.usePlatform(platform: IosPluginPlatform())
        restricted = store.restricted()
        safeModeOffer = store.safeModeOffer()
        read()
        followLooks()
    }

    /// A version 2 plugin changed something: the panel, the cards and the artwork read again; and
    /// where it changed what plugins answer (a door opened, a value held or let go, a control set),
    /// how the interface looks, as after a change on a card.
    func woke() {
        followRun()
        if store.generation() != looksAt {
            changed()
        }
        onWake()
    }

    /// Restricted mode turned `on` or off; off asks first (`askingRestrictedOff`) unless `sure`.
    func setRestricted(_ on: Bool, sure: Bool = false) {
        if !on && !sure {
            askingRestrictedOff = true
            return
        }
        askingRestrictedOff = false
        _ = store.setRestricted(on: on)
        restricted = store.restricted()
        changed()
    }

    /// The answer to `safeModeOffer`: `turnOff` keeps those plugins off (as their cards keep it),
    /// else they start as usual.
    func answerSafeMode(_ turnOff: Bool) {
        for key in store.answerSafeMode(turnOff: turnOff) {
            keep(key, "false")
        }
        safeModeOffer = nil
        changed()
    }

    /// The app came to the front or went to the background: what safe mode reads on the next start.
    func setForeground(_ front: Bool) {
        store.setForeground(foreground: front)
    }

    /// What the plugins change in how the interface looks: its accent, the side bar's tracks, the
    /// notices that show and how big each part of it is.
    private func followLooks(smoothly: Bool = false) {
        // (read first: what changes meanwhile is read again on the next wake)
        looksAt = store.generation()
        let look = Look.shared
        look.accentGiven = store.accentColour()
        let tracks = store.sliderLook()
        look.trackOpacity = tracks.trackOpacity
        look.tracksFrosted = tracks.frosted == true
        look.trackColour = tracks.trackColour
        look.stepNotices = store.showsNotice(kind: .step)
        look.doneNotices = store.showsNotice(kind: .done)
        var scales: [InterfacePart: CGFloat] = [:]
        for part in [InterfacePart.floating, .menus, .sideBar, .topBar, .panels] {
            let k = store.interfacePartScale(part: part)
            if k.isFinite, k > 0, k != 1 {
                scales[part] = CGFloat(min(max(k, 0.25), 4))
            }
        }
        Interface.shared.take(parts: scales, smoothly: smoothly)
        ColourLooks.shared.follow(store)
    }

    private func keep(_ key: String, _ value: String?) {
        kept[key] = value
        UserDefaults.standard.set(kept, forKey: Self.keptKey)
    }

    /// The list as it stands: a plugin may have stopped on a stroke since it was read.
    func read() {
        plugins = store.plugins()
    }

    /// What the plugins say has changed; `smoothly`: what that moves, shows or hides goes there on its way.
    private func changed(smoothly: Bool = false) {
        guard smoothly, !UIAccessibility.isReduceMotionEnabled else {
            follow(smoothly: false)
            return
        }
        withAnimation(Motion.easeInOut(0.3)) { follow(smoothly: true) }
    }

    private func follow(smoothly: Bool) {
        read()
        followLooks(smoothly: smoothly)
        changes += 1
        Interface.shared.ask(smoothly: smoothly)
        onChange()
    }

    func movedNoticeRead() {
        movedNotice = nil
    }

    /// Turns a plugin on or off: it goes on or off its hooks at once, and its values wait for it.
    func setOn(_ plugin: PluginInfo, _ on: Bool) {
        guard store.setOn(id: plugin.id, on: on) else { return }
        keep(plugin.onKey, on ? "true" : "false")
        changed(smoothly: true)
    }

    /// A plugin's switch flipped; a key no control has changes nothing.
    func setSwitch(_ key: String, _ on: Bool) {
        guard store.setSwitch(key: key, on: on) else { return }
        keep(key, on ? "true" : "false")
        changed(smoothly: true)
    }

    /// A plugin's own panel coming or going as `change` is made: fading, as the app's own windows do.
    private func faded(_ change: () -> Void) {
        withAnimation(UIAccessibility.isReduceMotionEnabled ? nil : Motion.easeInOut(0.28), change)
    }

    /// After a plugin's action or panel ran: the panel as it is now, and the controls it set kept as
    /// the cards keep them.
    func followRun() {
        faded { panel = store.panel() }
        readDrawn()
        readWeb()
        keepControls(store.takeControlsSet())
        read()
    }

    func closePanel() {
        store.closePanel()
        faded { panel = nil }
        readDrawn()
        readWeb()
    }

    /// The web panel read again, and what its plugin posted to its loaded page handed to it.
    private func readWeb() {
        let shown = store.webPanel()
        if (shown == nil) != (web == nil) { faded { web = shown } } else { web = shown }
        let scripts = store.takeWebScripts()
        for script in scripts {
            webPanelPage?.evaluateJavaScript(script)
        }
    }

    /// How the web panel's page's request for `url` is answered.
    func webPanelRequest(_ url: String) -> WebAnswer {
        store.webPanelRequest(url: url)
    }

    /// Whether the web panel's page may go to `url`: only its own pages.
    func webPanelNavigates(_ url: String) -> Bool {
        store.webPanelNavigates(url: url)
    }

    /// The web panel's page started loading: its plugin's posts wait for it.
    func webPanelLoading() {
        store.webPanelLoading()
    }

    /// The web panel's page loaded: the scripts handing it what waited, to run now.
    func webPanelLoaded() -> [String] {
        store.webPanelLoaded()
    }

    /// The web panel's page posted `text`: told to its plugin.
    func webPanelMessage(_ text: String) {
        _ = store.webPanelMessage(text: text)
    }

    private func readDrawn() {
        let shown = store.drawnPanel()
        if (shown == nil) != (drawn == nil) { faded { drawn = shown } } else { drawn = shown }
        if drawn == nil {
            drawnImages = [:]
        }
    }

    /// A touch on the drawn panel at `at`, in its points: told to its plugin (a finger here has no
    /// pressure to tell).
    func touchDrawn(_ pointer: DrawnPointer, at: CGPoint) {
        _ = store.drawnPanelPointer(pointer: pointer, x: Float(at.x), y: Float(at.y), pressure: nil)
    }

    /// The size the drawn panel shows at, in points: its plugin draws for it.
    func sizeDrawn(_ size: CGSize) {
        store.drawnPanelSize(width: Float(size.width), height: Float(size.height))
    }

    /// The images `panel`'s picture draws, by path, each decoded once and kept.
    func drawnImages(for panel: DrawnPanel) -> [String: UIImage] {
        var images: [String: UIImage] = [:]
        for op in panel.ops {
            guard case let .image(asset, _) = op, images[asset] == nil else { continue }
            let key = panel.plugin + "/" + asset
            let image: UIImage?
            if let kept = drawnImages[key] {
                image = kept
            } else {
                image = store.drawnPanelImage(asset: asset).flatMap { UIImage(data: $0) }
                drawnImages[key] = .some(image)
            }
            if let image {
                images[asset] = image
            }
        }
        return images
    }

    /// A choice picked from a plugin's menu by its `key`: the controls it set kept as the cards keep
    /// them; one no plugin on offers changes nothing.
    func choose(_ key: String) {
        keepControls(store.choose(key: key))
    }

    /// Moves plugin `id` to place `to` on the Plugins page, the order kept for the next start; what
    /// went wrong if it couldn't be.
    func move(_ id: String, to: Int) -> String? {
        let said = store.movePlugin(id: id, to: UInt32(max(to, 0)))
        read()
        return said
    }

    /// Plugins' controls `set` other than on their cards (a menu's choice, their own code): kept as
    /// the cards keep them, and the artwork follows.
    private func keepControls(_ given: [PluginControl]) {
        guard !given.isEmpty else { return }
        for control in given {
            switch control {
            case let .switch(one):
                keep(one.key, one.on ? "true" : "false")
            case let .slider(one):
                keep(one.key, "\(one.value)")
            case .file, .folder, .colour:
                break
            case let .texture(one):
                keep(one.key, "\(one.value)")
            }
        }
        changed()
    }

    /// A slider let go at `value`, or a choice made (`smoothly`: what it moves goes there on its way); a key
    /// no control has changes nothing.
    func setSlider(_ slider: PluginSlider, _ value: Float, smoothly: Bool = false) {
        guard let landed = store.setSlider(key: slider.key, value: value) else { return }
        keep(slider.key, "\(landed)")
        changed(smoothly: smoothly)
    }

    /// A drag of `slider` if it sizes the interface or a part of it: what the size shown goes by, no
    /// plugin told, until it is let go (`setSize`).
    func sizeDrag(_ slider: PluginSlider) -> SizeDrag? {
        let window = Interface.shared.window
        return store.sizeDrag(slider: slider, width: Float(window.width), height: Float(window.height))
    }

    /// A slider that sizes the interface let go at `value`, kept as it is, between two whole percents too.
    func setSize(_ slider: PluginSlider, _ value: Float) {
        guard let landed = store.setSize(key: slider.key, value: value) else { return }
        keep(slider.key, "\(landed)")
        changed()
    }

    /// `slider` as it is now, if a card still shows it.
    func sliderNow(_ slider: PluginSlider) -> PluginSlider {
        for plugin in plugins {
            for case .slider(let control) in plugin.controls + plugin.features.flatMap(\.controls) where control.key == slider.key {
                return control
            }
        }
        return slider
    }

    /// A slider dragged to `value`: what it sets shows, and is kept once it is let go (`setSlider`).
    func showSlider(_ slider: PluginSlider, _ value: Float) {
        if store.setSlider(key: slider.key, value: value) != nil {
            changed()
        }
    }

    /// A plugin's colour set on the wheel (hue, saturation and brightness, 0 to 1 each): the sliders
    /// it stands for kept as set on the card.
    func setColour(_ key: String, hue: Float, saturation: Float, brightness: Float) {
        keepControls(store.setColour(key: key, hue: hue, saturation: saturation, brightness: brightness))
    }

    /// A sound picked at `url` for a plugin's file control `key`: read in the background (any sound
    /// the system can play, a minute of it at most), then kept with the plugin; `told` if it can't be
    /// used.
    func pickSound(_ key: String, from url: URL, told: @escaping (String) -> Void) {
        let name = url.deletingPathExtension().lastPathComponent
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let wav = Self.wav(of: url)
            url.dropPickedCopy()
            DispatchQueue.main.async {
                guard let self else { return }
                if let wav, self.store.setSoundFile(key: key, name: name.isEmpty ? tr("Recording") : name, wav: wav) {
                    self.changed()
                } else {
                    told(tr("This sound couldn't be used."))
                }
            }
        }
    }

    /// A plugin's file control `key` lets its file go.
    func clearFile(_ key: String) {
        if store.clearFile(key: key) {
            changed()
        }
    }

    /// A version 2 plugin asked for a folder (`files.pick_folder`): the document picker shown for
    /// folders; the one picked, kept as a bookmark, is granted to the plugin, shown on its card and
    /// told it; nothing picked (Cancel, a picker that couldn't show) is told too.
    func askFolder(plugin: String, request: UInt64) {
        let store = self.store
        FilePicker.present(types: [UTType.folder], multiple: false, copies: false, onPicked: { [weak self] urls in
            guard let url = urls.first, let kept = SystemFolders.kept(url) else {
                store.folderPicked(plugin: plugin, request: request, location: nil, name: "")
                return
            }
            store.folderPicked(plugin: plugin, request: request, location: kept.location, name: kept.name)
            self?.changed()
        }, onCancelled: {
            store.folderPicked(plugin: plugin, request: request, location: nil, name: "")
        })
    }

    /// A folder picked at `url` with the document picker for a plugin's folder control `key`: kept
    /// with the plugin as a bookmark; `told` if it can't be used.
    func pickFolder(_ key: String, from url: URL, told: @escaping (String) -> Void) {
        guard let kept = SystemFolders.kept(url), store.setFolder(key: key, location: kept.location, name: kept.name) else {
            told(tr("This folder couldn't be used."))
            return
        }
        changed()
    }

    /// A plugin's texture control `key` set to `value` (a grain's number in the Source Library, 0
    /// for none, below 0 one of the plugin's own pictures); whether there is such a control.
    @discardableResult
    func setTexture(_ key: String, _ value: Int32) -> Bool {
        guard let landed = store.setTexture(key: key, value: value) else { return false }
        keep(key, "\(landed)")
        changed()
        return true
    }

    /// A picture picked at `url` for a plugin's file control `key`: read in the background, then
    /// kept with the plugin; `told` if it can't be used.
    func pickPicture(_ key: String, from url: URL, told: @escaping (String) -> Void) {
        keepPicture(key, from: url, told: told) { [weak self] in
            self?.changed()
        }
    }

    /// A picture picked at `url` into a plugin's file control `file`, then chosen for its texture
    /// control `texture` as `value`; `told` if it can't be used.
    func pickTexture(_ texture: String, file: String, value: Int32, from url: URL, told: @escaping (String) -> Void) {
        keepPicture(file, from: url, told: told) { [weak self] in
            guard let self else { return }
            if !self.setTexture(texture, value) {
                self.changed()
            }
        }
    }

    /// The picture at `url` kept for the file control `key` (a PNG or a JPEG, read in the
    /// background), then `kept`; `told` if it can't be used.
    private func keepPicture(_ key: String, from url: URL, told: @escaping (String) -> Void, kept: @escaping () -> Void) {
        let name = url.lastPathComponent
        let store = self.store
        DispatchQueue.global(qos: .userInitiated).async {
            let done = url.readPicked().map {
                store.setPictureFile(key: key, name: name.isEmpty ? tr("Picture") : name, bytes: $0)
            } ?? false
            url.dropPickedCopy()
            DispatchQueue.main.async {
                if done {
                    kept()
                } else {
                    told(tr("This picture couldn't be used. Pick a PNG or a JPEG."))
                }
            }
        }
    }

    /// The sound at `url` as a WAV file's bytes: one channel (all of them mixed), 16 bits, at its
    /// own rate, a minute of it at most. None if the system can't read it.
    private static func wav(of url: URL) -> Data? {
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped {
                url.stopAccessingSecurityScopedResource()
            }
        }
        guard let file = try? AVAudioFile(forReading: url) else { return nil }
        let format = file.processingFormat
        let rate = format.sampleRate
        guard rate >= 1 else { return nil }
        let frames = AVAudioFrameCount(max(0, min(file.length, AVAudioFramePosition(rate * 60))))
        guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames),
              (try? file.read(into: buffer, frameCount: frames)) != nil,
              let channels = buffer.floatChannelData else { return nil }
        let count = Int(format.channelCount)
        let length = Int(buffer.frameLength)
        guard count > 0, length > 0 else { return nil }
        var samples = [Int16](repeating: 0, count: length)
        for i in 0 ..< length {
            var sum: Float = 0
            for c in 0 ..< count {
                sum += channels[c][i]
            }
            samples[i] = Int16((min(max(sum / Float(count), -1), 1) * 32767).rounded())
        }
        var wav = Data()
        func put(_ text: String) {
            wav.append(contentsOf: Array(text.utf8))
        }
        func put32(_ v: UInt32) {
            withUnsafeBytes(of: v.littleEndian) { wav.append(contentsOf: $0) }
        }
        func put16(_ v: UInt16) {
            withUnsafeBytes(of: v.littleEndian) { wav.append(contentsOf: $0) }
        }
        let bytes = UInt32(length * 2)
        let hertz = UInt32(rate.rounded())
        put("RIFF")
        put32(36 + bytes)
        put("WAVE")
        put("fmt ")
        put32(16)
        put16(1)
        put16(1)
        put32(hertz)
        put32(hertz * 2)
        put16(2)
        put16(16)
        put("data")
        put32(bytes)
        for v in samples {
            put16(UInt16(bitPattern: v))
        }
        return wav
    }

    /// Removes an imported plugin, its folder and its values; it goes at once. Whether it could be.
    func remove(_ plugin: PluginInfo) -> Bool {
        guard let forget = store.remove(id: plugin.id) else { return false }
        forget.forEach { keep($0, nil) }
        changed()
        return true
    }

    /// No further than a file that can be taken, whatever it is; why not, if it can't be read.
    private static func read(_ url: URL, most: Int) throws -> Data {
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped {
                url.stopAccessingSecurityScopedResource()
            }
        }
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        return try file.read(upToCount: most) ?? Data()
    }

    /// Asks about the plugin file at `url`: nothing in it runs, and nothing is kept until it is
    /// accepted. What can't be imported says why: a file that can't be read in an alert (and the
    /// log), one refused through `told`. The picker's copy goes once it is read.
    func offer(_ url: URL, told: @escaping (String) -> Void) {
        let most = Int(pluginFileMostBytes()) + 1
        AppLog.info("import", "a plugin file offered (.\(url.pathExtension.lowercased()))")
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let read = Result { try Self.read(url, most: most) }
            url.dropPickedCopy()
            DispatchQueue.main.async {
                guard let self else { return }
                let bytes: Data
                switch read {
                case let .success(data):
                    bytes = data
                case let .failure(error):
                    ImportProblem.tell(tr("This plugin file couldn't be read."), reason: ImportProblem.reason(error))
                    return
                }
                let offer = self.store.inspect(bytes: bytes)
                if let refused = offer.refused {
                    AppLog.warn("import", "a plugin file refused: \(refused)")
                    told(refused)
                    return
                }
                self.offered = bytes
                self.offer = offer
            }
        }
    }

    func declineOffer() {
        offered = nil
        offer = nil
    }

    /// Keeps the file on offer. What went wrong, if something did.
    func acceptOffer() -> String? {
        let bytes = offered
        declineOffer()
        let said = bytes.flatMap { store.install(bytes: $0) }
        changed()
        return said
    }
}
