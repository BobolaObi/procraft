package io.github.artcraftandroid.procraft.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.OverscrollEffect
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberOverscrollEffect
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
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
import kotlin.math.roundToInt

/**
 * How an interface draws Browse plugins' window: its panels' colours ([fill] behind everything, [group] a card,
 * [title] titles and names, [row] other words, [faint] the small ones, [line] between rows and panes, [field] and
 * [hint] the search's, [page] a plugin's page's), the rounding of its panels ([corner]) and of a card,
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
    val dim: Color,
    val page: StorePageInks,
    val corner: Dp,
    val cardCorner: Dp,
) {
    /** A card on the window, solid: of two crossing on their way only the upper one's words show. */
    val card: Color = group.compositeOver(fill)
}

/** What the core answers the window with, so that it is drawn in tests, which run without it. */
class StoreWindowCore(
    val place: (Float, Float, Boolean) -> StoreWindowPlace = ::storeWindow,
    val row: (UInt, UInt?, UInt) -> UInt = ::storeListRow,
    val sorts: () -> List<Pair<RegistrySort, String>> = { registrySorts().zip(registrySortNames()) },
    val shows: () -> List<String> = ::registryShowNames,
)

/**
 * How an interface scrolls ([fling] and [edges] a list's, [scroll] a page's) and shows a control's choices ([menu]: its
 * own menu's card, given how it looks now, the names, the one ticked and what picks one). [backAtOnce]: where a page is
 * alone, going back from it it is gone at once as the list comes in, rather than going with it.
 */
class StoreWindowMoves(
    val fling: @Composable () -> FlingBehavior = { ScrollableDefaults.flingBehavior() },
    val edges: @Composable () -> OverscrollEffect? = { rememberOverscrollEffect() },
    val scroll: @Composable Modifier.(ScrollState) -> Modifier = { verticalScroll(it) },
    val backAtOnce: Boolean = false,
    val menu: @Composable (look: Modifier, names: List<String>, at: Int, onPick: (Int) -> Unit) -> Unit,
)

/**
 * Browse plugins over the app, in both interfaces: a window with the list's cards in as many columns as fit, and once a
 * card is tapped the list in one column beside the plugin's page; the whole screen, one at a time, where the app is
 * narrow (the core lays it out: `store_window`). The app behind is dimmed and takes no touch; a tap
 * beside the window, the cross and Back close it, Back from a plugin's page first. [up] is how far up the screen it has
 * come (0..1, see [PagePresence]), [bars] what the screen's own bars take where it is the whole screen, [backs] false
 * while something over it takes Back, [foot] the list's end (Install from URL), [over] what is said over it.
 */
@Composable
fun StoreWindow(
    browse: PluginBrowse,
    colours: StoreWindowLook,
    moves: StoreWindowMoves,
    onRemove: (String) -> Unit,
    up: () -> Float = { 1f },
    bars: PaddingValues = PaddingValues(),
    backs: Boolean = true,
    core: StoreWindowCore = remember { StoreWindowCore() },
    foot: @Composable () -> Unit = { StoreUrlRow(browse, colours) },
    over: @Composable BoxScope.() -> Unit = {},
) {
    LaunchedEffect(Unit) { browse.open() }
    DisposableEffect(browse) { onDispose { browse.windowGone() } }
    BackHandler(browse.windowOpen && backs) { browse.back() }
    val wide = rememberLazyListState()
    val beside = rememberLazyListState()
    val kept = remember { ListKept() }
    val open = browse.page != null
    val turn = remember { StoreTurn(open) }
    LaunchedEffect(open) {
        turn.go(open)
        if (!open) browse.pageGone()
    }
    // at rest only what shows is there; on the way, the page and the list both ways
    val rests = turn.rests(open)
    // (the page kept as it goes, and as it was while it comes: what is read of it meanwhile shows once it is there)
    val drawn = remember { arrayOfNulls<RegistryPage>(1) }
    browse.page?.let { if (rests || drawn[0]?.card?.id != it.card.id) drawn[0] = it }
    var menu by remember { mutableStateOf<StoreMenu?>(null) }
    val fresh = freshness(browse)
    CompositionLocalProvider(LocalIndication provides NoIndication) {
        BoxWithConstraints(
            Modifier.fillMaxSize().drawBehind { drawRect(colours.dim, alpha = up().coerceIn(0f, 1f)) }.testTag("store-dim")
                // nothing under it is touched while it is up, and a tap beside the window closes it
                .pointerInput(Unit) {
                    awaitEachGesture {
                        awaitFirstDown().consume()
                        if (waitForUpOrCancellation() != null) browse.closeWindow()
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            val whole = remember(maxWidth, maxHeight) { core.place(maxWidth.value, maxHeight.value, false) }
            val split = remember(maxWidth, maxHeight) { core.place(maxWidth.value, maxHeight.value, true) }
            val onePane = split.listWidth <= 0f
            KeepListPlace(wide, beside, kept, browse, whole.columns.toInt(), open, onePane, core)
            // from just below the screen to its place
            val below = with(LocalDensity.current) { ((maxHeight + whole.height.dp) / 2).toPx() }
            Box(
                Modifier.graphicsLayer { translationY = (1f - up()) * below }.size(whole.width.dp, whole.height.dp).testTag("store-window")
                    .clip(RoundedCornerShape(if (whole.fullScreen) 0.dp else colours.corner)).background(colours.fill)
                    // a tap on the window itself is not one beside it
                    .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } }
                    .then(if (whole.fullScreen) Modifier.padding(bars) else Modifier)
                    // (before what is in it says where it is)
                    .onPlaced { turn.box = it },
            ) {
                val moving = turn.takeUnless { onePane }
                if (!open || !rests) {
                    val pane = remember(browse, colours, moves, core, moving, fresh) { StorePane(browse, colours, moves, core, moving, false, fresh) }
                    Box(Modifier.goes(open).graphicsLayer { translationX = if (onePane) -turn.along.value * size.width else 0f }) {
                        StoreListPane(pane, whole.oneRow, whole.headStays, whole.columns.toInt(), wide, 0.dp, foot) { menu = it }
                    }
                }
                if (!onePane && (open || !rests)) {
                    val pane = remember(browse, colours, moves, core, moving, fresh) { StorePane(browse, colours, moves, core, moving, true, fresh) }
                    Box(Modifier.goes(!open)) {
                        // (as wide as the window, its cards kept clear of the page: on their way they come from anywhere in it)
                        StoreListPane(pane, false, split.headStays, split.columns.toInt(), beside, (split.width - split.listWidth).dp, foot) { menu = it }
                    }
                }
                val page = drawn[0]
                if (page != null && (open || (!rests && !(onePane && moves.backAtOnce)))) {
                    Row(
                        Modifier.fillMaxSize().zIndex(2f).padding(start = split.listWidth.dp).graphicsLayer { translationX = (1f - turn.along.value) * size.width }
                            .then(if (open) Modifier.keepsItsTouches() else Modifier.takingNoTouches()).background(colours.fill),
                    ) {
                        if (!onePane) Box(Modifier.width(1.dp).fillMaxHeight().background(colours.line))
                        // (the cross stays in the window's corner, but where the pages take each other's place)
                        val across = with(LocalDensity.current) { (split.width - split.listWidth).dp.toPx() }
                        StorePagePane(browse, page, split, colours, moves, onRemove, Modifier.weight(1f), if (onePane) tr("Browse plugins") else null) { if (onePane) 0f else (turn.along.value - 1f) * across }
                    }
                }
            }
            StoreMenuOver(menu, moves) { menu = null }
            StorePictureOver(browse.pictures)
            over()
        }
    }
}

/** One of the window's two lists: touched, or, on its way out ([going]), under the one that comes and not. */
private fun Modifier.goes(going: Boolean): Modifier =
    fillMaxSize().zIndex(if (going) 0f else 1f).then(if (going) Modifier.takingNoTouches() else Modifier)

/**
 * A plugin's page coming in from the right, and going: how far [along] it is (0: the list alone, 1: the page in its
 * place), and where in the window ([box]) what both lists show stands in each, by its key: in the list over all of it
 * ([wide]) and in the one [beside] the page. Each is laid out once, where it ends; on the way they are only drawn
 * elsewhere ([turns]). Turned back on the way, it goes back from where it is.
 */
private class StoreTurn(open: Boolean) {
    val along = Animatable(if (open) 1f else 0f)
    var box: LayoutCoordinates? = null
    val wide = HashMap<Any, Offset>()
    val beside = HashMap<Any, Offset>()

    // an end it stands at, or none on the way
    private val end by derivedStateOf { along.value.takeIf { it == 0f || it == 1f } }

    /** Whether it stands where it is to be. */
    fun rests(open: Boolean): Boolean = end == if (open) 1f else 0f

    suspend fun go(open: Boolean) {
        along.animateTo(if (open) 1f else 0f, Motion.pageTurn())
    }
}

/** How far [p] is from [a] to [b], 0..1. */
private fun part(p: Float, a: Float, b: Float): Float = ((p - a) / (b - a)).coerceIn(0f, 1f)

/**
 * What a list shows at [key] as the page comes and goes: what the other list shows too goes from its place there to its
 * own, the one giving way to the other as they go together; what only one shows fades where it is. It is also as opaque
 * as [StorePane.fresh] says, but for what is [steady] whatever the list shows (its head and controls).
 */
@Composable
private fun Modifier.turns(key: Any, pane: StorePane, steady: Boolean = false): Modifier {
    val fresh = if (steady) null else pane.fresh
    val turn = pane.turn ?: return if (fresh == null) this else graphicsLayer { alpha = fresh() }
    val here = if (pane.beside) turn.beside else turn.wide
    DisposableEffect(key, here) { onDispose { here.remove(key) } }
    return onGloballyPositioned { c -> turn.box?.takeIf { it.isAttached }?.let { here[key] = it.localPositionOf(c, Offset.Zero) } }.graphicsLayer {
        val p = turn.along.value
        val (a, b) = turn.wide[key] to turn.beside[key]
        val both = a != null && b != null
        alpha = (fresh?.invoke() ?: 1f) * if (pane.beside) (if (both) part(p, 0f, 0.35f) else part(p, 0.4f, 0.9f)) else 1f - (if (both) part(p, 0.15f, 0.5f) else part(p, 0f, 0.35f))
        if (a != null && b != null) {
            val left = if (pane.beside) (a - b) * (1f - p) else (b - a) * p
            translationX = left.x
            translationY = left.y
        }
    }
}

/** What a list is drawn with: [turn] none where the page takes its place, [beside] in one column at the page's side, [fresh] how opaque its cards are. */
private class StorePane(
    val browse: PluginBrowse,
    val colours: StoreWindowLook,
    val moves: StoreWindowMoves,
    val core: StoreWindowCore,
    val turn: StoreTurn?,
    val beside: Boolean,
    val fresh: () -> Float,
)

/** How opaque the cards (or the words in their place) are: once others are asked for, or the list comes in or empties, they fade in. */
@Composable
private fun freshness(browse: PluginBrowse): () -> Float {
    val cards = browse.list?.cards
    val state = if (cards == null) 0 else if (cards.isNotEmpty()) 1 else if (browse.reading) 2 else 3
    val shown = remember { booleanArrayOf(false) }
    val fade = remember(state, browse.sort, browse.show) { Animatable(if (shown[0]) 0f else 1f).also { shown[0] = true } }
    LaunchedEffect(fade) { fade.animateTo(1f, Motion.contentIn()) }
    return remember(fade) { { fade.value } }
}

/** The lists' places: how many cards go [across] the whole window's as it was last laid out, and since the other is [beside] a page, where it was [put]. */
private class ListKept {
    var across = 0
    var beside = false
    var put: Pair<Int, Int>? = null
}

private fun LazyListState.place(): Pair<Int, Int> = firstVisibleItemIndex to firstVisibleItemScrollOffset

/**
 * Keeps the list where it was as its columns change: the one [beside] a page shows the same cards as the [wide] one, the
 * chosen card in sight; back from the page that one is where it was, unless the other was scrolled meanwhile; so too as
 * the window is turned. Other words searched for, another order or others shown: from the top.
 */
@Composable
private fun KeepListPlace(
    wide: LazyListState, beside: LazyListState, kept: ListKept, browse: PluginBrowse, across: Int, open: Boolean, onePane: Boolean, core: StoreWindowCore,
) {
    val asked = "${browse.sort} ${browse.show} ${browse.query}"
    var was by rememberSaveable { mutableStateOf(asked) }
    LaunchedEffect(asked) {
        if (was != asked) {
            was = asked
            for (list in listOf(wide, beside)) list.requestScrollToItem(0)
            kept.put = 0 to 0
        }
    }
    val chosen = browse.page?.let { page -> browse.list?.cards?.indexOfFirst { it.id == page.card.id }?.takeIf { it >= 0 } }
    SideEffect {
        // (with a page alone the list isn't there: it is as it was)
        if (open && onePane) return@SideEffect
        val was = if (kept.across == 0) across else kept.across
        val first = wide.firstVisibleItemIndex * was
        if (open) {
            if (!kept.beside) {
                kept.beside = true
                kept.put = null
                beside.requestScrollToItem(core.row(first.toUInt(), chosen?.toUInt(), 1u).toInt())
            }
            kept.across = was
            return@SideEffect
        }
        val scrolled = kept.beside && kept.put != null && kept.put != beside.place()
        kept.beside = false
        kept.across = across
        if (scrolled || was != across) wide.requestScrollToItem(core.row(if (scrolled) beside.firstVisibleItemIndex.toUInt() else first.toUInt(), null, across.toUInt()).toInt())
    }
    // where it was put, as the list has it once laid out (its end may come first)
    LaunchedEffect(open && !onePane) {
        if (open && !onePane) {
            withFrameNanos {}
            kept.put = beside.place()
        }
    }
}

/** The choices of the control [label], up under [from]: [names] with the one [at] ticked. */
private class StoreMenu(val label: String, val from: LayoutCoordinates, val names: List<String>, val at: Int, val onChoose: (Int) -> Unit)

/**
 * [menu] under its control, over the window: the interface's own menu, growing from the control's value and going as its
 * menus do ([MenuGrowth]). The first touch off it, or Back, only closes it.
 */
@Composable
private fun StoreMenuOver(menu: StoreMenu?, moves: StoreWindowMoves, onDismiss: () -> Unit) {
    BackHandler(menu != null, onDismiss)
    // (kept as it goes)
    val last = remember { arrayOfNulls<StoreMenu>(1) }
    if (menu != null) last[0] = menu
    val shown = last[0] ?: return
    val gone by rememberUpdatedState(onDismiss)
    androidx.compose.runtime.key(shown.label) {
        MenuGrowth(menu != null) { alpha, scale ->
            if (menu != null) {
                Box(
                    Modifier.fillMaxSize().testTag("store-menu-off").pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false).consume()
                            gone()
                            do {
                                val event = awaitPointerEvent()
                                event.changes.forEach { it.consume() }
                            } while (event.changes.any { it.pressed })
                        }
                    },
                )
            }
            val look = Modifier.graphicsLayer {
                this.alpha = alpha
                scaleX = scale
                scaleY = scale
                transformOrigin = TransformOrigin(1f, 0f)
            }.testTag("store-menu").then(if (menu != null) Modifier.keepsItsTouches() else Modifier.takingNoTouches())
            Layout(
                {
                    moves.menu(look, shown.names, shown.at) {
                        gone()
                        shown.onChoose(it)
                    }
                },
                Modifier.fillMaxSize(),
            ) { menus, room ->
                val card = menus.first().measure(Constraints(maxWidth = room.maxWidth, maxHeight = room.maxHeight))
                layout(room.maxWidth, room.maxHeight) {
                    // its right end over the control's, in the window it is over
                    val from = coordinates?.takeIf { shown.from.isAttached }?.localBoundingBoxOf(shown.from, clipBounds = false) ?: Rect.Zero
                    val edge = 8.dp.roundToPx()
                    card.place(
                        (from.right.roundToInt() - card.width).coerceIn(0, (room.maxWidth - card.width).coerceAtLeast(0)),
                        (from.bottom.roundToInt() + 4.dp.roundToPx()).coerceIn(0, (room.maxHeight - card.height - edge).coerceAtLeast(0)),
                    )
                }
            }
        }
    }
}

/** A glyph that is a button of the window's head: blue while it is held, as the gallery's way back. */
@Composable
private fun StoreGlyph(glyph: ImageVector, says: String, colours: StoreWindowLook, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val press = rememberPress()
    Box(modifier.size(44.dp).tappedBy(press, onClick = onClick), contentAlignment = Alignment.Center) {
        Icon(glyph, contentDescription = says, tint = lerp(colours.title, colours.accent, press.lit), modifier = Modifier.size(22.dp))
    }
}

/** A pane's head as a panel's page has it: back ([onBack]) if there is a way back, the [title] ([named] what it is drawn with), and what stands at its right. */
@Composable
private fun StoreHead(title: String?, colours: StoreWindowLook, onBack: (() -> Unit)?, modifier: Modifier = Modifier, named: Modifier = Modifier, end: @Composable () -> Unit = {}) {
    Row(modifier.fillMaxWidth().padding(top = 12.dp, end = 8.dp).height(44.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) StoreGlyph(PcIcons.ChevronLeft, tr("Back"), colours, Modifier.padding(start = 8.dp), onBack) else Spacer(Modifier.width(20.dp))
        Text(title.orEmpty(), color = colours.title, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).then(named))
        end()
    }
}

/** The cross that closes the window. */
@Composable
private fun StoreClose(browse: PluginBrowse, colours: StoreWindowLook, modifier: Modifier = Modifier) = StoreGlyph(PcIcons.Cross, tr("Close"), colours, modifier, browse::closeWindow)

/** [words] fading out as others take their place, and these in, standing at [from]; [grows] with them rather than at once. */
@Composable
internal fun ChangingWords(words: String, modifier: Modifier = Modifier, from: Alignment = Alignment.Center, grows: Boolean = false, content: @Composable (String) -> Unit) =
    AnimatedContent(
        words, modifier,
        transitionSpec = { ContentTransform(fadeIn(Motion.contentIn()), fadeOut(Motion.contentOut()), sizeTransform = if (grows) SizeTransform(clip = false) { _, _ -> Motion.contentIn() } else null) },
        contentAlignment = from, label = "words",
    ) { content(it) }

/** The list: its head, the search, the order and which show, how many show, then the cards [columns] across and [foot], all [clear] of the window's right end. */
@Composable
private fun StoreListPane(
    pane: StorePane,
    oneRow: Boolean,
    headStays: Boolean,
    columns: Int,
    state: LazyListState,
    clear: Dp,
    foot: @Composable () -> Unit,
    onMenu: (StoreMenu) -> Unit,
) {
    val (browse, colours) = pane.browse to pane.colours
    val focus = LocalFocusManager.current
    Column(Modifier.fillMaxSize()) {
        StoreHead(tr("Browse plugins"), colours, null, Modifier.padding(end = clear), Modifier.turns("title", pane, steady = true)) {
            val press = rememberPress()
            Box(Modifier.turns("refresh", pane, steady = true).height(44.dp).tappedBy(press) { browse.refresh() }.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
                ChangingWords(if (browse.reading) tr("Reading…") else tr("Refresh")) { Text(it, color = lerp(colours.accent, colours.title, press.lit), fontSize = 17.sp, maxLines = 1) }
            }
            if (!pane.beside) StoreClose(browse, colours, Modifier.turns("close", pane, steady = true))
        }
        if (headStays) Column(Modifier.padding(start = 12.dp, end = 12.dp + clear)) { StoreControls(pane, oneRow, onMenu) }
        val rows = remember(browse.list?.cards, columns) { browse.list?.cards.orEmpty().chunked(columns) }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth().imePadding().testTag("store-list"),
            state,
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp + clear, top = 4.dp, bottom = 13.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            flingBehavior = pane.moves.fling(),
            overscrollEffect = pane.moves.edges(),
        ) {
            items(rows.size) { i ->
                Column {
                    if (i == 0 && !headStays) StoreControls(pane, oneRow, onMenu)
                    // (each as tall as the tallest beside it)
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        for (card in rows[i]) {
                            StoreCard(card, colours, browse.page?.card?.id == card.id, Modifier.weight(1f).fillMaxHeight().turns(card.id, pane)) {
                                focus.clearFocus()
                                browse.openPage(card.id)
                            }
                        }
                        repeat(columns - rows[i].size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            // (without a key: there alone before the list is read, it would hold the list at its end as the cards come)
            item {
                Column {
                    if (rows.isEmpty() && !headStays) StoreControls(pane, oneRow, onMenu)
                    Box(Modifier.turns("foot", pane, steady = true)) { foot() }
                }
            }
        }
    }
}

/** What is over the cards: the search with the order and which show beside it or under it, then how many show, or why none do. */
@Composable
private fun ColumnScope.StoreControls(pane: StorePane, oneRow: Boolean, onMenu: (StoreMenu) -> Unit) {
    val (browse, colours) = pane.browse to pane.colours
    val core = pane.core
    val sort: @Composable (Modifier) -> Unit = { m ->
        val sorts = core.sorts()
        StoreChoice(tr("Sort by"), sorts.map { it.second }, sorts.indexOfFirst { it.first == browse.sort }.coerceAtLeast(0), colours, m, onMenu) { browse.sortBy(sorts[it].first) }
    }
    val show: @Composable (Modifier) -> Unit = { m ->
        StoreChoice(tr("Show"), core.shows(), browse.show.ordinal, colours, m, onMenu) { browse.show(RegistryShow.entries[it]) }
    }
    // two cards, or one of two rows with a line between
    val round = colours.cardCorner
    val card = { shape: Shape -> Modifier.clip(shape).background(colours.card) }
    if (oneRow) {
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            StoreSearch(browse.query, colours, Modifier.weight(1f).turns("search", pane, steady = true), onQuery = browse::search)
            sort(Modifier.turns("sort", pane, steady = true).then(card(RoundedCornerShape(round))).width(264.dp))
            show(Modifier.turns("show", pane, steady = true).then(card(RoundedCornerShape(round))).width(212.dp))
        }
    } else {
        StoreSearch(browse.query, colours, Modifier.padding(top = 8.dp, bottom = 12.dp).fillMaxWidth().turns("search", pane, steady = true), onQuery = browse::search)
        sort(Modifier.turns("sort", pane, steady = true).then(card(RoundedCornerShape(topStart = round, topEnd = round))).fillMaxWidth())
        // (the line goes with the row under it)
        Spacer(Modifier.height(1.dp))
        val line = Modifier.drawBehind {
            val thick = 1.dp.roundToPx().toFloat()
            for (colour in listOf(colours.card, colours.line)) drawRect(colour, Offset(0f, -thick), Size(size.width, thick))
        }
        show(Modifier.turns("show", pane, steady = true).then(line).then(card(RoundedCornerShape(bottomStart = round, bottomEnd = round))).fillMaxWidth())
    }
    val list = browse.list
    list?.note?.let { Text(it, color = colours.row, fontSize = 14.sp, modifier = Modifier.turns("note", pane).padding(start = 4.dp, end = 4.dp, top = 12.dp)) }
    if (list != null && list.cards.isNotEmpty()) Text(list.summary, color = colours.faint, fontSize = 13.sp, modifier = Modifier.turns("summary", pane).padding(start = 4.dp, end = 4.dp, top = 12.dp))
    if (list != null && list.cards.isEmpty()) {
        Text(if (browse.reading) tr("Reading the plugin list…") else list.empty, color = colours.row, fontSize = 15.sp, modifier = Modifier.turns("empty", pane).padding(16.dp))
    }
    Spacer(Modifier.height(8.dp))
}

/** A control's row: [label] and the one of [names] chosen, [at]; blue while it is held, as the panels' rows that are buttons; tapped, its choices come up under it. */
@Composable
private fun StoreChoice(label: String, names: List<String>, at: Int, colours: StoreWindowLook, modifier: Modifier, onMenu: (StoreMenu) -> Unit, onChoose: (Int) -> Unit) {
    var here by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val press = rememberPress()
    Row(
        modifier.onGloballyPositioned { here = it }.background(colours.accent.copy(alpha = press.lit))
            .tappedBy(press) { here?.let { onMenu(StoreMenu(label, it, names, at, onChoose)) } }.height(44.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = lerp(colours.row, colours.onAccent, press.lit), fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        ChangingWords(names.getOrElse(at) { "" }, Modifier.padding(start = 8.dp), from = Alignment.CenterEnd) { Text(it, color = lerp(colours.faint, colours.onAccent, press.lit), fontSize = 15.sp, maxLines = 1) }
    }
}

/** A search field left as its keyboard is put away. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LeaveWithKeyboard() {
    val focus = LocalFocusManager.current
    val keyboard = WindowInsets.isImeVisible
    var had by remember { mutableStateOf(false) }
    LaunchedEffect(keyboard) {
        if (keyboard) had = true else if (had) {
            had = false
            focus.clearFocus()
        }
    }
}

/** A search field: a magnifier, the words typed, what it says while empty ([hint]), and a mark that clears it once there are words. */
@Composable
internal fun StoreSearch(query: String, colours: StoreWindowLook, modifier: Modifier = Modifier, hint: String = tr("Search plugins"), onQuery: (String) -> Unit) {
    val focus = LocalFocusManager.current
    LeaveWithKeyboard()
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
        val clears = animateHighlight(query.isNotEmpty())
        if (clears > 0f) {
            val press = rememberPress()
            Box(Modifier.size(40.dp).graphicsLayer { alpha = clears }.tappedBy(press, enabled = query.isNotEmpty()) { onQuery("") }, contentAlignment = Alignment.Center) {
                ClearMark(lerp(colours.hint, colours.accent, press.lit), colours.fill)
            }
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

/** A plugin's card: its name (and Installed, or Update), by whom, its downloads, when it was updated and what it does; the [chosen] one, and one held, in the accent colour. */
@Composable
internal fun StoreCard(card: RegistryCard, colours: StoreWindowLook, chosen: Boolean, modifier: Modifier = Modifier, onOpen: () -> Unit) {
    // held, it is already as it will be chosen
    val press = rememberPress()
    val lit = maxOf(press.lit, animateHighlight(chosen))
    val name = lerp(colours.title, colours.onAccent, lit)
    val words = lerp(colours.row, colours.onAccent, lit)
    val faint = lerp(colours.faint, colours.onAccent.copy(alpha = 0.8f), lit)
    Column(modifier.clip(RoundedCornerShape(colours.cardCorner)).background(lerp(colours.card, colours.accent, lit)).tappedBy(press, onClick = onOpen).padding(16.dp, 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                Text(card.name, color = name, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (card.installed != null) InstalledFlair(faint, lerp(colours.page.flair, colours.onAccent, lit))
            }
            if (card.update) {
                Box(Modifier.padding(start = 6.dp).clip(RoundedCornerShape(9.dp)).background(lerp(colours.accent, colours.onAccent, lit)).padding(horizontal = 8.dp, vertical = 2.dp)) {
                    Text(tr("Update"), color = lerp(colours.onAccent, colours.accent, lit), fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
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
private fun StoreUrlRow(browse: PluginBrowse, colours: StoreWindowLook) =
    Box(Modifier.clip(RoundedCornerShape(colours.cardCorner)).background(colours.card)) { StoreUrlButton(browse, colours, !browse.fetching) { browse.askUrl() } }

/** Install from URL's own row: blue words, white on blue while it is held; [enabled] while it can be asked for. */
@Composable
fun StoreUrlButton(browse: PluginBrowse, colours: StoreWindowLook, enabled: Boolean, onClick: () -> Unit) =
    StoreRowButton(if (browse.fetching) tr("Downloading…") else tr("Install from URL"), colours.accent, colours.onAccent, colours.disabled, enabled, onClick = onClick)

/** A row that is a button: [label] in [accent], on it in [onAccent] while it is held, as the panels' rows are. */
@Composable
internal fun StoreRowButton(label: String, accent: Color, onAccent: Color, disabled: Color, enabled: Boolean = true, onClick: () -> Unit) {
    val press = rememberPress()
    Box(
        Modifier.fillMaxWidth().background(accent.copy(alpha = press.lit)).tappedBy(press, enabled, onClick).height(44.dp).padding(horizontal = 16.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        ChangingWords(label, from = Alignment.CenterStart) { Text(it, color = if (enabled) lerp(accent, onAccent, press.lit) else disabled, fontSize = 17.sp, maxLines = 1) }
    }
}

/** A plugin's page ([StorePage]) in its pane, scrolling on its own, its words no wider than they read well; its [cross] that far from its place in it. */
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
    cross: () -> Float,
) {
    Column(modifier.fillMaxHeight().testTag("store-page")) {
        StoreHead(title, colours, browse::closePage) { StoreClose(browse, colours, Modifier.graphicsLayer { translationX = cross() }) }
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
