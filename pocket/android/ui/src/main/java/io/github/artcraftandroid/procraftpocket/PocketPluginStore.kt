package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.PluginBrowse
import io.github.artcraftandroid.procraft.canvas.StorePicture
import io.github.artcraftandroid.procraft.canvas.StorePictureSize
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.RegistryLine
import io.github.artcraftandroid.procraft.core.RegistryShow
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.registryShowNames
import io.github.artcraftandroid.procraft.core.registrySortNames
import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.ui.ReadmeView
import io.github.artcraftandroid.procraft.ui.StoreCardPicture
import io.github.artcraftandroid.procraft.ui.StorePictureOver
import io.github.artcraftandroid.procraft.ui.openWebPage
import io.github.artcraftandroid.procraft.ui.pageLine

/** The words Prefs › Plugins' Browse row shows at its end: how many updates are known, if any. */
fun browseRowEnd(updates: Int): String? = when {
    updates <= 0 -> null
    updates == 1 -> tr("1 update")
    else -> tr("{0} updates", updates)
}

/** Whether the Plugins page's Update all shows: an update is known, and Restricted mode (the plugins from outside don't run) is off. */
fun updateAllShows(updates: Int, restricted: Boolean): Boolean = updates > 0 && !restricted

/** Whether installed plugin [id]'s card has its Update row: [updates] lists the ids with one known. */
fun updateRowShows(updates: List<String>, id: String, restricted: Boolean): Boolean = !restricted && id in updates

/** Whether the search over the installed plugins shows: more than one plugin to choose from, or words in it. */
fun pluginSearchShows(count: Int, query: String): Boolean = count > 1 || query.isNotBlank()

/** An installed plugin's lines under its name on the Plugins page, in order: its words, its version and author, how much of it this interface has, why it does nothing, and (if the plugin list lost it) what is said of that. */
fun pluginCardLines(description: String, byline: String, reach: String?, problem: String?, note: String?): List<String> =
    listOfNotNull(description.ifBlank { null }, byline, reach, problem, note)

/** A plugin's lines under its name in Browse: who made it, its downloads, and when it was updated if known. */
fun storeCardLines(card: RegistryCard): List<String> =
    listOfNotNull(card.authorLine, card.downloadsText, card.updatedText)

/** A text field on a row: [hint] while it's empty, a mark that clears it once there is text. */
@Composable
internal fun FieldRow(text: String, hint: String, onText: (String) -> Unit, url: Boolean = false) {
    val c = LocalPocketColors.current
    Box(Modifier.fillMaxWidth().height(PocketSize.RowHeight).padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
        if (text.isEmpty()) Text(hint, color = c.secondaryText, fontSize = 17.sp, maxLines = 1)
        BasicTextField(
            text,
            onText,
            singleLine = true,
            textStyle = TextStyle(color = c.rowText, fontSize = 17.sp),
            cursorBrush = SolidColor(c.accent),
            keyboardOptions = KeyboardOptions(keyboardType = if (url) KeyboardType.Uri else KeyboardType.Text, imeAction = if (url) ImeAction.Go else ImeAction.Search),
            modifier = Modifier.fillMaxWidth().padding(end = if (text.isEmpty()) 0.dp else 32.dp),
        )
        if (text.isNotEmpty()) {
            Box(Modifier.align(Alignment.CenterEnd).size(40.dp).clickable { onText("") }, contentAlignment = Alignment.Center) {
                Canvas(Modifier.size(17.dp)) {
                    drawCircle(c.secondaryText)
                    val d = size.width * 0.2f
                    val m = Offset(size.width / 2f, size.height / 2f)
                    val w = 1.6.dp.toPx()
                    drawLine(c.field, m + Offset(-d, -d), m + Offset(d, d), w)
                    drawLine(c.field, m + Offset(d, -d), m + Offset(-d, d), w)
                }
            }
        }
    }
}

@Composable
private fun Badge(card: RegistryCard) {
    val c = LocalPocketColors.current
    val badge = card.badge ?: return
    Box(Modifier.clip(RoundedCornerShape(9.dp)).background(if (card.update) c.accent else c.pill).padding(horizontal = 8.dp, vertical = 2.dp)) {
        Text(badge, color = if (card.update) c.onAccent else c.rowText, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}

/**
 * Prefs › Plugins › Browse plugins: the store's list, as on the Full interface: search, the sort, a
 * card for each plugin this app runs (tapped: its page), and Install from URL at the foot.
 */
@Composable
fun PluginBrowseSheet(vm: PocketViewModel) {
    val c = LocalPocketColors.current
    val browse = vm.pluginBrowse
    LaunchedEffect(Unit) { browse.open() }
    PocketSheet(Detent.Full, {}, { vm.pluginBrowseOpen = false }, detents = listOf(Detent.Full)) {
        SheetHeader(tr("Browse plugins")) {
            Text(
                if (browse.reading) tr("Reading…") else tr("Refresh"),
                Modifier.clickable { browse.refresh() }.padding(8.dp),
                color = c.accent, fontSize = 17.sp, maxLines = 1,
            )
        }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            RowGroup { FieldRow(browse.query, tr("Search plugins"), browse::search) }
            val names = registrySortNames()
            RowGroup {
                RegistrySort.entries.forEachIndexed { i, by ->
                    GroupRow(names.getOrElse(i) { by.name }, onClick = { browse.sortBy(by) }) {
                        if (by == browse.sort) Text("✓", color = c.accent, fontSize = 17.sp)
                    }
                }
            }
            SectionHeader(tr("Show"))
            RowGroup {
                registryShowNames().zip(RegistryShow.entries).forEach { (name, which) ->
                    GroupRow(name, onClick = { browse.show(which) }) {
                        if (which == browse.show) Text("✓", color = c.accent, fontSize = 17.sp)
                    }
                }
            }
            val list = browse.list
            list?.note?.let { Text(it, Modifier.padding(horizontal = PocketSize.RowInset + 4.dp).padding(bottom = 8.dp), color = c.secondaryText, fontSize = 13.sp) }
            if (list != null && list.cards.isNotEmpty()) Text(list.summary, Modifier.padding(horizontal = PocketSize.RowInset + 4.dp).padding(bottom = 8.dp), color = c.secondaryText, fontSize = 13.sp)
            if (list != null && list.cards.isEmpty()) {
                Text(if (browse.reading) tr("Reading the plugin list…") else list.empty, Modifier.padding(horizontal = PocketSize.RowInset + 4.dp).padding(bottom = 12.dp), color = c.secondaryText, fontSize = 15.sp)
            }
            for (card in list?.cards.orEmpty()) {
                RowGroup {
                    Column(Modifier.fillMaxWidth().clickable { browse.openPage(card.id) }.padding(horizontal = 16.dp, vertical = 10.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(card.name, Modifier.weight(1f), color = c.rowText, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                            Badge(card)
                        }
                        Row {
                            Column(Modifier.weight(1f)) {
                                for (line in storeCardLines(card)) Text(line, color = c.secondaryText, fontSize = 13.sp, maxLines = 1, modifier = Modifier.padding(top = 2.dp))
                            }
                            card.picture?.takeIf { browse.pictures.at(it, StorePictureSize.CARD) != StorePicture.Missing }
                                ?.let { StoreCardPicture(it, browse.pictures, c.field, Modifier.padding(start = 12.dp, top = 6.dp)) }
                        }
                        Text(card.description, color = c.secondaryText, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp))
                    }
                }
            }
            RowGroup {
                FieldRow(browse.urlText, tr("owner/name or https://…"), { browse.urlText = it }, url = true)
                GroupRow(if (browse.fetching) tr("Downloading…") else tr("Install from URL"), enabled = !browse.fetching && browse.urlText.isNotBlank(), onClick = { browse.installUrl() })
            }
        }
    }
}

/**
 * A plugin's page over Browse: who made it, its downloads, where it lives and its versions; Install,
 * Update, its switch and Remove; what it can do while it's installed (the import screen says it
 * before); its release's notes and its README with its pictures (tapped: over the window).
 */
@Composable
fun PluginPageSheet(vm: PocketViewModel) {
    val c = LocalPocketColors.current
    val browse = vm.pluginBrowse
    val page = browse.page ?: return
    val card = page.card
    val context = androidx.compose.ui.platform.LocalContext.current
    PocketSheet(Detent.Full, {}, { browse.closePage() }, detents = listOf(Detent.Full)) {
        SheetHeader(card.name)
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            RowGroup {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(card.author, Modifier.weight(1f), color = c.rowText, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                        Badge(card)
                    }
                    // the By, Repository and Last update lines open its author's page, its home and its releases, when known
                    val said = { words: String? -> words?.let { RegistryLine("", it) } }
                    for ((line, url) in listOf(said(card.downloadsText) to null, page.versionLine to null, said(card.authorLine) to page.authorUrl, page.repoLine to page.repoUrl, page.updatedLine to page.updatedUrl)) {
                        if (line == null) continue
                        val tap = if (url != null) Modifier.clickable { openWebPage(context, url) } else Modifier
                        Text(pageLine(line, c.secondaryText, if (url != null) c.accent else null), fontSize = 13.sp, modifier = Modifier.padding(top = 3.dp).then(tap))
                    }
                    Text(card.description, color = c.secondaryText, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
                    page.restrictedNote?.let { Text(it, color = c.rowText, fontSize = 13.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(top = 6.dp)) }
                    page.note?.let { Text(it, color = c.secondaryText, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp)) }
                }
            }
            val on = page.on
            RowGroup {
                if (on == null) {
                    GroupRow(if (browse.fetching) tr("Downloading…") else tr("Install"), enabled = !browse.fetching, onClick = { browse.install(card.id) })
                } else {
                    if (card.update) GroupRow(if (browse.fetching) tr("Downloading…") else tr("Update"), enabled = !browse.fetching, onClick = { browse.install(card.id) })
                    GroupRow(tr("On")) { PocketSwitch(on) { to -> vm.setStorePluginOn(card.id, to) } }
                    GroupRow(tr("Remove"), onClick = { vm.askRemoveStorePlugin(card.id) })
                }
                // the address Install from URL takes, to pass on
                page.repoUrl?.let { url ->
                    var copied by remember(card.id) { mutableStateOf(false) }
                    GroupRow(if (copied) tr("Link copied") else tr("Copy link"), onClick = {
                        val board = context.getSystemService(android.content.ClipboardManager::class.java)
                        copied = runCatching { board?.setPrimaryClip(android.content.ClipData.newPlainText(card.name, url)) }.isSuccess
                    })
                }
                page.fundingUrl?.let { url -> GroupRow(tr("Support the author"), onClick = { openWebPage(context, url) }) }
            }
            page.canDo?.let {
                SectionHeader(tr("What it can do"))
                RowGroup { Text(it, Modifier.padding(horizontal = 16.dp, vertical = 10.dp), color = c.secondaryText, fontSize = 13.sp) }
            }
            if (page.notes.isNotEmpty()) {
                SectionHeader(tr("What's new"))
                RowGroup { ReadmeView(page.notes, c.rowText, c.title, c.secondaryText, c.field, Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) }
            }
            page.noReadme?.let { Text(it, Modifier.padding(horizontal = PocketSize.RowInset + 4.dp).padding(bottom = 12.dp), color = c.secondaryText, fontSize = 13.sp) }
            if (page.readme.isNotEmpty()) {
                ReadmeView(page.readme, c.rowText, c.title, c.secondaryText, c.field, Modifier.padding(horizontal = PocketSize.RowInset + 4.dp).padding(bottom = 16.dp), browse.pictures)
            }
        }
    }
    StorePictureOver(browse.pictures)
}
