import SwiftUI
import UniformTypeIdentifiers

/// The Actions panel's Plugins tab, in place of rows: a card each, drawn from what the list says of
/// them, in the order they were put in. A card held by its name lifts and follows the finger or
/// Pencil; let go over another card, it takes that one's place. Import, beside the panel's title,
/// asks for a file (`importing`).
struct PluginList: View {
    let model: CanvasModel
    /// As tall as its cards may be: past that they scroll.
    var most: CGFloat = 760
    @Binding var importing: Bool

    @State private var plugins = PluginsModel.shared

    var body: some View {
        let shown = plugins.plugins
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(spacing: 20) {
                    RestrictedModeCard(plugins: plugins)
                    if shown.isEmpty {
                        Text(verbatim: tr("Nothing imported yet. Import a .procraft-plugin file to add one."))
                            .font(.system(size: 15))
                            .foregroundStyle(Pc.actionsRow)
                            .padding(16)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    ForEach(Array(shown.enumerated()), id: \.element.id) { i, plugin in
                        PluginCard(model: model, plugin: plugin)
                            .dropDestination(for: String.self) { ids, _ in
                                guard let id = ids.first, id != plugin.id, shown.contains(where: { $0.id == id }) else { return false }
                                if let said = plugins.move(id, to: i) {
                                    model.showNotice(said, warning: true)
                                }
                                return true
                            }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 20)
                .padding(.bottom, 13)
            }
            .scrollIndicators(.hidden)
            .frame(maxHeight: max(most, 88))
            .fixedSize(horizontal: false, vertical: true)
        }
        .filePicker(isPresented: $importing, types: [.item]) { urls in
            if let url = urls.first {
                plugins.offer(url) { model.showNotice($0, warning: true) }
            }
        }
        .onAppear { plugins.read() }
    }
}

/// Restricted mode at the top of the Plugins tab: while it's on, plugins from outside the app
/// don't run. Turning it off asks first (`PluginAlerts`).
private struct RestrictedModeCard: View {
    let plugins: PluginsModel

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 0) {
                Text(verbatim: tr("Restricted mode"))
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(1)
                Spacer(minLength: 8)
                Toggle("", isOn: Binding(get: { plugins.restricted }, set: { plugins.setRestricted($0) }))
                    .labelsHidden()
                    .tint(Pc.accent)
            }
            Text(verbatim: plugins.restricted
                ? tr("Community plugins are off. Turn off Restricted mode to use them.")
                : tr("Turn on Restricted mode to use the app without community plugins."))
                .font(.system(size: 14))
                .foregroundStyle(Pc.actionsRow)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Pc.actionsGroup, in: RoundedRectangle(cornerRadius: 22, style: .continuous))
    }
}

/// A plugin: its name and tag, what it does, what is the matter with it, its foot (its trash, its
/// switch and its gear), and, unfolded by the gear or as it is switched on, its controls whatever they are.
private struct PluginCard: View {
    let model: CanvasModel
    let plugin: PluginInfo
    /// Its settings show: not as the list opens; they open as it is switched on and close as it is
    /// switched off, and its gear opens and closes them either way.
    @State private var unfolded = false
    @Environment(\.accessibilityReduceMotion) private var still

    private var line: some View {
        Rectangle().fill(Pc.actionsSeparator).frame(height: 1)
    }

    private var about: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: plugin.name)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(Pc.panelTitle)
                .lineLimit(1)
            Text(verbatim: plugin.description)
                .font(.system(size: 14))
                .foregroundStyle(Pc.actionsRow)
                .padding(.top, 6)
            if let problem = plugin.problem {
                Text(verbatim: problem)
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(Pc.slideValue)
                    .padding(.top, 4)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        // held, the card is lifted by its name to another place
        .draggable(plugin.id)
    }

    private func control(_ control: PluginControl) -> some View {
        PluginControlView(model: model, control: control)
    }

    /// What it does when tapped, under its controls: faint, and not to be tapped, until it is on.
    private func action(_ action: PluginAction) -> some View {
        let acts = plugin.on && plugin.problem == nil
        return PluginActionRow(label: action.label) { model.runPluginAction(action.key) }
            .opacity(acts ? 1 : 0.4)
            .disabled(!acts)
            .allowsHitTesting(acts)
    }

    /// One of its features (interface 16): its name and words, and the switch that turns it on.
    private func featureHead(_ feature: PluginFeature) -> some View {
        let one = feature.control
        return HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: one.label)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(1)
                if !feature.description.isEmpty {
                    Text(verbatim: feature.description)
                        .font(.system(size: 14))
                        .foregroundStyle(Pc.actionsRow)
                }
            }
            Spacer(minLength: 0)
            PcSwitch(on: one.on)
        }
        .padding(.leading, 16)
        .padding(.trailing, 8)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { PluginsModel.shared.setSwitch(one.key, !one.on) }
    }

    /// Its settings and what it does when tapped, as its gear unfolds them.
    private var settings: some View {
        VStack(spacing: 0) {
            // a filter's own controls are on its panel; what the card shows comes with the list
            if !plugin.features.isEmpty {
                // its own, under none of its features (a folder of the whole plugin's)
                ForEach(plugin.top.indices, id: \.self) { i in
                    line
                    control(plugin.top[i])
                }
                // made of features: each a heading with its switch, what comes under it while it is on
                ForEach(plugin.features.indices, id: \.self) { f in
                    let feature = plugin.features[f]
                    line
                    featureHead(feature)
                    if feature.control.on {
                        VStack(spacing: 0) {
                            ForEach(feature.controls.indices, id: \.self) { i in
                                line
                                control(feature.controls[i])
                            }
                            ForEach(feature.actions.indices, id: \.self) { i in
                                line
                                action(feature.actions[i])
                            }
                        }
                        .transition(.opacity)
                    }
                }
            } else {
                ForEach(plugin.controls.indices, id: \.self) { i in
                    line
                    control(plugin.controls[i])
                }
                ForEach(plugin.actions.indices, id: \.self) { i in
                    line
                    action(plugin.actions[i])
                }
            }
        }
        .animation(folding, value: plugin.features.map(\.control.on))
    }

    /// Its foot: a trash button that removes it (which asks), its switch, and a gear that unfolds its
    /// settings under them.
    private var foot: some View {
        let plugins = PluginsModel.shared
        return HStack(spacing: 0) {
            // one of the app's own parts can't go
            if plugin.source == .file {
                // asked first, as on the other apps: the plugin and its settings go
                footButton(PcIcons.cardTrash, label: tr("Remove")) { plugins.removing = plugin }
            }
            Spacer(minLength: 0)
            // (kept off by Restricted mode, which its card says, it can't be flipped)
            PcSwitch(on: plugin.on)
                .opacity(plugin.heldBack ? 0.4 : 1)
                .frame(width: 75, height: 44)
                .contentShape(Rectangle())
                .onTapGesture { flip() }
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: plugin.name))
                .accessibilityAddTraits(.isToggle)
                .accessibilityValue(Text(verbatim: plugin.on ? "1" : "0"))
                .accessibilityAction { flip() }
                .disabled(plugin.heldBack)
            // (its place kept where a plugin has none, so the cards' switches stand in line)
            if hasSettings {
                footButton(PcIcons.gear, label: tr("Settings"), chosen: unfolded) { unfolded.toggle() }
            } else {
                Color.clear.frame(width: 44, height: 44)
            }
        }
        // the bin's picture (its ink 3 into its 24, 10 into its button) starts where the card's
        // words do, 16 in; the gear's (2.5 from its end) ends as far from the other edge
        .padding(.leading, 3)
        .padding(.trailing, 3.5)
        .padding(.bottom, 6)
    }

    /// Whether it has anything of its own to unfold: settings, or something it does when tapped.
    private var hasSettings: Bool {
        !plugin.controls.isEmpty || !plugin.top.isEmpty || !plugin.features.isEmpty || !plugin.actions.isEmpty
    }

    /// How its rows fold and unfold; at once where the system asks for less motion.
    private var folding: Animation? { still ? nil : .easeInOut(duration: 0.3) }

    private func flip() {
        guard !plugin.heldBack else { return }
        unfolded = !plugin.on
        PluginsModel.shared.setOn(plugin, !plugin.on)
    }

    /// A button at the foot, 44 across: `icon` in the accent while what it opens is `chosen`.
    private func footButton(_ icon: PcIcon, label: String, chosen: Bool = false, act: @escaping () -> Void) -> some View {
        Button(action: act) {
            PcIconView(icon, size: 24, color: chosen ? Pc.accent : Pc.actionsRow)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: label))
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 22, style: .circular)
        VStack(spacing: 0) {
            about
            foot
            if unfolded, hasSettings {
                settings
                    .transition(.opacity)
            }
        }
        .frame(maxWidth: .infinity, alignment: .top)
        .background(shape.fill(Pc.actionsGroup))
        .clipShape(shape)
        .animation(folding, value: unfolded)
    }
}

/// A file control on a card (a sound or a picture): its label, then the name of what was picked
/// and Clear, or Import; a tap on the row picks another.
struct PluginFileRow: View {
    let file: PluginFile
    let told: (String) -> Void

    @State private var picking = false

    private var picture: Bool {
        file.accepts == .picture
    }

    var body: some View {
        HStack(spacing: 0) {
            Text(verbatim: file.label)
                .font(.system(size: 17))
                .foregroundStyle(Pc.actionsRow)
                .lineLimit(1)
            Spacer(minLength: 0)
            if let chosen = file.chosen {
                Text(verbatim: chosen)
                    .font(.system(size: 15))
                    .foregroundStyle(Pc.slideValue)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.leading, 12)
                Text(verbatim: tr("Clear"))
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
                    .padding(.leading, 12)
                    .contentShape(Rectangle())
                    .onTapGesture { PluginsModel.shared.clearFile(file.key) }
            } else {
                Text(verbatim: tr("Import"))
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 44)
        .contentShape(Rectangle())
        .onTapGesture { picking = true }
        .filePicker(isPresented: $picking, types: [picture ? UTType.image : UTType.audio]) { urls in
            guard let url = urls.first else { return }
            if picture {
                PluginsModel.shared.pickPicture(file.key, from: url, told: told)
            } else {
                PluginsModel.shared.pickSound(file.key, from: url, told: told)
            }
        }
    }
}

/// A folder control on a card: its label, then the folder's name and Clear, or Choose; a tap on the
/// row picks another with the document picker.
struct PluginFolderRow: View {
    let folder: PluginFolder
    let told: (String) -> Void

    @State private var picking = false

    var body: some View {
        HStack(spacing: 0) {
            Text(verbatim: folder.label)
                .font(.system(size: 17))
                .foregroundStyle(Pc.actionsRow)
                .lineLimit(1)
            Spacer(minLength: 0)
            if let chosen = folder.chosen {
                Text(verbatim: chosen)
                    .font(.system(size: 15))
                    .foregroundStyle(Pc.slideValue)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.leading, 12)
                Text(verbatim: tr("Clear"))
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
                    .padding(.leading, 12)
                    .contentShape(Rectangle())
                    .onTapGesture { PluginsModel.shared.clearFile(folder.key) }
            } else {
                Text(verbatim: tr("Choose"))
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 44)
        .contentShape(Rectangle())
        .onTapGesture { picking = true }
        // the folder itself, kept to be reached later: not a copy
        .filePicker(isPresented: $picking, types: [UTType.folder], copies: false) { urls in
            guard let url = urls.first else { return }
            PluginsModel.shared.pickFolder(folder.key, from: url, told: told)
        }
    }
}

/// The one screen that asks whether to import a plugin file: what it is, and what it can do. Also
/// where a setting that has moved to a plugin is said, once, and where a texture control's sheet
/// opens over the whole window.
struct PluginAlerts: View {
    @State private var plugins = PluginsModel.shared
    /// What went wrong keeping a file.
    @State private var failed: String?
    /// A plugin asked about that couldn't be removed.
    @State private var notRemoved = false

    var body: some View {
        ZStack {
            if let ask = plugins.texturing {
                // laid out at the interface's size, from the window's corner
                GeometryReader { place in
                    TextureLibrary(ask: ask)
                        .sized(Interface.shared.screen(place.size))
                }
                .ignoresSafeArea()
            }
            AlertView(
                content: plugins.movedNotice.map {
                    AlertContent(title: tr("Now a plugin"), message: $0, action: tr("OK"), destructive: false, alone: true)
                },
                onCancel: { plugins.movedNoticeRead() },
                onAction: { plugins.movedNoticeRead() }
            )
            AlertView(
                content: plugins.safeModeOffer.map {
                    AlertContent(
                        title: tr("Start with plugins off?"),
                        message: $0.message,
                        action: tr("Turn Them Off"),
                        destructive: false,
                        cancel: tr("Keep Them On")
                    )
                },
                onCancel: { plugins.answerSafeMode(false) },
                onAction: { plugins.answerSafeMode(true) }
            )
            AlertView(
                content: plugins.askingRestrictedOff
                    ? AlertContent(title: tr("Turn off Restricted mode?"), message: plugins.store.fullAccessWarning(), action: tr("Turn Off"))
                    : nil,
                onCancel: { plugins.askingRestrictedOff = false },
                onAction: { plugins.setRestricted(false, sure: true) }
            )
            AlertView(
                content: plugins.offer.map {
                    AlertContent(title: $0.name, message: $0.message, action: tr("Import"), destructive: false)
                },
                onCancel: { plugins.declineOffer() },
                onAction: { failed = plugins.acceptOffer() }
            )
            AlertView(
                content: failed.map {
                    AlertContent(title: tr("Can't import this file"), message: $0, action: tr("OK"), destructive: false, alone: true)
                },
                onCancel: { failed = nil },
                onAction: { failed = nil }
            )
            AlertView(
                content: plugins.removing.map {
                    AlertContent(
                        title: tr("Remove this plugin?"),
                        message: tr("“{0}” goes, and its settings with it.", $0.name),
                        action: tr("Remove"),
                        icon: PcIcons.trash
                    )
                },
                onCancel: { plugins.removing = nil },
                onAction: {
                    if let plugin = plugins.removing, !plugins.remove(plugin) {
                        notRemoved = true
                    }
                    plugins.removing = nil
                }
            )
            AlertView(
                content: notRemoved
                    ? AlertContent(title: tr("This plugin couldn't be removed."), action: tr("OK"), destructive: false, alone: true)
                    : nil,
                onCancel: { notRemoved = false },
                onAction: { notRemoved = false }
            )
        }
    }
}

extension CanvasModel {
    /// The session goes by the plugins that reach a canvas.
    func applyPlugins() {
        let plugins = PluginsModel.shared.store
        session.usePlugins(plugins: plugins)
        session.setInterfaceSize(size: Float(Interface.shared.scale))
        // what they show changes with them: the layers' rows (a label a plugin gives), and the
        // library, once a plugin turned on gave it the brushes it comes with
        readLayers()
        if session.takeBrushesChanged() {
            libraryChanged()
        }
        followStrokeSound()
        // how they lay the floating panels out
        followLayout()
    }

    /// Plays the artwork's strokes while a plugin makes their sound (and the app is in front).
    func followStrokeSound() {
        StrokeSound.shared.follow(session, on: PluginsModel.shared.store.makesStrokeSound())
    }

    /// A plugin's action run on the artwork (a row tapped), off the main thread (it may take
    /// seconds): the panel closes so what it does shows, and what it says, or its stopping, is told.
    func runPluginAction(_ key: String) {
        runPlugin(key, at: nil)
    }

    /// A Pencil gesture set to a plugin's action: it runs where the Pencil is (window pixels), where
    /// a ring it shows opens.
    func runPluginAction(_ key: String, x: Float, y: Float) {
        runPlugin(key, at: CGPoint(x: CGFloat(x), y: CGFloat(y)))
    }

    private func runPlugin(_ key: String, at: CGPoint?) {
        closePanels()
        let plugins = PluginsModel.shared
        let store = plugins.store
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            if let at {
                _ = store.runActionAt(key: key, session: session, x: Float(at.x), y: Float(at.y))
            } else {
                _ = store.runAction(key: key, session: session)
            }
            DispatchQueue.main.async {
                self?.afterPlugin(session)
                // an action may turn the view, settling into place
                self?.followView()
            }
        }
    }

    /// What version 2 plugins changed off the main thread, read again, and the app's commands they
    /// ran done as the QuickMenu's buttons and the keyboard's shortcuts do them.
    func pluginsWoke() {
        afterPlugin(session)
        for command in PluginsModel.shared.store.takeCommands() {
            switch command {
            case let .quick(action, x, y):
                runQuickAction(action, at: CGPoint(x: CGFloat(x), y: CGFloat(y)))
            case let .key(shortcut):
                runKeyShortcut(shortcut)
            }
        }
    }

    /// Row `row` of the plugin's panel touched with `value`: told to the plugin off the main
    /// thread, and the panel shown as it answers (or closed).
    func touchPluginPanel(_ row: Int, _ value: Float) {
        let store = PluginsModel.shared.store
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            _ = store.panelTouched(row: UInt32(max(row, 0)), value: value, session: session)
            DispatchQueue.main.async { self?.afterPlugin(session) }
        }
    }

    /// The key `press` the plugin's panel asked for: told to the plugin off the main thread (as a
    /// touch on the panel is), and the panel shown as it answers.
    func pluginPanelKey(_ press: KeyCombo) {
        let store = PluginsModel.shared.store
        let session = session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            _ = store.panelKey(press: press, session: session)
            DispatchQueue.main.async { self?.afterPlugin(session) }
        }
    }

    func closePluginPanel() {
        PluginsModel.shared.closePanel()
    }

    /// What a plugin's action or panel changed, read again: its panel, the controls it set, the
    /// colour and brush, what it said, and the library if it changed a brush.
    private func afterPlugin(_ session: CanvasSession) {
        guard session === self.session else { return }
        PluginsModel.shared.followRun()
        followPluginBrush()
        if let failure = session.takeFailure() {
            showNotice(failure, warning: true)
        }
        if session.takeBrushesChanged() {
            libraryChanged()
        }
        refresh()
    }

    func setPluginFilterSlider(_ key: String, _ value: Float) {
        _ = session.pluginFilterSlider(key: key, value: value, done: false)
        readAdjust()
    }

    /// The finger left the slider `key`: a filter too slow to follow it redraws now.
    func letGoPluginFilter(_ key: String) {
        for control in adjustShown?.plugin?.controls ?? [] {
            if case let .slider(slider) = control, slider.key == key {
                _ = session.pluginFilterSlider(key: key, value: slider.value, done: true)
            }
        }
    }

    func setPluginFilterSwitch(_ key: String, _ on: Bool) {
        session.pluginFilterSwitch(key: key, on: on)
        readAdjust()
    }

    /// A filter that stopped was closed by the core, which says why.
    func checkPluginFilter() {
        guard adjustment == .plugin, session.adjustmentShown().adjustment == nil else { return }
        if let failure = session.takeFailure() {
            showNotice(failure, warning: true)
        }
        adjustMenuAt = nil
        readAdjust()
        refresh()
    }
}
