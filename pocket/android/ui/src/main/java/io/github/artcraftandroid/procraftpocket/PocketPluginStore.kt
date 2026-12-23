package io.github.artcraftandroid.procraftpocket

import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.ui.StorePageInks
import io.github.artcraftandroid.procraft.ui.StoreWindow
import io.github.artcraftandroid.procraft.ui.StoreWindowLook
import io.github.artcraftandroid.procraft.ui.StoreWindowMoves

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

/** Pocket's look for Browse plugins' window: its sheets' colours, their rounding and their groups'. */
internal fun pocketStoreLook(c: PocketColors): StoreWindowLook {
    return StoreWindowLook(
        fill = c.sheet,
        group = c.row,
        title = c.title,
        row = c.rowText,
        faint = c.secondaryText,
        accent = c.accent,
        onAccent = c.onAccent,
        disabled = c.secondaryText,
        line = c.track.copy(alpha = 0.35f),
        field = c.field,
        hint = c.secondaryText,
        menu = c.popup,
        dim = Color(0x99000000),
        page = StorePageInks(c.secondaryText, c.rowText, c.secondaryText, c.accent, c.onAccent, c.pill, c.secondaryText, c.field, flair = c.title),
        corner = PocketSize.SheetCorner,
        cardCorner = 12.dp,
    )
}

/** A page pushed in from the right, and back out that way. */
private val PocketMoves = StoreWindowMoves(
    turn = { forward ->
        val way = if (forward) 1 else -1
        slideInHorizontally(tween(STORE_TURN_MS)) { it * way } togetherWith slideOutHorizontally(tween(STORE_TURN_MS)) { -it * way }
    },
)
private const val STORE_TURN_MS = 300

/**
 * Actions › Plugins › Browse plugins: the store over the whole phone, its list or a plugin's page ([StoreWindow], which
 * both interfaces share), the address to install from typed at the list's end; Remove asked as on the plugin's card.
 */
@Composable
fun PocketStoreWindow(vm: PocketViewModel, over: @Composable BoxScope.() -> Unit) {
    val c = LocalPocketColors.current
    val browse = vm.pluginBrowse
    StoreWindow(
        browse, pocketStoreLook(LocalPocketColors.current), PocketMoves,
        onRemove = vm::askRemoveStorePlugin,
        bars = WindowInsets.statusBars.union(WindowInsets.displayCutout).union(WindowInsets.tappableElement).asPaddingValues(),
        // (a menu or a question over it goes first)
        backs = vm.menu == null && vm.alert == null,
        foot = {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(c.row)) {
                FieldRow(browse.urlText, tr("owner/name or https://…"), { browse.urlText = it }, url = true)
                GroupRow(if (browse.fetching) tr("Downloading…") else tr("Install from URL"), enabled = !browse.fetching && browse.urlText.isNotBlank(), onClick = { browse.installUrl() })
            }
        },
        over = over,
    )
}
