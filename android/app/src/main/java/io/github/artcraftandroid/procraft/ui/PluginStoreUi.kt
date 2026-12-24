package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.canvas.PluginBrowse
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.tr

private val SearchFill = Color(0x1F767680)
private val SearchHint get() = if (Pc.light) Color(0x4D3C3C43) else Color(0x4DEBEBF5)
private val CodeFill get() = if (Pc.light) Color(0x14000000) else Color(0x14FFFFFF)

/** The Plugins page's rows into the plugin store: Browse (with the updates known) and Check for updates. */
@Composable
internal fun BrowsePluginsRow(browse: PluginBrowse, restricted: Boolean) {
    LaunchedEffect(Unit) { browse.countUpdates() }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
        Row(Modifier.fillMaxWidth().clickable { browse.openWindow() }.height(52.dp).padding(start = 16.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(tr("Browse plugins"), color = Pc.PanelTitle, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
            val updates = browse.updates
            if (updates > 0) {
                Text(if (updates == 1) tr("1 update") else tr("{0} updates", updates), color = Pc.Accent, fontSize = 15.sp, maxLines = 1, modifier = Modifier.padding(end = 6.dp))
            }
            Icon(PcIcons.ChevronRight, contentDescription = null, tint = Pc.TabIdle, modifier = Modifier.size(20.dp))
        }
        StoreSeparator()
        StoreButton(if (browse.reading) tr("Checking…") else tr("Check for updates"), enabled = !browse.reading) { browse.checkUpdates() }
        // (not while Restricted mode is on: the plugins from outside don't run then)
        if (browse.updateList.isNotEmpty() && !restricted) {
            StoreSeparator()
            StoreButton(if (browse.updatingAll) tr("Updating…") else tr("Update all"), enabled = !browse.updatingAll && !browse.fetching) { browse.updateAll() }
        }
    }
}

/** A row of the store's card on the Plugins page: blue words. */
@Composable
private fun StoreButton(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(44.dp).clickable(enabled = enabled, onClick = onClick).padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
        Text(label, color = if (!enabled) Pc.ActionsDisabled else Pc.Accent, fontSize = 17.sp, maxLines = 1)
    }
}

@Composable
internal fun StoreSeparator() = Box(Modifier.fillMaxWidth().height(1.dp).background(Pc.ActionsSeparator))

/** The Full interface's colours for a plugin's page, as it is now, light or dark. */
internal fun storePageInks() = StorePageInks(Pc.ActionsRow, Pc.PanelTitle, Pc.TabIdle, Pc.Accent, Color.White, if (Pc.light) CodeFill else Pc.ActionsGroup, Pc.ActionsDisabled, CodeFill)

/** The Full interface's look for Browse plugins' window: the Actions panel's, solid. */
internal fun storeWindowLook() = StoreWindowLook(
    fill = Pc.PopoverFill,
    // (a card's own fill is the panel's in the light interface: apart from each other in columns, they must show)
    group = if (Pc.light) CodeFill else Pc.ActionsGroup,
    title = Pc.PanelTitle,
    row = Pc.ActionsRow,
    faint = Pc.TabIdle,
    accent = Pc.Accent,
    onAccent = Color.White,
    disabled = Pc.ActionsDisabled,
    line = Pc.ActionsSeparator,
    field = SearchFill,
    hint = SearchHint,
    dim = Color(0x99000000),
    page = storePageInks(),
    corner = Pc.PopoverCorner,
    cardCorner = 22.dp,
)

/** The panels' own scrolling, a page left as theirs are, and the panels' ticked menu for the order and which show. */
internal val PanelMoves = StoreWindowMoves(
    fling = { rememberScrollFling() },
    edges = { rememberScrollEdges() },
    scroll = { kineticVerticalScroll(it) },
    backAtOnce = true,
) { look, names, at, onPick ->
    CompositionLocalProvider(LocalDensity provides popupDensity(MATCHED_POPUP_TEXT)) {
        TickMenu(look.widthIn(TickMenuWidth, 320.dp).width(IntrinsicSize.Max), names, at, fits = true, onPick = onPick)
    }
}

/**
 * Browse plugins' window over the canvas ([StoreWindow]): it slides up over it and back down as the
 * full-screen pages do ([PagePresence]), and what is asked from it (an address to install from, whether a plugin is to go) is asked over it.
 */
@Composable
internal fun PluginStoreWindow(vm: CanvasViewModel) {
    val browse = vm.pluginBrowse
    var removing by remember { mutableStateOf<PluginInfo?>(null) }
    PagePresence(browse.windowOpen) { up ->
        StoreWindow(
            browse, storeWindowLook(), PanelMoves, onRemove = { id -> removing = vm.pluginList.firstOrNull { it.id == id } }, up = up,
            // what is told meanwhile, over the window rather than under the bar it covers
            over = { Box(Modifier.align(Alignment.TopCenter)) { NoticeBand(vm.notice, 0.dp, vm::noticeGone) {} } },
        )
    }
    // Install from URL: a repository or a plugin file's address
    Alert(
        if (browse.askingUrl) Unit else null,
        title = { tr("Install from URL") },
        message = { tr("A GitHub repository (owner/name or its address), or the https address of a plugin file.") },
        action = tr("Install"),
        onCancel = browse::cancelUrl,
        onAction = { browse.installUrl() },
        destructive = false,
        field = browse.urlText,
        onField = { browse.urlText = it },
    )
    RemovePluginAlert(vm, removing) { removing = null }
}

/** Whether plugin [removing] is to go: asked from its card on the Plugins page and from its page in the store. */
@Composable
internal fun RemovePluginAlert(vm: CanvasViewModel, removing: PluginInfo?, onDone: () -> Unit) {
    Alert(
        removing,
        title = { tr("Remove this plugin?") },
        message = { tr("“{0}” goes, and its settings with it.", it.name) },
        action = tr("Remove"),
        icon = PcIcons.Trash,
        onCancel = onDone,
        onAction = {
            onDone()
            vm.removePlugin(it)
        },
    )
}
