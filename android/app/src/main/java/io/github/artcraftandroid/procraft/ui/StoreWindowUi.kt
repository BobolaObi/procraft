package io.github.artcraftandroid.procraft.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollableDefaults
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.PluginBrowse
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistryShow
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.StoreWindowPlace
import io.github.artcraftandroid.procraft.core.registryShowNames
import io.github.artcraftandroid.procraft.core.registrySortNames
import io.github.artcraftandroid.procraft.core.registrySorts
import io.github.artcraftandroid.procraft.core.storeListRow
import io.github.artcraftandroid.procraft.core.storeWindow
import io.github.artcraftandroid.procraft.tr

/**
 * How an interface draws Browse plugins' window: its panels' colours ([fill] behind everything, [group] a card,
 * [title] titles and names, [row] other words, [faint] the small ones, [line] between rows and panes, [field] and
 * [hint] the search's, [menu] a menu's, [page] a plugin's page's), the rounding of its panels ([corner]) and of a card,
 * and how the app is dimmed behind it.
 */
class StoreWindowLook(
    val fill: Color,
    val group: Color,
    val title: Color,
    val row: Color,
    val faint: Color,
    val accent: Color,
    val onAccent: Color,
    val disabled: Color,
    val line: Color,
    val field: Color,
    val hint: Color,
    val menu: Color,
    val dim: Color,
    val page: StorePageInks,
    val corner: Dp,
    val cardCorner: Dp,
)

/** What the core answers the window with, so that it is drawn in tests, which run without it. */
class StoreWindowCore(
    val place: (Float, Float, Boolean) -> StoreWindowPlace = ::storeWindow,
    val row: (UInt, UInt?, UInt) -> UInt = ::storeListRow,
    val sorts: () -> List<Pair<RegistrySort, String>> = { registrySorts().zip(registrySortNames()) },
    val shows: () -> List<String> = ::registryShowNames,
)

/** How an interface scrolls and turns its pages: a list's [fling], [scroll] on a page, and one [turn]ed to (forward) or back from. */
class StoreWindowMoves(
    val fling: @Composable () -> FlingBehavior = { ScrollableDefaults.flingBehavior() },
    val scroll: @Composable Modifier.(ScrollState) -> Modifier = { verticalScroll(it) },
    val turn: (Boolean) -> ContentTransform,
)

/**
 * Browse plugins over the app, in both interfaces: a window with the list's cards in as many columns as fit, and once a
 * card is tapped the list in one column beside the plugin's page; the whole screen, one at a time, where the app is
 * narrow (the core lays it out: `store_window`). The app behind is dimmed by [shown] (0..1) and takes no touch; a tap
 * beside the window, the cross and Back close it, Back from a plugin's page first. [look] is how the window comes and
 * goes, [bars] what the screen's own bars take where it is the whole screen, [backs] false while something over it takes Back, [foot] the list's end (Install
 * from URL), [over] what is said over it.
 */
@Composable
fun StoreWindow(
    browse: PluginBrowse,
    colours: StoreWindowLook,
    moves: StoreWindowMoves,
    onRemove: (String) -> Unit,
    look: Modifier = Modifier,
    shown: Float = 1f,
    bars: PaddingValues = PaddingValues(),
    backs: Boolean = true,
    core: StoreWindowCore = remember { StoreWindowCore() },
    foot: @Composable () -> Unit = { StoreUrlRow(browse, colours) },
    over: @Composable BoxScope.() -> Unit = {},
) {
    LaunchedEffect(Unit) { browse.open() }
    DisposableEffect(browse) { onDispose { browse.windowGone() } }
    BackHandler(browse.windowOpen && backs) { browse.back() }
    val list = rememberLazyListState()
    val kept = remember { ListKept() }
    var menu by remember { mutableStateOf<StoreMenu?>(null) }
    var box by remember { mutableStateOf<LayoutCoordinates?>(null) }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(colours.dim.copy(alpha = colours.dim.alpha * shown.coerceIn(0f, 1f))).testTag("store-dim")
            // nothing under it is touched while it is up, and a tap beside the window closes it
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown().consume()
                    if (waitForUpOrCancellation() != null) browse.closeWindow()
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        val page = browse.page
        val at = remember(maxWidth, maxHeight, page != null) { core.place(maxWidth.value, maxHeight.value, page != null) }
        val columns = at.columns.toInt()
        KeepListPlace(list, kept, browse, at, core)
        val onePane = remember(maxWidth, maxHeight) { core.place(maxWidth.value, maxHeight.value, true).listWidth <= 0f }
        val listPane = @Composable { m: Modifier, beside: Boolean ->
            StoreListPane(browse, colours, moves, core, at.oneRow && !beside, at.headStays, columns, list, m, !beside, foot) { menu = it }
        }
        Box(
            look.size(at.width.dp, at.height.dp).testTag("store-window")
                .clip(RoundedCornerShape(if (at.fullScreen) 0.dp else colours.corner)).background(colours.fill)
                // a tap on the window itself is not one beside it
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }
                .then(if (at.fullScreen) Modifier.padding(bars) else Modifier)
                .onGloballyPositioned { box = it },
        ) {
            if (onePane) {
                // the page kept as it slides away
                val last = remember { arrayOfNulls<RegistryPage>(1) }
                if (page != null) last[0] = page
                AnimatedContent(page != null, transitionSpec = { moves.turn(targetState) }) { open ->
                    val drawn = if (open) page ?: last[0] else null
                    if (drawn != null) StorePagePane(browse, drawn, at, colours, moves, onRemove, Modifier.fillMaxSize(), tr("Browse plugins")) else listPane(Modifier.fillMaxSize(), false)
                }
            } else {
                Row(Modifier.fillMaxSize()) {
                    listPane(if (page == null) Modifier.weight(1f) else Modifier.width(at.listWidth.dp), page != null)
                    if (page != null) {
                        Box(Modifier.width(1.dp).fillMaxHeight().background(colours.line))
                        StorePagePane(browse, page, at, colours, moves, onRemove, Modifier.weight(1f), null)
                    }
                }
            }
            menu?.let { open -> StoreMenuOver(open, box, colours) { menu = null } }
        }
        over()
    }
    StorePictureOver(browse.pictures)
}

/** Where the list was as a page opened beside it: how many cards went across, the row at its top and how far down it ([before]), and the row [put] there since. */
private class ListKept {
    var columns = 0
    var before: Triple<Int, Int, Int>? = null
    var put = -1
}

/**
 * Keeps the list where it was as its columns change (a page opening beside it, the window turned), the chosen card in
 * sight; back from a page, to where it was before it unless it was scrolled meanwhile. Other words searched for, another
 * order or others shown: from the top.
 */
@Composable
private fun KeepListPlace(list: LazyListState, kept: ListKept, browse: PluginBrowse, at: StoreWindowPlace, core: StoreWindowCore) {
    val asked = "${browse.sort} ${browse.show} ${browse.query}"
    var was by rememberSaveable { mutableStateOf(asked) }
    LaunchedEffect(asked) {
        if (was != asked) {
            was = asked
            list.scrollToItem(0)
        }
    }
    // (with a page alone the list isn't there: it is as it was)
    if (at.listWidth <= 0f) return
    val columns = at.columns.toInt()
    val chosen = browse.page?.let { page -> browse.list?.cards?.indexOfFirst { it.id == page.card.id }?.takeIf { it >= 0 } }
    SideEffect {
        val across = kept.columns
        kept.columns = columns
        if (across == 0 || across == columns) return@SideEffect
        val (row, down) = list.firstVisibleItemIndex to list.firstVisibleItemScrollOffset
        val back = kept.before?.takeIf { chosen == null && it.first == columns && row == kept.put }
        val to = back?.second ?: core.row((row * across).toUInt(), chosen?.toUInt(), columns.toUInt()).toInt()
        kept.before = if (chosen != null) Triple(across, row, down) else null
        kept.put = to
        list.requestScrollToItem(to, back?.third ?: 0)
    }
}

/** The choices of a control, up over the window: under [from], [names] with the one [at] ticked. */
private class StoreMenu(val from: LayoutCoordinates, val names: List<String>, val at: Int, val onChoose: (Int) -> Unit)

/** [menu] in the window's own layer ([box] the window as it is laid out): a tap off it, or Back, only closes it. */
@Composable
private fun StoreMenuOver(menu: StoreMenu, box: LayoutCoordinates?, colours: StoreWindowLook, onDismiss: () -> Unit) {
    BackHandler(onBack = onDismiss)
    val gone by rememberUpdatedState(onDismiss)
    BoxWithConstraints(
        Modifier.fillMaxSize().pointerInput(Unit) {
            awaitEachGesture {
                awaitFirstDown().consume()
                if (waitForUpOrCancellation() != null) gone()
            }
        },
    ) {
        val from = if (box != null && box.isAttached && menu.from.isAttached) box.localBoundingBoxOf(menu.from) else Rect.Zero
        val width = 254.dp
        val (right, under) = with(LocalDensity.current) { from.right.toDp() to from.bottom.toDp() }
        val shape = RoundedCornerShape(26.dp)
        Column(
            Modifier.offset((right - width).coerceIn(0.dp, (maxWidth - width).coerceAtLeast(0.dp)), (under + 4.dp).coerceIn(0.dp, (maxHeight - 40.dp * menu.names.size - 16.dp).coerceAtLeast(0.dp)))
                .width(width).clip(shape).background(colours.menu).pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }.padding(vertical = 8.dp),
        ) {
            menu.names.forEachIndexed { i, name ->
                Row(
                    Modifier.fillMaxWidth().height(40.dp).clickable {
                        onDismiss()
                        menu.onChoose(i)
                    }.padding(start = 20.dp, end = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(name, color = colours.title, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                    if (i == menu.at) Icon(PcIcons.DoneTick, contentDescription = null, tint = colours.accent, modifier = Modifier.size(24.dp))
                }
            }
        }
    }
}

/** A pane's head as a panel's page has it: back ([onBack]) if there is a way back, the [title], and what stands at its right. */
@Composable
private fun StoreHead(title: String?, colours: StoreWindowLook, onBack: (() -> Unit)?, end: @Composable () -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(top = 12.dp, end = 8.dp).height(44.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) {
            Box(Modifier.padding(start = 8.dp).size(44.dp).clickable(onClick = onBack), contentAlignment = Alignment.Center) {
                Icon(PcIcons.ChevronLeft, contentDescription = tr("Back"), tint = colours.title, modifier = Modifier.size(22.dp))
            }
        } else {
            Spacer(Modifier.width(20.dp))
        }
        Text(title.orEmpty(), color = colours.title, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        end()
    }
}

/** The cross that closes the window. */
@Composable
private fun StoreClose(browse: PluginBrowse, colours: StoreWindowLook) {
    Box(Modifier.size(44.dp).clickable(onClick = browse::closeWindow), contentAlignment = Alignment.Center) {
        Icon(PcIcons.Cross, contentDescription = tr("Close"), tint = colours.title, modifier = Modifier.size(22.dp))
    }
}

/** The list: its head, the search, the order and which show, how many show, then the cards [columns] across and [foot]. */
@Composable
private fun StoreListPane(
    browse: PluginBrowse,
    colours: StoreWindowLook,
    moves: StoreWindowMoves,
    core: StoreWindowCore,
    oneRow: Boolean,
    headStays: Boolean,
    columns: Int,
    state: LazyListState,
    modifier: Modifier,
    closes: Boolean,
    foot: @Composable () -> Unit,
    onMenu: (StoreMenu) -> Unit,
) {
    Column(modifier.fillMaxHeight()) {
        StoreHead(tr("Browse plugins"), colours, null) {
            Box(Modifier.height(44.dp).clickable { browse.refresh() }.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                Text(if (browse.reading) tr("Reading…") else tr("Refresh"), color = colours.accent, fontSize = 17.sp, maxLines = 1)
            }
            if (closes) StoreClose(browse, colours)
        }
        if (headStays) Column(Modifier.padding(horizontal = 12.dp)) { StoreControls(browse, colours, core, oneRow, onMenu) }
        val rows = remember(browse.list?.cards, columns) { browse.list?.cards.orEmpty().chunked(columns) }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth().imePadding().testTag("store-list"),
            state,
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 13.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            flingBehavior = moves.fling(),
        ) {
            items(rows.size) { i ->
                Column {
                    if (i == 0 && !headStays) StoreControls(browse, colours, core, oneRow, onMenu)
                    // (each as tall as the tallest beside it)
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        for (card in rows[i]) StoreCard(card, colours, browse.page?.card?.id == card.id, Modifier.weight(1f).fillMaxHeight()) { browse.openPage(card.id) }
                        repeat(columns - rows[i].size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            item(key = "foot") {
                Column {
                    if (rows.isEmpty() && !headStays) StoreControls(browse, colours, core, oneRow, onMenu)
                    foot()
                }
            }
        }
    }
}

/** What is over the cards: the search with the order and which show beside it or under it, then how many show, or why none do. */
@Composable
private fun ColumnScope.StoreControls(browse: PluginBrowse, colours: StoreWindowLook, core: StoreWindowCore, oneRow: Boolean, onMenu: (StoreMenu) -> Unit) {
    val sort: @Composable (Modifier) -> Unit = { m ->
        val sorts = core.sorts()
        StoreChoice(tr("Sort by"), sorts.map { it.second }, sorts.indexOfFirst { it.first == browse.sort }.coerceAtLeast(0), colours, m, onMenu) { browse.sortBy(sorts[it].first) }
    }
    val show: @Composable (Modifier) -> Unit = { m ->
        StoreChoice(tr("Show"), core.shows(), browse.show.ordinal, colours, m, onMenu) { browse.show(RegistryShow.entries[it]) }
    }
    val card = Modifier.clip(RoundedCornerShape(colours.cardCorner)).background(colours.group)
    if (oneRow) {
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            StoreSearch(browse.query, colours, Modifier.weight(1f), onQuery = browse::search)
            sort(card.width(264.dp))
            show(card.width(212.dp))
        }
    } else {
        StoreSearch(browse.query, colours, Modifier.padding(top = 8.dp, bottom = 12.dp).fillMaxWidth(), onQuery = browse::search)
        Column(card.fillMaxWidth()) {
            sort(Modifier.fillMaxWidth())
            Box(Modifier.fillMaxWidth().height(1.dp).background(colours.line))
            show(Modifier.fillMaxWidth())
        }
    }
    val list = browse.list
    list?.note?.let { Text(it, color = colours.row, fontSize = 14.sp, modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 12.dp)) }
    if (list != null && list.cards.isNotEmpty()) Text(list.summary, color = colours.faint, fontSize = 13.sp, modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 12.dp))
    if (list != null && list.cards.isEmpty()) {
        Text(if (browse.reading) tr("Reading the plugin list…") else list.empty, color = colours.row, fontSize = 15.sp, modifier = Modifier.padding(16.dp))
    }
    Spacer(Modifier.height(8.dp))
}

/** A control's row: [label] and the one of [names] chosen, [at]; tapped, its choices come up under it. */
@Composable
private fun StoreChoice(label: String, names: List<String>, at: Int, colours: StoreWindowLook, modifier: Modifier, onMenu: (StoreMenu) -> Unit, onChoose: (Int) -> Unit) {
    var here by remember { mutableStateOf<LayoutCoordinates?>(null) }
    Row(
        modifier.onGloballyPositioned { here = it }.clickable { here?.let { onMenu(StoreMenu(it, names, at, onChoose)) } }.height(44.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = colours.row, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Text(names.getOrElse(at) { "" }, color = colours.faint, fontSize = 15.sp, maxLines = 1, modifier = Modifier.padding(start = 8.dp))
    }
}

/** A search field: a magnifier, the words typed, what it says while empty ([hint]), and a mark that clears it once there are words. */
@Composable
internal fun StoreSearch(query: String, colours: StoreWindowLook, modifier: Modifier = Modifier, hint: String = tr("Search plugins"), onQuery: (String) -> Unit) {
    val focus = LocalFocusManager.current
    Row(modifier.height(40.dp).clip(RoundedCornerShape(10.dp)).background(colours.field), verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(41.dp, 40.dp)) {
            val c = Offset(size.width * 0.47f, size.height * 0.46f)
            val r = 7.dp.toPx()
            drawCircle(colours.hint, r, c, style = Stroke(2.dp.toPx()))
            val d = r * 0.7071f
            drawLine(colours.hint, c + Offset(d, d), c + Offset(d + 5.dp.toPx(), d + 5.dp.toPx()), 2.4.dp.toPx(), cap = StrokeCap.Round)
        }
        Box(Modifier.weight(1f).padding(end = 10.dp), contentAlignment = Alignment.CenterStart) {
            if (query.isEmpty()) Text(hint, color = colours.hint, fontSize = 17.sp, maxLines = 1)
            BasicTextField(
                query,
                onValueChange = onQuery,
                singleLine = true,
                textStyle = TextStyle(color = colours.title, fontSize = 17.sp),
                cursorBrush = SolidColor(colours.accent),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
                modifier = Modifier.fillMaxWidth().testTag("store-search"),
            )
        }
        if (query.isNotEmpty()) {
            Box(Modifier.size(40.dp).clickable { onQuery("") }, contentAlignment = Alignment.Center) { ClearMark(colours.hint, colours.fill) }
        }
    }
}

/** Clears a field: a round mark with a cross cut out of it, our own. */
@Composable
private fun ClearMark(mark: Color, cut: Color) {
    Canvas(Modifier.size(17.dp)) {
        drawCircle(mark)
        val d = size.width * 0.2f
        val c = Offset(size.width / 2f, size.height / 2f)
        drawLine(cut, c + Offset(-d, -d), c + Offset(d, d), 1.6.dp.toPx(), cap = StrokeCap.Round)
        drawLine(cut, c + Offset(d, -d), c + Offset(-d, d), 1.6.dp.toPx(), cap = StrokeCap.Round)
    }
}

/** A plugin's card: its name (and Installed, or Update), by whom, its downloads, when it was updated and what it does; the [chosen] one in the accent colour. */
@Composable
internal fun StoreCard(card: RegistryCard, colours: StoreWindowLook, chosen: Boolean, modifier: Modifier = Modifier, onOpen: () -> Unit) {
    val name = if (chosen) colours.onAccent else colours.title
    val words = if (chosen) colours.onAccent else colours.row
    val faint = if (chosen) colours.onAccent.copy(alpha = 0.8f) else colours.faint
    Column(modifier.clip(RoundedCornerShape(colours.cardCorner)).background(if (chosen) colours.accent else colours.group).clickable(onClick = onOpen).padding(16.dp, 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Text(card.name, color = name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (card.installed != null) InstalledFlair(faint, if (chosen) colours.onAccent else colours.page.flair)
            }
            if (card.update) {
                Box(Modifier.padding(start = 6.dp).clip(RoundedCornerShape(9.dp)).background(if (chosen) colours.onAccent else colours.accent).padding(horizontal = 8.dp, vertical = 2.dp)) {
                    Text(tr("Update"), color = if (chosen) colours.accent else colours.onAccent, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                }
            }
        }
        Text(card.authorLine, color = faint, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
        card.downloadsCount?.let {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 4.dp)) {
                DownloadMark(faint)
                Text(it, color = faint, fontSize = 13.sp, maxLines = 1, modifier = Modifier.padding(start = 4.dp))
            }
        }
        card.updatedText?.let { Text(it, color = faint, fontSize = 13.sp, maxLines = 1, modifier = Modifier.padding(top = 2.dp)) }
        Text(card.description, color = words, fontSize = 14.sp, maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    }
}

/** Install from URL at the list's end, which asks for the address. */
@Composable
private fun StoreUrlRow(browse: PluginBrowse, colours: StoreWindowLook) {
    Box(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(colours.cardCorner)).background(colours.group).clickable(enabled = !browse.fetching) { browse.askUrl() }.height(44.dp).padding(horizontal = 16.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(if (browse.fetching) tr("Downloading…") else tr("Install from URL"), color = if (browse.fetching) colours.disabled else colours.accent, fontSize = 17.sp, maxLines = 1)
    }
}

/** A plugin's page ([StorePage]) in its pane, scrolling on its own, its words no wider than they read well. */
@Composable
private fun StorePagePane(
    browse: PluginBrowse,
    page: RegistryPage,
    at: StoreWindowPlace,
    colours: StoreWindowLook,
    moves: StoreWindowMoves,
    onRemove: (String) -> Unit,
    modifier: Modifier,
    title: String?,
) {
    Column(modifier.fillMaxHeight().testTag("store-page")) {
        StoreHead(title, colours, browse::closePage) { StoreClose(browse, colours) }
        // (another plugin's page starts at its top)
        val scroll = androidx.compose.runtime.key(page.card.id) { rememberScrollState() }
        Box(moves.scroll(Modifier.weight(1f).fillMaxWidth(), scroll), contentAlignment = Alignment.TopCenter) {
            StorePage(
                page, browse.fetching, browse.pictures, colours.page,
                onInstall = { browse.install(page.card.id) },
                onRemove = { onRemove(page.card.id) },
                modifier = Modifier.widthIn(max = at.readingWidth.dp).padding(start = 24.dp, end = 24.dp, top = 12.dp, bottom = 24.dp),
            )
        }
    }
}
