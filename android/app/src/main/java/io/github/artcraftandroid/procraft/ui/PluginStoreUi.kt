package io.github.artcraftandroid.procraft.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.PluginBrowse
import io.github.artcraftandroid.procraft.canvas.StorePicture
import io.github.artcraftandroid.procraft.canvas.StorePictureSize
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.RemovedCore
import io.github.artcraftandroid.procraft.core.registrySortNames
import io.github.artcraftandroid.procraft.tr

private val SearchFill = Color(0x1F767680)
private val SearchHint = Color(0x4DEBEBF5)
private val CodeFill get() = if (Pc.light) Color(0x14000000) else Color(0x14FFFFFF)
private val RemoveRed = Color(0xFFFF453A)

/** A section's heading on the Plugins page (Core plugins, Community plugins): bold, small, over its cards. */
@Composable
internal fun PluginsSection(title: String) {
    Box(Modifier.fillMaxWidth().height(32.dp), contentAlignment = Alignment.BottomStart) {
        Text(title, color = Pc.PanelTitle, fontSize = 14.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 13.dp, bottom = 4.dp))
    }
}

/** The core plugins removed, each with Restore: back as it came with the app, off. */
@Composable
internal fun RemovedCoreCard(removed: List<RemovedCore>, onRestore: (String) -> Unit) {
    if (removed.isEmpty()) return
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
        Text(tr("Removed core plugins"), color = Pc.PanelTitle, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(start = 16.dp, top = 12.dp, bottom = 4.dp))
        removed.forEachIndexed { i, r ->
            if (i > 0) StoreSeparator()
            Row(Modifier.fillMaxWidth().clickable { onRestore(r.id) }.height(44.dp).padding(start = 16.dp, end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(r.name, color = Pc.ActionsRow, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Text(tr("Restore"), color = Pc.Accent, fontSize = 17.sp, maxLines = 1)
            }
        }
    }
}

/** The Community section's rows into the plugin store: Browse (with the updates known) and Check for updates. */
@Composable
internal fun BrowsePluginsRow(browse: PluginBrowse, restricted: Boolean, onOpen: () -> Unit) {
    LaunchedEffect(Unit) { browse.countUpdates() }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
        Row(Modifier.fillMaxWidth().clickable(onClick = onOpen).height(52.dp).padding(start = 16.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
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

/** A page's head: back, the title, and a word at the right that does something ([action]). */
@Composable
private fun StoreHead(title: String, onBack: () -> Unit, action: String? = null, onAction: () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(start = 8.dp, top = 12.dp).height(44.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp, 34.dp).clickable(onClick = onBack), contentAlignment = Alignment.Center) {
            Icon(PcIcons.ChevronLeft, contentDescription = tr("Back"), tint = Pc.PanelTitle, modifier = Modifier.size(22.dp))
        }
        Text(title, color = Pc.PanelTitle, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (action != null) {
            Box(Modifier.height(34.dp).clickable(onClick = onAction).padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                Text(action, color = Pc.Accent, fontSize = 17.sp, maxLines = 1)
            }
        }
    }
}

/** Browse's search field: a magnifier, the words typed, what it says while empty, and a mark that clears it once there are words. */
@Composable
internal fun StoreSearch(query: String, onQuery: (String) -> Unit) {
    val focus = LocalFocusManager.current
    Row(Modifier.fillMaxWidth().height(40.dp).clip(RoundedCornerShape(10.dp)).background(SearchFill), verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(41.dp, 40.dp)) {
            val c = Offset(size.width * 0.47f, size.height * 0.46f)
            val r = 7.dp.toPx()
            drawCircle(SearchHint, r, c, style = Stroke(2.dp.toPx()))
            val d = r * 0.7071f
            drawLine(SearchHint, c + Offset(d, d), c + Offset(d + 5.dp.toPx(), d + 5.dp.toPx()), 2.4.dp.toPx(), cap = StrokeCap.Round)
        }
        Box(Modifier.weight(1f).padding(end = 10.dp), contentAlignment = Alignment.CenterStart) {
            if (query.isEmpty()) Text(tr("Search plugins"), color = SearchHint, fontSize = 17.sp, maxLines = 1)
            BasicTextField(
                query,
                onValueChange = onQuery,
                singleLine = true,
                textStyle = TextStyle(color = Pc.PanelTitle, fontSize = 17.sp),
                cursorBrush = SolidColor(Pc.Accent),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (query.isNotEmpty()) {
            Box(Modifier.size(40.dp).clickable { onQuery("") }, contentAlignment = Alignment.Center) {
                ClearMark()
            }
        }
    }
}

/** Clears a field: a round mark with a cross cut out of it, our own. */
@Composable
private fun ClearMark() {
    Canvas(Modifier.size(17.dp)) {
        drawCircle(SearchHint)
        val d = size.width * 0.2f
        val c = Offset(size.width / 2f, size.height / 2f)
        val ink = if (Pc.light) Color.White else Color.Black.copy(alpha = 0.75f)
        drawLine(ink, c + Offset(-d, -d), c + Offset(d, d), 1.6.dp.toPx(), cap = StrokeCap.Round)
        drawLine(ink, c + Offset(d, -d), c + Offset(-d, d), 1.6.dp.toPx(), cap = StrokeCap.Round)
    }
}

/** A small download mark (an arrow into a tray), our own, in [ink]. */
@Composable
private fun DownloadMark(ink: Color) {
    Canvas(Modifier.size(13.dp)) {
        val w = 1.4.dp.toPx()
        val (x, top, tip) = Triple(size.width / 2f, size.height * 0.08f, size.height * 0.66f)
        drawLine(ink, Offset(x, top), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(x - size.width * 0.26f, tip - size.height * 0.26f), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(x + size.width * 0.26f, tip - size.height * 0.26f), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(size.width * 0.1f, size.height * 0.92f), Offset(size.width * 0.9f, size.height * 0.92f), w, cap = StrokeCap.Round)
    }
}

/** "Installed" beside a plugin's name. */
@Composable
private fun InstalledFlair(card: RegistryCard) {
    if (card.installed == null) return
    Box(Modifier.padding(start = 6.dp).clip(RoundedCornerShape(6.dp)).background(Pc.TabIdle.copy(alpha = 0.22f)).padding(horizontal = 6.dp, vertical = 1.dp)) {
        Text(tr("Installed"), color = Pc.Accent, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}

/** A plugin's card in Browse: its name (and Installed), by whom, its downloads, when it was updated, what it does, and its picture at the right if it has one; an update's badge at its corner. */
@Composable
internal fun StoreCard(card: RegistryCard, pictures: StorePictures, onOpen: () -> Unit) {
    Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup).clickable(onClick = onOpen)) {
        val picture = card.picture?.takeIf { pictures.at(it, StorePictureSize.CARD) != StorePicture.Missing }
        Column(Modifier.fillMaxWidth().padding(16.dp, 12.dp)) {
            Row {
                Column(Modifier.weight(1f)) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(end = if (card.update && picture == null) 64.dp else 0.dp)) {
                        Text(card.name, color = Pc.PanelTitle, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                        InstalledFlair(card)
                    }
                    Text(card.authorLine, color = Pc.TabIdle, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 4.dp)) {
                        DownloadMark(Pc.TabIdle)
                        Text(card.downloadsCount, color = Pc.TabIdle, fontSize = 13.sp, maxLines = 1, modifier = Modifier.padding(start = 4.dp))
                    }
                    card.updatedText?.let { Text(it, color = Pc.TabIdle, fontSize = 13.sp, maxLines = 1, modifier = Modifier.padding(top = 2.dp)) }
                }
                picture?.let { StoreCardPicture(it, pictures, CodeFill, Modifier.padding(start = 12.dp)) }
            }
            Text(card.description, color = Pc.ActionsRow, fontSize = 14.sp, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        }
        if (card.update) {
            Box(Modifier.align(Alignment.TopEnd).padding(12.dp).clip(RoundedCornerShape(9.dp)).background(Pc.Accent).padding(horizontal = 8.dp, vertical = 2.dp)) {
                Text(tr("Update"), color = Color.White, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
        }
    }
}

/** Browse's controls on a card: the order (tapped: its choices) and Show installed only. */
@Composable
private fun StoreControls(browse: PluginBrowse) {
    var choosing by remember { mutableStateOf(false) }
    val names = registrySortNames()
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
        Row(Modifier.fillMaxWidth().clickable { choosing = !choosing }.height(44.dp).padding(start = 16.dp, end = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Sort by"), color = Pc.ActionsRow, fontSize = 17.sp, maxLines = 1, modifier = Modifier.weight(1f))
            Text(names.getOrElse(browse.sort.ordinal) { browse.sort.name }, color = Pc.TabIdle, fontSize = 15.sp, maxLines = 1)
        }
        if (choosing) {
            RegistrySort.entries.forEachIndexed { i, by ->
                StoreSeparator()
                Row(
                    Modifier.fillMaxWidth().clickable {
                        choosing = false
                        browse.sortBy(by)
                    }.height(44.dp).padding(start = 32.dp, end = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(names.getOrElse(i) { by.name }, color = if (by == browse.sort) Pc.Accent else Pc.ActionsRow, fontSize = 17.sp, maxLines = 1, modifier = Modifier.weight(1f))
                    if (by == browse.sort) Icon(PcIcons.DoneTick, contentDescription = null, tint = Pc.Accent, modifier = Modifier.size(24.dp))
                }
            }
        }
        StoreSeparator()
        Row(Modifier.fillMaxWidth().clickable { browse.showInstalledOnly(!browse.installedOnly) }.height(44.dp).padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Show installed only"), color = Pc.ActionsRow, fontSize = 17.sp, maxLines = 1, modifier = Modifier.weight(1f))
            Switch(browse.installedOnly, true)
        }
    }
}

/**
 * Plugins › Browse plugins: the search field, the order and Show installed only, how many show, then a
 * card for each plugin of the store's list this app runs (tapped: its page), and Install from URL at
 * the foot. Refresh reads the list again; a line above the list says why it couldn't be.
 */
@Composable
internal fun PluginBrowsePage(browse: PluginBrowse, onBack: () -> Unit, onOpen: (String) -> Unit) {
    BackHandler(onBack = onBack)
    LaunchedEffect(Unit) { browse.open() }
    StoreHead(tr("Browse plugins"), onBack, if (browse.reading) tr("Reading…") else tr("Refresh")) { browse.refresh() }
    Column(
        Modifier.heightIn(max = 760.dp).kineticVerticalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 13.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        StoreSearch(browse.query, browse::search)
        StoreControls(browse)
        val list = browse.list
        list?.note?.let { Text(it, color = Pc.SlideValue, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 4.dp)) }
        if (list != null && list.cards.isNotEmpty()) Text(list.summary, color = Pc.TabIdle, fontSize = 13.sp, modifier = Modifier.padding(horizontal = 4.dp))
        if (list != null && list.cards.isEmpty()) {
            Text(if (browse.reading) tr("Reading the plugin list…") else list.empty, color = Pc.ActionsRow, fontSize = 15.sp, modifier = Modifier.padding(16.dp))
        }
        for (card in list?.cards.orEmpty()) androidx.compose.runtime.key(card.id) { StoreCard(card, browse.pictures) { onOpen(card.id) } }
        Box(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup).clickable(enabled = !browse.fetching) { browse.askUrl() }.height(44.dp).padding(horizontal = 16.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(if (browse.fetching) tr("Downloading…") else tr("Install from URL"), color = Pc.Accent, fontSize = 17.sp, maxLines = 1)
        }
    }
}

/** A button on a plugin's page: blue words, or red for Remove. */
@Composable
internal fun StoreButton(label: String, red: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(44.dp).clickable(enabled = enabled, onClick = onClick).padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
        Text(label, color = if (!enabled) Pc.ActionsDisabled else if (red) RemoveRed else Pc.Accent, fontSize = 17.sp, maxLines = 1)
    }
}

/** A line of a plugin's page that opens [url] in the system's browser when it has one (blue then), else plain. */
@Composable
private fun LinkLine(text: String, url: String?) {
    val context = LocalContext.current
    val tap = if (url != null) Modifier.clickable { openWebPage(context, url) } else Modifier
    Text(text, color = if (url != null) Pc.Accent else Pc.ActionsRow, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp).then(tap))
}

@Composable
internal fun StoreSeparator() = Box(Modifier.fillMaxWidth().height(1.dp).background(Pc.ActionsSeparator))

/**
 * A plugin's page: its name (and Installed), downloads, versions, who made it, its repository (opened
 * in the system's browser), when it was last updated and what it does; Install or Update, Turn on or
 * off and Remove ([onTurn], [onRemove] as on its card); what it can do while it's installed (the
 * import screen says it before it is installed); its release's notes and its README with its
 * pictures (tapped: over the window).
 */
@Composable
internal fun PluginStorePage(browse: PluginBrowse, onBack: () -> Unit, onTurn: (String, Boolean) -> Unit, onRemove: (String) -> Unit) {
    BackHandler(onBack = onBack)
    val page: RegistryPage = browse.page ?: return
    val card = page.card
    val context = LocalContext.current
    StoreHead(card.name, onBack)
    Column(
        Modifier.heightIn(max = 760.dp).kineticVerticalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 13.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup)) {
            Column(Modifier.padding(16.dp, 12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(card.name, color = Pc.PanelTitle, fontSize = 19.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, modifier = Modifier.weight(1f, fill = false))
                    InstalledFlair(card)
                }
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 6.dp)) {
                    DownloadMark(Pc.TabIdle)
                    Text(card.downloadsCount, color = Pc.ActionsRow, fontSize = 14.sp, modifier = Modifier.padding(start = 4.dp))
                }
                page.versionLine?.let { Text(it, color = Pc.ActionsRow, fontSize = 14.sp, modifier = Modifier.padding(top = 4.dp)) }
                LinkLine(card.authorLine, page.authorUrl)
                Row(Modifier.padding(top = 4.dp)) {
                    Text(tr("Repository: "), color = Pc.ActionsRow, fontSize = 14.sp)
                    Text(page.repoLine, color = Pc.Accent, fontSize = 14.sp, modifier = Modifier.clickable { openWebPage(context, page.repoUrl) })
                }
                page.updatedLine?.let { LinkLine(it, page.updatedUrl) }
                Text(card.description, color = Pc.PanelTitle, fontSize = 15.sp, modifier = Modifier.padding(top = 10.dp))
                page.restrictedNote?.let { Text(it, color = Pc.SlideValue, fontSize = 14.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(top = 8.dp)) }
                page.note?.let { Text(it, color = Pc.SlideValue, fontSize = 14.sp, modifier = Modifier.padding(top = 8.dp)) }
            }
            val busy = browse.fetching
            val on = page.on
            if (on == null) {
                StoreSeparator()
                StoreButton(if (busy) tr("Downloading…") else tr("Install"), enabled = !busy) { browse.install(card.id) }
            } else {
                if (card.update) {
                    StoreSeparator()
                    StoreButton(if (busy) tr("Downloading…") else tr("Update"), enabled = !busy) { browse.install(card.id) }
                }
                StoreSeparator()
                StoreButton(if (on) tr("Turn off") else tr("Turn on")) { onTurn(card.id, !on) }
                StoreSeparator()
                StoreButton(tr("Remove"), red = true) { onRemove(card.id) }
            }
            // the address Install from URL takes, to pass on
            var copied by remember(card.id) { mutableStateOf(false) }
            StoreSeparator()
            StoreButton(if (copied) tr("Link copied") else tr("Copy link")) {
                val board = context.getSystemService(android.content.ClipboardManager::class.java)
                copied = runCatching { board?.setPrimaryClip(android.content.ClipData.newPlainText(card.name, page.repoUrl)) }.isSuccess
            }
            page.fundingUrl?.let { url ->
                StoreSeparator()
                StoreButton(tr("Support the author")) { openWebPage(context, url) }
            }
        }
        page.canDo?.let {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup).padding(16.dp, 12.dp)) {
                Text(tr("What it can do"), color = Pc.PanelTitle, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                Text(it, color = Pc.ActionsRow, fontSize = 14.sp, modifier = Modifier.padding(top = 6.dp))
            }
        }
        if (page.notes.isNotEmpty()) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(22.dp)).background(Pc.ActionsGroup).padding(16.dp, 12.dp)) {
                Text(tr("What's new"), color = Pc.PanelTitle, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(bottom = 6.dp))
                ReadmeView(page.notes, Pc.ActionsRow, Pc.PanelTitle, Pc.TabIdle, CodeFill)
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(Pc.TabIdle.copy(alpha = 0.3f)))
        page.noReadme?.let { Text(it, color = Pc.TabIdle, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 4.dp)) }
        if (page.readme.isNotEmpty()) ReadmeView(page.readme, Pc.ActionsRow, Pc.PanelTitle, Pc.TabIdle, CodeFill, Modifier.padding(horizontal = 4.dp), browse.pictures)
    }
    StorePictureOver(browse.pictures)
}
