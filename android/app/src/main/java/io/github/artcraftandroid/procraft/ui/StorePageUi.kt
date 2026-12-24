package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.ViewConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.core.RegistryLine
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.tr

/**
 * The colours a plugin's page is drawn in: [ink] for its facts, [title] for its name, description and README,
 * [faint] for the line across, quotes' bars and captions, [accent] for links and the filled button (its words
 * [onAccent]), [fill] for the other buttons, [disabled] for words of one that does nothing now, [code] behind code,
 * [flair] for "Installed" beside a name, on a tint of [faint].
 */
class StorePageInks(
    val ink: Color,
    val title: Color,
    val faint: Color,
    val accent: Color,
    val onAccent: Color,
    val fill: Color,
    val disabled: Color,
    val code: Color,
    val flair: Color = title,
)

/** The buttons a plugin's page can have. */
enum class StorePageButton { INSTALL, UPDATE, REMOVE, COPY_LINK }

/** The buttons [page] has, in their order. Whether it is on is its card's on the Plugins page. */
fun storePageButtons(page: RegistryPage): List<StorePageButton> = buildList {
    when {
        page.card.installed == null -> add(StorePageButton.INSTALL)
        page.card.update -> add(StorePageButton.UPDATE)
    }
    if (page.card.installed != null) add(StorePageButton.REMOVE)
    if (page.repoUrl != null) add(StorePageButton.COPY_LINK)
}

/** The lines of [page] under its name and downloads, in their order, each with the page it opens, if it opens one. */
fun storePageLines(page: RegistryPage): List<Pair<RegistryLine, String?>> = listOfNotNull(
    page.versionLine?.let { it to null },
    page.authorLine to page.authorUrl,
    page.repoLine?.let { it to page.repoUrl },
    page.updatedLine?.let { it to null },
)

private val RemoveRed = Color(0xFFFF453A)

/**
 * A plugin's page, in both interfaces: its name (and Installed), downloads, version, who made it, its repository and
 * when it was last updated (each line that opens a page tapped anywhere), what it does, its buttons on lines as they
 * fit, what's new while an update is waiting, then a line across and its README, if it has one. While [busy] a
 * download is under way.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StorePage(page: RegistryPage, busy: Boolean, pictures: StorePictures, inks: StorePageInks, onInstall: () -> Unit, onRemove: () -> Unit, modifier: Modifier = Modifier) {
    val card = page.card
    val context = LocalContext.current
    // what comes to it once it is up (installed, its README read) fades in
    val up = remember(card.id) { booleanArrayOf(false) }
    SideEffect { up[0] = true }
    Column(modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(bottom = 14.dp)) {
            Text(card.name, color = inks.title, fontSize = 24.sp, lineHeight = 29.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f, fill = false))
            if (card.installed != null) Box(Modifier.comesIn(up[0])) { InstalledFlair(inks.faint, inks.flair) }
        }
        card.downloadsCount?.let {
            Row(verticalAlignment = Alignment.CenterVertically) {
                DownloadMark(inks.ink)
                Text(it, color = inks.ink, fontSize = 15.sp, modifier = Modifier.padding(start = 4.dp))
            }
        }
        // (each line its own height to a finger: one that opens nothing isn't the next one's to take)
        val touch = LocalViewConfiguration.current
        val exact = remember(touch) { object : ViewConfiguration by touch { override val minimumTouchTargetSize = DpSize.Zero } }
        CompositionLocalProvider(LocalViewConfiguration provides exact) {
            for ((line, url) in storePageLines(page)) {
                val press = rememberPress()
                val tap = if (url != null) Modifier.tappedBy(press) { openWebPage(context, url) } else Modifier
                Text(pageLine(line, inks.ink, if (url != null) lerp(inks.accent, inks.title, press.lit) else null), fontSize = 14.sp, lineHeight = 19.sp, modifier = Modifier.fillMaxWidth().then(tap))
            }
        }
        Text(card.description, color = inks.title, fontSize = 16.sp, lineHeight = 22.sp, modifier = Modifier.padding(top = 8.dp))
        page.restrictedNote?.let { Text(it, color = inks.ink, fontSize = 14.sp, fontWeight = FontWeight.Medium, modifier = Modifier.padding(top = 8.dp)) }
        page.note?.let { Text(it, color = inks.ink, fontSize = 14.sp, modifier = Modifier.padding(top = 8.dp)) }
        var copied by remember(card.id) { mutableStateOf(false) }
        FlowRow(Modifier.padding(top = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (button in storePageButtons(page)) key(card.id, button) {
                val comes = Modifier.comesIn(up[0])
                when (button) {
                    StorePageButton.INSTALL, StorePageButton.UPDATE -> {
                        val label = if (busy) tr("Downloading…") else if (button == StorePageButton.INSTALL) tr("Install") else tr("Update")
                        PageButton(label, inks, if (busy) inks.disabled else inks.onAccent, if (busy) inks.fill else inks.accent, comes, enabled = !busy, onClick = onInstall)
                    }
                    StorePageButton.REMOVE -> PageButton(tr("Remove"), inks, RemoveRed, inks.fill, comes, onClick = onRemove)
                    // the address Install from URL takes, to pass on
                    StorePageButton.COPY_LINK -> PageButton(if (copied) tr("Link copied") else tr("Copy link"), inks, inks.title, inks.fill, comes) {
                        val board = context.getSystemService(android.content.ClipboardManager::class.java)
                        copied = runCatching { board?.setPrimaryClip(android.content.ClipData.newPlainText(card.name, page.repoUrl)) }.isSuccess
                    }
                }
            }
        }
        if (page.notes.isNotEmpty()) key(card.id, "notes") {
            Column(Modifier.comesIn(up[0])) {
                Text(tr("What's new"), color = inks.title, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 28.dp, bottom = 8.dp))
                ReadmeView(page.notes, inks.title, inks.faint, inks.accent, inks.code)
            }
        }
        if (page.readme.isNotEmpty()) key(card.id, "readme") {
            Column(Modifier.comesIn(up[0])) {
                Box(Modifier.fillMaxWidth().padding(top = 28.dp, bottom = 20.dp).height(1.dp).background(inks.faint.copy(alpha = 0.3f)))
                ReadmeView(page.readme, inks.title, inks.faint, inks.accent, inks.code, pictures = pictures)
            }
        }
    }
}

/**
 * A button of a plugin's page: [label] in [ink] on [fill], changing to others as what it does changes. Held, a grey one
 * is blue with white words and a blue one lighter.
 */
@Composable
private fun PageButton(label: String, inks: StorePageInks, ink: Color, fill: Color, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val press = rememberPress()
    val on by animateColorAsState(fill, Motion.contentIn(), label = "fill")
    val said by animateColorAsState(ink, Motion.contentIn(), label = "ink")
    val held = if (fill == inks.accent) lerp(inks.accent, inks.onAccent, 0.25f) else inks.accent
    Box(
        modifier.heightIn(min = 36.dp).clip(RoundedCornerShape(8.dp)).background(lerp(on, held, press.lit)).tappedBy(press, enabled, onClick).padding(horizontal = 14.dp),
        contentAlignment = Alignment.Center,
    ) {
        ChangingWords(label, grows = true) { Text(it, color = lerp(said, inks.onAccent, press.lit), fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1) }
    }
}

/** A small download mark (an arrow into a tray), our own, in [ink]. */
@Composable
internal fun DownloadMark(ink: Color) {
    Canvas(Modifier.size(13.dp)) {
        val w = 1.4.dp.toPx()
        val (x, top, tip) = Triple(size.width / 2f, size.height * 0.08f, size.height * 0.66f)
        drawLine(ink, Offset(x, top), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(x - size.width * 0.26f, tip - size.height * 0.26f), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(x + size.width * 0.26f, tip - size.height * 0.26f), Offset(x, tip), w, cap = StrokeCap.Round)
        drawLine(ink, Offset(size.width * 0.1f, size.height * 0.92f), Offset(size.width * 0.9f, size.height * 0.92f), w, cap = StrokeCap.Round)
    }
}

/** What "Installed" stands on: a tint of [faint]. */
internal fun flairGround(faint: Color) = faint.copy(alpha = faint.alpha * 0.22f)

/** "Installed" beside a plugin's name, in [ink] on a tint of [faint]. */
@Composable
internal fun InstalledFlair(faint: Color, ink: Color) {
    Box(Modifier.padding(start = 6.dp).clip(RoundedCornerShape(6.dp)).background(flairGround(faint)).padding(horizontal = 6.dp, vertical = 1.dp)) {
        Text(tr("Installed"), color = ink, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}
