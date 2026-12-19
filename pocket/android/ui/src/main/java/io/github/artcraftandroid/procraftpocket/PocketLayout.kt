package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Pocket's sizes, as measured on the phone (dp = points). */
object PocketSize {
    // the phone measured: 390 pt across, upright
    val ReferenceWidth = 390.dp

    // the canvas's tool cluster (top left)
    val ClusterInset = 24.dp
    val ClusterCollapsedWidth = 96.dp
    val ClusterExpandedWidth = 246.dp
    val ClusterRowHeight = 48.dp
    val ClusterEdge = 0.3.dp
    val ClusterButton = 44.dp
    val ClusterPitch = 50.dp
    val ActiveDisc = 32.dp

    /** The second row's wells: 31.7 across, in their buttons' middle (light #FAFAFA on #F8F8F8, dark #1A1A1A on #282828). */
    val ClusterWell = 31.7.dp
    val ColourWell = 30.dp
    val ColourRing = 32.dp
    val ColourRingWidth = 1.dp

    /**
     * The cluster's glyphs (ours, in 44-unit frames), each drawn in a box sized so its ink is as measured: the
     * first row's brush 27.3 × 24, smudge 24 × 26, eraser 26.7 × 22.7 and layers 24 across; the second row's
     * wrench 16, wand 14.3 × 16.7, selection 16 × 15.3, transform 15 × 15.3; the gallery's chevron 11.3 × 18.7.
     * The eraser is Pocket's own ([PocketGlyphs.Erase]), drawn with that ink in its 44-unit frame.
     */
    val BrushGlyph = 43.6.dp
    val SmudgeGlyph = 45.dp
    val EraseGlyph = 44.dp
    val LayersGlyph = 44.dp
    val ActionsGlyph = 34.dp
    val AdjustmentsGlyph = 36.dp
    val SelectionGlyph = 34.5.dp
    val TransformGlyph = 43.dp
    val ChevronGlyph = 30.dp

    /** The chevron drawn this far right of its button's middle (its ink's middle 1.7 left of it; its own 0.6 left in its box). */
    val ChevronNudge = (-1.1).dp

    /** A first-row glyph in its lit disc is drawn smaller, as measured (the brush 17.3 × 15.3, layers 15.3); the panels' keep their size. */
    const val LitGlyphScale = 0.64f
    val MoreDot = 6.3.dp
    val MoreDotPitch = 10.dp

    // the side bar's two sliders (left, the pair centred down the screen)
    val SliderX = 5.dp
    val SliderWidth = 37.dp
    val SliderHeight = 112.dp
    val SliderGap = 20.dp
    val SliderThumb = 26.dp

    // the message bar
    val MessageTopCollapsed = 6.dp
    val MessageTopExpanded = 30.dp
    val MessageHeight = 39.4.dp

    // the gallery
    val GalleryMargin = 16.dp
    val GalleryGap = 4.dp
    /** The wordmark's box, in from the screen's left, and its top under the status bar: its ink at 34 and 34.7 under it, as measured. */
    val GalleryTitleX = 31.5.dp
    val GalleryTitleTop = 29.dp
    val GalleryTitleSize = 25.dp
    val GalleryThumbBox = 108.dp
    val GalleryThumbBoxLandscape = 151.dp
    val GalleryNameTop = 152.7.dp
    val GalleryToolbarWidth = 125.dp
    val GalleryToolbarHeight = 47.dp
    val GalleryToolbarPitch = 48.dp
    val GalleryNewButton = 44.dp
    val GalleryNewRight = 26.dp
    val GalleryToolbarToNew = 19.dp

    // sheets
    val SheetInset = 8.dp
    val SheetCorner = 32.dp
    val GrabberWidth = 36.dp
    val GrabberBar = 4.dp
    /** A sheet's title, in from the sheet's left; the colour sheet's stands 27 from the screen's (its ink at 28.3). */
    val SheetTitleX = 27.dp

    /** Layers' and Actions' titles, in from the sheet's left (their ink at 38.7 and 39.3 on the screen). */
    val SheetTitleInset = 30.dp

    /** The brush library's title (a full sheet), in from the screen's left (its ink at 21.7). */
    val LibraryTitleX = 21.dp

    /** Brush Libraries' (half sheet) and Adjustments' titles, in from the sheet's left (their ink at 28.7 and 31.7 on the screen). */
    val LibrariesTitleX = 19.2.dp
    val AdjustmentsTitleX = 23.2.dp

    /** New canvas's title, in from the sheet's left, and its size: larger than the others (ink 137.7 × 17.3 at 32.7). */
    val NewCanvasTitleX = 23.dp
    val NewCanvasTitleSize = 25.5.dp

    /** Titles' size: 23, by their ink (Colors 67.7 × 16.3, Actions 80 × 16.7, Layers 68.3 wide). */
    val SheetTitleSize = 23.dp

    /**
     * The letter spacing of bold titles (20 and over): the phone's run wider for their height than
     * the face's bold, and 0.5 between letters brings them there (on the S25 New canvas 138.6 wide
     * for 138.3, Actions 79.8 for 80, Gradient Library 149.8 for 153.7; without it 134.2, 76.9 and
     * 142.5). Other words take none ([PocketTypography]).
     */
    val TitleTracking = 0.5.sp
    val SheetRoundButton = 43.dp
    val RowHeight = 44.dp
    val RowPitch = 45.dp
    val RowWidth = 358.dp
    val RowInset = 16.dp
    val GroupGap = 8.dp

    /** A section's header (Share Image): in from its card's left, and lifted off the row's middle. */
    val SectionHeaderX = 12.dp
    val SectionHeaderLift = 8.dp
    val PresetRowHeight = 43.dp

    // brushes
    val SetPillWidth = 144.dp
    val SetPillHeight = 51.dp
    val SetPitch = 62.dp
    val BrushRowWidth = 199.dp
    val BrushRowHeight = 64.dp
    val BrushPitch = 72.dp
    val LibraryInset = 12.dp
    val SearchHeight = 40.dp
    val StudioRailX = 8.dp
    val StudioRailCell = 52.dp
    val StudioRailPitch = 48.dp
    val StudioPaneTop = 379.dp
    val StudioPaneX = 68.dp
    val StudioSectionX = 28.dp
    val StudioRowWidth = 282.dp
    /** A switch row: its switch ends 268 from the row's start (364 on the phone, as measured). */
    val StudioToggleWidth = 268.dp
    val StudioRowHeight = 55.dp
    val StudioDone = 44.dp
    // below the safe area's top (47 on the phone): the brush at 46, a second brush at 110, the pages from 196
    val StudioPrimaryTop = (-1).dp
    val StudioSecondaryTop = 63.dp
    val StudioRailTop = 149.dp
    val StudioBrushWidth = 44.dp
    val StudioBrushHeight = 61.dp
    val StudioIndicator = 5.dp

    // colours
    val SwatchWidth = 41.dp
    val SwatchHeight = 26.dp
    val SwatchGap = 6.dp
    val SwatchCorner = 7.dp
    val ColourTab = 68.dp
    val ColourTabPitch = 67.dp
    val ColourTabsX = 27.dp

    /** A colour tab's grey (the chosen one) 67 × 60, centred in its 68-tall cell, the cell's foot 32 above the sheet's. */
    val ColourTabFillWidth = 67.dp
    val ColourTabFillHeight = 60.dp
    val ColourTabsFoot = 32.dp

    /** Its glyph's middle 22.3 under the grey's top, the name's baseline 47.3 under it, 12 tall. */
    val ColourTabGlyphCentre = 22.3.dp
    val ColourTabLabelBaseline = 47.3.dp
    val ColourTabLabelSize = 12f

    /** The disc stands 6 in from the colour sheet's sides (361.7 across on a 390-wide phone). */
    val DiscSideInset = 6.dp
    val DiscRing = 56.7.dp
    val DiscGap = 19.3.dp
    val DiscHandle = 44.dp

    // layers
    val LayerRowHeight = 66.dp
    val LayerPitch = 67.dp
    val LayerThumbWidth = 93.dp
    val LayerThumbHeight = 58.dp
    val LayerNameX = 153.dp
    val BackgroundRowHeight = 48.dp
    val LayerTouchWidth = 43.dp
    val LayerTouchHeight = 46.dp
    val LayerRowsX = 28.dp

    // the tool sheets (selection, transform)
    val SegmentedSmallWidth = 308.dp
    val SegmentedSmallHeight = 36.dp
    val SegmentedTallWidth = 344.dp
    val SegmentedTallHeight = 40.dp
    val ToolIconWidth = 49.dp
    val ToolIconHeight = 50.dp
    val ToolIconPitch = 59.dp

    // Actions
    val ActionsTabWidth = 64.dp
    val ActionsTabHeight = 52.dp
    val ActionsTabPitch = 68.dp
    val SwitchWidth = 61.dp
    val SwitchHeight = 27.dp
    val SwitchKnobWidth = 35.dp
    val SwitchKnobHeight = 23.dp

    // a turned phone's panels: floating cards at the right
    val CardTop = 25.dp
    val CardBottom = 8.dp
    val CardEnd = 7.dp
    val CardWidth = 428.dp
    val ColourCardWidth = 245.dp
    val ColourTabLandscapeWidth = 45.dp
    val ColourTabLandscapeHeight = 52.dp

    // the gestures' overlays: the Copy & Paste panel (three fingers down) and the held finger's eyedropper
    val CopyPasteWidth = 284.dp
    val CopyPasteHeight = 164.dp
    val CopyPasteCorner = 26.dp
    val CopyPasteTitleX = 23.dp
    val CopyPasteTitleY = 12.dp
    val CopyPastePitchX = 89.5.dp
    val CopyPastePitchY = 60.dp
    val CopyPasteFirstRow = 71.dp
    val CopyPasteCell = 56.dp
    val CopyPasteIcon = 29.dp
    val PickRingOuter = 137.dp
    val PickRingBand = 15.dp
    val PickCrossMark = 2.dp
    val PickCrossGap = 3.dp

    // Prefs' Brush scaling menu (254 wide, 12 in from the right, at 320) and Delays & Timers' rows
    val MenuWidth = 254.dp
    val MenuRight = 12.dp
    val MenuCorner = 20.dp
    val MenuInset = 8.dp
    val MenuRow = 40.dp
    val BrushScalingMenuTop = 320.dp
    val DelayRowPitch = 60.dp
}

/**
 * How much wider an upright screen is than the measured phone (narrower: less than 0). Pocket lays
 * out a wider phone by one rule: sheets, cards, bars and rows keep their measured margins and take
 * the difference in width, things anchored at the right move with the right edge, and buttons,
 * glyphs and the fixed cards (menus, alerts, Copy & Paste) keep their measured size. A turned
 * phone's panels are cards of their measured widths, so there it is 0.
 */
val LocalWidthExtra = staticCompositionLocalOf { 0.dp }

/** [LocalWidthExtra] for a [width]-wide screen, [turned] on its side or upright. */
fun widthExtra(width: Dp, turned: Boolean): Dp = if (turned) 0.dp else width - PocketSize.ReferenceWidth

/** A width or a right-anchored x measured on the 390-pt phone, its margins kept on a screen [extra] wider. */
fun stretched(measured: Dp, extra: Dp): Dp = (measured + extra).coerceAtLeast(0.dp)

/**
 * The pitch of [count] fixed-size buttons in a row measured at [pitch] on the 390-pt phone, spread
 * so the row keeps its margins on a screen [extra] wider (never closer than measured).
 */
fun spread(pitch: Dp, count: Int, extra: Dp): Dp = if (count < 2) pitch else pitch + extra.coerceAtLeast(0.dp) / (count - 1)

/**
 * The pitch of [count] [item]-wide buttons across [room] with [margin] at both ends: as measured
 * ([measured]) where they don't fit (the row then scrolls), spread where there is room.
 */
fun spreadPitch(room: Dp, margin: Dp, item: Dp, count: Int, measured: Dp): Dp =
    if (count < 2) measured else maxOf(measured, (room - margin * 2 - item) / (count - 1))

/**
 * How far above the screen's foot the gallery's toolbar stands: on the safe area's foot
 * ([safeBottom], at least 16), or, where a phone keeps a bar of buttons at its foot ([buttons]), on
 * that bar with a sheet's 8-pt gap, as sheets stand on it.
 */
fun galleryToolbarBottom(safeBottom: Dp, buttons: Dp): Dp =
    if (buttons > 0.dp) buttons + PocketSize.SheetInset else safeBottom.coerceAtLeast(16.dp)

/** Where a turned phone's panel card sits: [x], [y] its top left, [width] by [height]. */
data class CardFrame(val x: Dp, val y: Dp, val width: Dp, val height: Dp)

/**
 * A panel's card on a turned [width] × [height] screen: [cardWidth] wide, its right edge 7 pt
 * inside the safe area's end ([safeEnd]), 25 pt from the top, 8 pt above the bottom, or
 * [cardHeight] tall from that top. The bottom is the top of the buttons or taskbar a screen keeps at
 * its foot ([foot], see [footButtons]): a tablet's taskbar lay over the card's last row, the list
 * in it at its end, so Prefs' Interface couldn't be reached.
 */
fun landscapeCard(width: Dp, height: Dp, safeEnd: Dp, foot: Dp, cardWidth: Dp = PocketSize.CardWidth, cardHeight: Dp? = null): CardFrame {
    val s = PocketSize
    val w = cardWidth.coerceAtMost(width - s.CardEnd * 2)
    val room = height - foot - s.CardTop - s.CardBottom
    val h = (cardHeight ?: room).coerceAtMost(room).coerceAtLeast(0.dp)
    return CardFrame(width - safeEnd - s.CardEnd - w, s.CardTop, w, h)
}

/** The tool cluster's buttons: the tools, Layers and the colour, then the panels. */
enum class ClusterButton { Paint, Smudge, Erase, Layers, Colour, Gallery, Actions, Adjustments, Selection, Transform, More }

/** Where a button of the cluster sits within it (its top left) and how big it is. */
data class ClusterSlot(val button: ClusterButton, val x: Dp, val y: Dp, val size: Dp)

/**
 * The cluster's buttons where they sit: collapsed, Paint and More; expanded, the tools, Layers
 * and the colour on the first row, the panels on the second (50-pt pitch), as measured.
 */
fun clusterSlots(expanded: Boolean): List<ClusterSlot> {
    val s = PocketSize
    if (!expanded) {
        return listOf(
            ClusterSlot(ClusterButton.Paint, 2.dp, 2.dp, s.ClusterButton),
            ClusterSlot(ClusterButton.More, 46.dp, 2.dp, s.ClusterButton),
        )
    }
    val top = listOf(ClusterButton.Paint, ClusterButton.Smudge, ClusterButton.Erase, ClusterButton.Layers, ClusterButton.Colour)
    val bottom = listOf(ClusterButton.Gallery, ClusterButton.Actions, ClusterButton.Adjustments, ClusterButton.Selection, ClusterButton.Transform)
    return top.mapIndexed { i, b -> ClusterSlot(b, 2.dp + s.ClusterPitch * i, 1.3.dp, s.ClusterButton) } +
        bottom.mapIndexed { i, b -> ClusterSlot(b, s.ClusterPitch * i, 48.3.dp, s.ClusterButton) }
}

/**
 * The box [shown]'s glyph is drawn in, [lit] or not: each glyph's own (its ink as measured), a tool's or
 * Layers' made smaller in its lit disc.
 */
fun clusterGlyphBox(shown: ClusterButton, lit: Boolean): Dp {
    val s = PocketSize
    val box = when (shown) {
        ClusterButton.Paint -> s.BrushGlyph
        ClusterButton.Smudge -> s.SmudgeGlyph
        ClusterButton.Erase -> s.EraseGlyph
        ClusterButton.Layers -> s.LayersGlyph
        ClusterButton.Gallery -> s.ChevronGlyph
        ClusterButton.Actions -> s.ActionsGlyph
        ClusterButton.Adjustments -> s.AdjustmentsGlyph
        ClusterButton.Selection -> s.SelectionGlyph
        ClusterButton.Transform -> s.TransformGlyph
        ClusterButton.Colour, ClusterButton.More -> s.ClusterButton
    }
    val firstRow = shown.ordinal <= ClusterButton.Layers.ordinal
    return if (lit && firstRow) box * s.LitGlyphScale else box
}

/** The cluster's size: one row of two buttons collapsed, two rows of five expanded. */
fun clusterSize(expanded: Boolean): Pair<Dp, Dp> =
    if (expanded) PocketSize.ClusterExpandedWidth to PocketSize.ClusterRowHeight * 2 else PocketSize.ClusterCollapsedWidth to PocketSize.ClusterRowHeight

/** The side bar's two sliders' tops, the pair centred down a [height]-tall screen. */
fun sideSliderTops(height: Dp): Pair<Dp, Dp> {
    val s = PocketSize
    val pair = s.SliderHeight * 2 + s.SliderGap
    val top = (height - pair) / 2
    return top to top + s.SliderHeight + s.SliderGap
}

/** The gallery's grid on a [width]-wide screen: its columns, each cell's side and where each column starts. */
data class GalleryGrid(val columns: Int, val cell: Dp, val pitch: Dp, val left: Dp, val thumbBox: Dp, val nameTop: Dp = PocketSize.GalleryNameTop)

/**
 * Two columns upright (cells filling the width between 16-pt margins, 4 apart); three across a
 * turned phone. Upright on a wider phone the thumbnails' box and the names under it grow with the
 * cells (as the turned phone's wider cells hold a taller box), so a cell looks as measured, only
 * larger.
 */
fun galleryGrid(width: Dp, landscape: Boolean, sideInset: Dp = 0.dp): GalleryGrid {
    val s = PocketSize
    return if (!landscape) {
        val cell = (width - s.GalleryMargin * 2 - s.GalleryGap) / 2
        val measured = (s.ReferenceWidth - s.GalleryMargin * 2 - s.GalleryGap) / 2
        val box = s.GalleryThumbBox * (cell / measured)
        GalleryGrid(2, cell, cell + s.GalleryGap, s.GalleryMargin, box, s.GalleryNameTop + (box - s.GalleryThumbBox))
    } else {
        val room = width - sideInset * 2 - s.GalleryMargin * 2
        val cell = (room - s.GalleryGap * 2) / 3
        GalleryGrid(3, cell, cell + s.GalleryGap, sideInset + s.GalleryMargin, s.GalleryThumbBoxLandscape)
    }
}

/** The size a [width] × [height] artwork's thumbnail shows inside a [box]-tall, [cell]-wide box, its sides kept. */
fun thumbnailFit(width: Int, height: Int, box: Dp, cell: Dp): Pair<Dp, Dp> {
    if (width <= 0 || height <= 0) return box to box
    val scale = minOf(box.value / height, (cell.value - 23f) / width)
    return (width * scale).dp to (height * scale).dp
}

/** How high a sheet stands. */
enum class Detent { Small, Half, Full }

/** Where a sheet's top sits on a [height]-tall screen ([top]: the safe area's top). */
fun sheetTop(detent: Detent, height: Dp, top: Dp = 0.dp): Dp = when (detent) {
    // 5 above the safe area, as 42 under a 47-pt one
    Detent.Full -> (top - 5.dp).coerceAtLeast(0.dp)
    Detent.Half -> height * (388f / 844f)
    Detent.Small -> height - (844 - 751).dp
}

/**
 * A sheet upright on a [height]-tall screen: its top, its foot and how far its rows keep above that
 * foot. [buttons] is the bar of buttons a phone may keep at its foot (none with gestures): the sheet
 * stands on it as on the screen's foot, so nothing in it lies under the buttons; a full sheet still
 * runs down to the foot, its rows kept above them. [tall] is a sheet's own height, if it has one.
 */
data class SheetSpan(val top: Dp, val foot: Dp, val rowsAbove: Dp)

fun sheetSpan(detent: Detent, height: Dp, safeTop: Dp, buttons: Dp, tall: Dp? = null): SheetSpan {
    val room = height - buttons
    val top = if (tall != null) (room - tall).coerceAtLeast(safeTop) else sheetTop(detent, room, safeTop)
    return if (detent == Detent.Full) SheetSpan(top, height, buttons) else SheetSpan(top, room - PocketSize.SheetInset, 0.dp)
}

/** A slider's value as the brush studio and Prefs show it: None at 0, Max at the top, otherwise a percentage. */
fun percentText(value: Float): String = when {
    value <= 0f -> tr("None")
    value >= 1f -> tr("Max")
    else -> "${kotlin.math.round(value * 100f).toInt().coerceIn(1, 99)}%"
}
