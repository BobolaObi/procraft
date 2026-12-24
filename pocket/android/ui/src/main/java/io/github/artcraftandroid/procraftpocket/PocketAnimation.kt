package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.AnimationPlayback
import io.github.artcraftandroid.procraft.core.AnimationSettings
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlin.math.roundToInt

/** Animation Assist's and Page Assist's bar and sheets, as measured on a 390 × 844-pt phone. */
object AssistSize {
    // the bar: 358 × 130, 16 in from the sides, 22 above the bottom
    val BarInset = 16.dp
    val BarHeight = 130.dp
    val BarBottom = 22.dp
    val BarCorner = 32.dp

    // its buttons, from the bar's top left: Play 44 at (12, 12); Settings and Add 41.6 at 248.7 and 303.3, 13 down
    val Play = 44.dp
    val PlayGlyph = 18.6.dp
    val PlayX = 12.dp
    val PlayTop = 12.dp
    val Button = 41.6.dp
    val SettingsX = 248.7.dp
    val AddX = 303.3.dp
    val ButtonTop = 12.7.dp
    val TitleX = 26.dp

    // the strip: 12.7 in, 69 down, 50 tall; frames 44 (pages 43) 6 apart; the current one underlined 48 wide, 4 under it
    val StripInset = 12.7.dp
    val StripTop = 69.dp
    val StripHeight = 50.dp
    val StripCorner = 20.dp
    val Frame = 44.dp
    val Page = 43.dp
    val FrameGap = 6.dp
    val UnderlineWidth = 48.dp
    val UnderlineGap = 4.dp
    val UnderlineHeight = 2.dp

    // the sheets: cards (as the guide's) 442.3 tall; the title 30 in; rows' groups 344 wide from 73
    val SheetHeight = 442.3.dp
    val SheetTitleX = 30.dp
    val GroupTop = 73.dp
    val OptionsTop = 70.3.dp
    val GroupInset = 15.dp
    val PlaybackRow = 40.dp
    /** Settings' sliders: 53-tall rows 10.5 apart, 8 inside their card, 7.3 under the playback's; the last card 9 under. */
    val SliderGroupGap = 7.3.dp
    val SliderPad = 8.dp
    val SliderRow = 53.dp
    val SliderGap = 10.5.dp
    val GroupGap = 9.dp
    val SliderTrackInset = 16.3.dp
    val SliderTrackMid = 36.3.dp
    val SliderThumb = 15.dp
    val SwitchRow = 43.dp
    val SwitchEnd = 6.dp
}

/** The bar's place on a [width] × [height] screen. */
fun assistBarFrame(width: Dp, height: Dp): CardFrame =
    CardFrame(AssistSize.BarInset, height - AssistSize.BarBottom - AssistSize.BarHeight, width - AssistSize.BarInset * 2, AssistSize.BarHeight)

/** The playback kinds, as the Settings sheet lists them. */
val PLAYBACKS by localized { listOf(AnimationPlayback.LOOP to tr("Loop"), AnimationPlayback.PING_PONG to tr("Ping-Pong"), AnimationPlayback.ONE_SHOT to tr("One Shot")) }

/** The most onion skin frames, and the longest hold. */
const val MAX_ONION = 12
const val MAX_HOLD = 60

/** Frames per second along its slider: 1 to 60. */
fun fpsAt(t: Float): Int = 1 + (t.coerceIn(0f, 1f) * 59f).roundToInt()

fun fpsPlace(fps: Int): Float = ((fps - 1) / 59f).coerceIn(0f, 1f)

/** Onion skin frames as read: None, a count, or Max. */
fun onionText(frames: Int): String = when {
    frames <= 0 -> tr("None")
    frames >= MAX_ONION -> tr("Max")
    else -> "$frames"
}

/** Onion skin opacity as read: "60 %". */
fun onionOpacityText(v: Float): String = "${(v.coerceIn(0f, 1f) * 100f).roundToInt()} %"

/** A hold as read: None, or the frames it is held for. */
fun holdText(frames: Int): String = if (frames <= 0) tr("None") else "$frames"

/**
 * The places along the strip, each a frame's (more than once while held), and the current one's
 * place: the first showing [current].
 */
fun currentPlace(places: List<Int>, current: Int?): Int? = current?.let { places.indexOf(it) }?.takeIf { it >= 0 }

/**
 * Animation Assist's bar (Play, Settings and Add Frame over the frames) or Page Assist's (its
 * title and New Page over the pages), at the bottom; its Settings and Frame options over it.
 */
@Composable
fun BoxWithConstraintsScope.AssistBar(vm: PocketViewModel) {
    val a = vm.animation ?: return
    val c = LocalPocketColors.current
    val k = cardColors()
    val f = assistBarFrame(maxWidth, maxHeight - footButtons())
    val shape = SmoothCornerShape(AssistSize.BarCorner)
    Box(Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, shape).clip(shape).background(k.bar).pointerInput(Unit) { detectTapGestures { } }) {
        if (a.pages) {
            Text(tr("Page Assist"), Modifier.offset(AssistSize.TitleX, AssistSize.PlayTop).height(AssistSize.Play).padding(top = 9.dp), color = k.barTitle, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
        } else {
            Box(
                Modifier.offset(AssistSize.PlayX, AssistSize.PlayTop).size(AssistSize.Play).clip(CircleShape).background(k.barButton).clickable { vm.togglePlaying() },
                contentAlignment = Alignment.Center,
            ) {
                PlayGlyph(vm.playingPlace != null, k.barGlyph)
            }
            AssistButton(PcIcons.More, tr("Settings"), stretched(AssistSize.SettingsX, LocalWidthExtra.current), k) {
                vm.frameOptionsOpen = false
                vm.animationSettingsOpen = !vm.animationSettingsOpen
            }
        }
        AssistButton(PcIcons.Add, if (a.pages) tr("New Page") else tr("Add Frame"), stretched(AssistSize.AddX, LocalWidthExtra.current), k, onHold = { vm.duplicateCurrentFrame() }) { vm.addFrame() }
        FrameStrip(vm, a.pages, f.width - AssistSize.StripInset * 2, k)
    }
    if (vm.animationSettingsOpen && !a.pages) {
        // pulled up, Settings stands at its full height and width (Onion skin colors comes into view)
        var full by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
        var onion by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
        val safeTop = androidx.compose.foundation.layout.WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
        val room = maxHeight - footButtons()
        val f = if (full) CardFrame(0.dp, safeTop, maxWidth, room - safeTop) else cardFrame(maxWidth, room, AssistSize.SheetHeight)
        AnimationSettingsSheet(vm, a, k, f, full, { full = it }) { onion = true }
        if (onion) OnionColoursSheet(vm, a, cardFrame(maxWidth, room, OnionSize.Height)) { onion = false }
        // Back: the onion page first, then Settings
        InnerBack(onion, vm) { onion = false }
    }
    if (vm.frameOptionsOpen && !a.pages) {
        // what plugins add to the frame's options: the card grows a row for each
        val extra = androidx.compose.runtime.remember(vm.plugins.list, vm.currentFrame, vm.animationFrameIds) { framePluginRows(vm.plugins.plugins, vm.frameBeforeLast()) }
        FrameOptionsSheet(vm, a, k, cardFrame(maxWidth, maxHeight - footButtons(), frameOptionsHeight(extra.size)), extra)
    }
}

@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun AssistButton(icon: androidx.compose.ui.graphics.vector.ImageVector, name: String, x: Dp, k: CardColors, onHold: (() -> Unit)? = null, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, AssistSize.ButtonTop).size(AssistSize.Button).clip(CircleShape).background(k.barButton).combinedClickable(onLongClick = onHold, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, name, Modifier.size(24.dp), tint = k.barGlyph)
    }
}

/** The frames (or pages) in a rounded strip, centred while they fit; the current one underlined. */
@Composable
private fun FrameStrip(vm: PocketViewModel, pages: Boolean, width: Dp, k: CardColors) {
    val c = LocalPocketColors.current
    val side = if (pages) AssistSize.Page else AssistSize.Frame
    val current = vm.playingPlace ?: currentPlace(vm.animationPlaces, vm.currentFrame)
    val tall = AssistSize.StripHeight + AssistSize.UnderlineGap + AssistSize.UnderlineHeight
    Box(Modifier.offset(AssistSize.StripInset, AssistSize.StripTop).width(width).height(tall)) {
        Box(Modifier.width(width).height(AssistSize.StripHeight).clip(SmoothCornerShape(AssistSize.StripCorner)).background(k.strip))
        Box(Modifier.width(width).height(tall).horizontalScroll(rememberScrollState())) {
        Row(
            Modifier.widthIn(min = width).height(AssistSize.StripHeight + AssistSize.UnderlineGap + AssistSize.UnderlineHeight),
            horizontalArrangement = Arrangement.spacedBy(AssistSize.FrameGap, Alignment.CenterHorizontally),
        ) {
            vm.animationPlaces.forEachIndexed { place, frame ->
                val id = vm.animationFrameIds.getOrNull(frame)
                Column(Modifier.width(side), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.height((AssistSize.StripHeight - side) / 2))
                    Box(
                        Modifier.size(side).clip(SmoothCornerShape(4.dp)).background(Color.White).clickable { vm.tapPlace(place) },
                        contentAlignment = Alignment.Center,
                    ) {
                        id?.let { vm.frameThumbs[it] }?.let { Image(it, "Frame ${frame + 1}", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                    }
                    Box(Modifier.height((AssistSize.StripHeight - side) / 2 + AssistSize.UnderlineGap))
                    Box(
                        Modifier.requiredWidth(AssistSize.UnderlineWidth).height(AssistSize.UnderlineHeight)
                            .background(if (place == current) c.accent else Color.Transparent),
                    )
                }
            }
        }
        }
    }
}

/** Play's triangle, or two bars while playing. */
@Composable
private fun PlayGlyph(playing: Boolean, ink: Color) {
    Canvas(Modifier.size(AssistSize.PlayGlyph)) {
        val w = size.width
        if (playing) {
            val bar = w * 0.28f
            drawRoundRect(ink, Offset(w * 0.12f, 0f), Size(bar, w), CornerRadius(bar / 4f))
            drawRoundRect(ink, Offset(w * 0.6f, 0f), Size(bar, w), CornerRadius(bar / 4f))
        } else {
            val t = Path().apply {
                moveTo(w * 0.1f, 0f)
                lineTo(w, w / 2f)
                lineTo(w * 0.1f, w)
                close()
            }
            drawPath(t, ink)
        }
    }
}

/** Settings: the playback, frames per second, onion skins and blending the primary frame. */
@Composable
private fun AnimationSettingsSheet(vm: PocketViewModel, a: AnimationSettings, card: CardColors, f: CardFrame, full: Boolean, onFull: (Boolean) -> Unit, onOnion: () -> Unit) {
    val c = LocalPocketColors.current
    val k = settingsCardColors(card, full, c.light)
    val inset = if (full) OnionSize.FullInset else AssistSize.GroupInset
    ToolCard(k, f, { tall -> if (tall) { onFull(true) } else if (full) { onFull(false) } else { vm.animationSettingsOpen = false } }, { SheetTitle(tr("Settings"), k) }) {
        Column(Modifier.offset(inset, AssistSize.GroupTop).width(f.width - inset * 2)) {
            Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                PLAYBACKS.forEachIndexed { i, (p, name) ->
                    val on = a.playback == p
                    if (i > 0) Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                    Box(Modifier.fillMaxWidth().height(AssistSize.PlaybackRow).background(if (on) c.accent else Color.Transparent).clickable { vm.changeAnimation { it.copy(playback = p) } }) {
                        Text(name, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = if (on) c.onAccent else k.ink, fontSize = 17.sp, maxLines = 1)
                        if (on) Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.TickEnd).size(18.dp), tint = c.onAccent)
                    }
                }
            }
            Box(Modifier.height(AssistSize.SliderGroupGap))
            Column(
                Modifier.fillMaxWidth().clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup).padding(top = AssistSize.SliderPad),
                verticalArrangement = Arrangement.spacedBy(AssistSize.SliderGap),
            ) {
                val fps = a.fps.toInt()
                AssistSlider(tr("Frames Per Second"), "$fps", fpsPlace(fps), k) { t -> vm.changeAnimation { it.copy(fps = fpsAt(t).toUInt()) } }
                val onion = a.onionFrames.toInt()
                AssistSlider(tr("Onion skin frames"), onionText(onion), onion / MAX_ONION.toFloat(), k) { t -> vm.changeAnimation { it.copy(onionFrames = (t * MAX_ONION).roundToInt().toUInt()) } }
                AssistSlider(tr("Onion skin opacity"), onionOpacityText(a.onionOpacity), a.onionOpacity, k) { t -> vm.changeAnimation { it.copy(onionOpacity = t) } }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            // one group: Blend primary frame, then 2 under it (the sheet showing between) Onion skin
            // colors, opening its own sheet; rounded at the group's top and foot only
            val ends = GuideSize.RowsCorner
            Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(topStart = ends, topEnd = ends)).background(k.guideGroup)) {
                AssistSwitchRow(tr("Blend primary frame"), a.blendPrimary, k) { on -> vm.changeAnimation { it.copy(blendPrimary = on) } }
            }
            Box(Modifier.height(OnionSize.RowGap))
            Box(
                Modifier.fillMaxWidth().height(OnionSize.Row).clip(SmoothCornerShape(bottomStart = ends, bottomEnd = ends)).background(k.guideGroup).clickable(onClick = onOnion),
            ) {
                Text(tr("Onion skin colors"), Modifier.align(Alignment.CenterStart).padding(start = OnionSize.RowTextX), color = onionRowInk(k, c.light), fontSize = 17.sp, maxLines = 1)
            }
        }
    }
}

/**
 * Settings' colours: pulled up on the light interface the sheet turns opaque, #FBFBFB with its
 * groups #ECECEC (as measured); on the dark one the card turns solid; half up, the card's own.
 */
fun settingsCardColors(k: CardColors, full: Boolean, light: Boolean): CardColors = when {
    full && light -> k.copy(card = Color(0xFFFBFBFB), guideGroup = Color(0xFFECECEC))
    // full on the dark interface: solid #1F1F20 (as measured), so its groups' gaps show over a white canvas
    full -> k.copy(card = SettingsDark.Sheet)
    else -> k
}

/**
 * Animation Assist's Settings pulled up on the dark interface (an5): the sheet #1F1F20, the sliders'
 * tracks #232323-#272728 with a 2.7-tall blue fill, their thumbs small blue capsules 11.7 x 10.
 */
object SettingsDark {
    val Sheet = Color(0xFF1F1F20)
    val Track = Color(0xFF252526)
    val Fill = 2.7.dp
    val ThumbWidth = 11.7.dp
    val ThumbHeight = 10.dp
}

/**
 * Onion skin colors on the dark interface (on*): dark glass #252525, the grabber's bar #6C6D73,
 * Reset #C0C0C0, the swatches a ~1-pt #959695 rim (none in light), the tabs on #252525 with the
 * chosen one a #393939 capsule (its glyph blue), the others #C3C3C3.
 */
object OnionDark {
    val Sheet = Color(0xFF252525)
    val Grabber = Color(0xFF6C6D73)
    val Reset = Color(0xFFC0C0C0)
    val SwatchRim = Color(0xFF959695)
    val SwatchRimWidth = 0.85.dp
    val TabChosen = Color(0xFF393939)
    val TabGlyph = Color(0xFFC3C3C3)
}

/** Onion skin colors' name: a dark grey (#393939) on the light interface, the rows' ink on the dark one. */
fun onionRowInk(k: CardColors, light: Boolean): Color = if (light) Color(0xFF393939) else k.ink

/**
 * The onion skin colors sheet, as measured: 8 in, its top 333.3 (502.7 tall to 8 above the foot),
 * translucent; the grabber's bar 36 × 4.7 5 under its top; Reset (17) at (23, 7.7) 42 × 32; the two
 * swatches 41 × 23, corners 6, no rim, 11.7 down, their right edges 67 and 20 in from the sheet's;
 * the picker from 55.4 down (the disc 346.5 across, 13.7 in); the tabs icons alone, 75 × 51 boxes
 * from 3 in, 73.25 apart, 419.7 down, the chosen one's a capsule 73 × 42.
 */
object OnionSize {
    val Height = 502.7.dp
    val FullInset = 16.dp
    val RowGap = 2.dp
    val Row = 44.dp
    val RowTextX = 16.dp
    val GrabberTop = 5.dp
    val GrabberWidth = 36.dp
    val GrabberBar = 4.7.dp
    val ResetX = 23.dp
    val ResetTop = 7.7.dp
    val ResetWidth = 42.dp
    val ResetHeight = 32.dp
    val SwatchWidth = 41.dp
    val SwatchHeight = 23.dp
    val SwatchCorner = 6.dp
    val SwatchTop = 11.7.dp
    val FirstSwatchEnd = 67.dp
    val SecondSwatchEnd = 20.dp
    val PickerTop = 55.4.dp
    val PickerX = 13.7.dp
    val TabsTop = 419.7.dp
    val TabsX = 3.dp
    val Tab = 75.dp
    val TabHeight = 51.dp
    val TabPitch = 73.25.dp
    val Capsule = 73.dp
    val CapsuleHeight = 42.dp
}

/** An onion skin colour (sRGB 0..1, three) as 0xRRGGBB. */
fun onionRgb(c: List<Float>): Int = rgbOf(if (c.size >= 3) c else listOf(0f, 0f, 0f))

/** 0xRRGGBB as an onion skin colour. */
fun onionColour(rgb: Int): List<Float> = listOf(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)

/**
 * The onion skins' colours: the frames before the current one take the left swatch's colour, those
 * after it the right's (black leaves them as they are). A tap on a swatch picks which the picker
 * sets; Reset makes both black. Closed, the colours set here go to History.
 */
@Composable
private fun OnionColoursSheet(vm: PocketViewModel, a: AnimationSettings, f: CardFrame, onClose: () -> Unit) {
    val c = LocalPocketColors.current
    val o = OnionSize
    var target by androidx.compose.runtime.remember { androidx.compose.runtime.mutableIntStateOf(0) }
    var tab by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(ColourTab.Disc) }
    val set = androidx.compose.runtime.remember { mutableListOf<Int>() }
    val before = onionRgb(a.before)
    val after = onionRgb(a.after)
    val extra = LocalWidthExtra.current
    fun close() {
        // the colours set here count as used, the last set newest
        val now = listOf(onionRgb(vm.animation?.before ?: a.before), onionRgb(vm.animation?.after ?: a.after))
        set.distinct().forEach { vm.usedColour(now[it]) }
        onClose()
    }
    val shape = SmoothCornerShape(CardSize.Corner)
    Box(
        Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(12.dp, shape).clip(shape).background(if (c.light) Color(0xF2F5F5F5) else OnionDark.Sheet)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        Box(
            Modifier.fillMaxWidth().height(o.ResetTop + o.ResetHeight).cardGrab { if (!it) close() },
            contentAlignment = Alignment.TopCenter,
        ) {
            Box(Modifier.offset(y = o.GrabberTop).size(o.GrabberWidth, o.GrabberBar).clip(CircleShape).background(if (c.light) Color(0xFFB9BABE) else OnionDark.Grabber))
        }
        // at least as wide as measured, and as the word needs (it was cut off at the measured width)
        Box(
            Modifier.offset(o.ResetX, o.ResetTop).height(o.ResetHeight).widthIn(min = o.ResetWidth).clickable {
                vm.changeAnimation { it.copy(before = listOf(0f, 0f, 0f), after = listOf(0f, 0f, 0f)) }
            },
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(tr("Reset"), color = if (c.light) Color(0xFF393939) else OnionDark.Reset, fontSize = 17.sp, maxLines = 1, softWrap = false)
        }
        for ((i, rgb) in listOf(before, after).withIndex()) {
            val end = if (i == 0) o.FirstSwatchEnd else o.SecondSwatchEnd
            Box(
                Modifier.offset(f.width - end - o.SwatchWidth, o.SwatchTop).size(o.SwatchWidth, o.SwatchHeight).clip(SmoothCornerShape(o.SwatchCorner))
                    .background(rgbColour(rgb))
                    .then(if (c.light) Modifier else Modifier.border(OnionDark.SwatchRimWidth, OnionDark.SwatchRim, SmoothCornerShape(o.SwatchCorner)))
                    .clickable { target = i },
            )
        }
        OwnColourPickers(
            vm, if (target == 0) before else after, tab,
            Modifier.offset(o.PickerX, o.PickerTop).size(f.width - o.PickerX * 2, o.TabsTop - o.PickerTop),
        ) { rgb ->
            val colour = onionColour(rgb)
            vm.changeAnimation { if (target == 0) it.copy(before = colour) else it.copy(after = colour) }
            set.remove(target)
            set.add(target)
        }
        Box(Modifier.offset(o.TabsX, o.TabsTop)) {
            IconTabs(tab, o.Tab, o.TabHeight, spread(o.TabPitch, ColourTab.entries.size, extra), o.Capsule, o.CapsuleHeight, if (c.light) Color(0xFFD1D1D1) else OnionDark.TabChosen, if (c.light) Color(0xFF3B3B3B) else OnionDark.TabGlyph) { tab = it }
        }
    }
}

/**
 * Frame options: how long the frame is held, Duplicate, Delete, then what plugins add ([extra]: In-between, their actions);
 * the first frame as the background, the last as the foreground.
 */
@Composable
private fun FrameOptionsSheet(vm: PocketViewModel, a: AnimationSettings, k: CardColors, f: CardFrame, extra: List<FramePluginRow>) {
    val c = LocalPocketColors.current
    ToolCard(k, f, { if (!it) vm.frameOptionsOpen = false }, { SheetTitle(tr("Frame options"), k) }) {
        Column(Modifier.offset(AssistSize.GroupInset, AssistSize.OptionsTop).width(f.width - AssistSize.GroupInset * 2)) {
            Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                val hold = vm.frameHold()
                AssistSlider(tr("Hold duration"), holdText(hold), hold / MAX_HOLD.toFloat(), k, onEnd = { vm.endFrameHold() }) { t -> vm.changeFrameHold((t * MAX_HOLD).roundToInt()) }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow).clickable { vm.duplicateFrame() }) {
                    Text(tr("Duplicate"), Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp)
                }
                Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow).clickable { vm.deleteFrame() }) {
                    Text(tr("Delete"), Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = c.danger, fontSize = 17.sp)
                }
                for (row in extra) {
                    Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                    val act = { when (row) { FramePluginRow.Inbetween -> vm.addInbetween(); is FramePluginRow.Action -> vm.runFrameAction(row.key) } }
                    Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow).clickable(onClick = act)) {
                        Text(row.label, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp)
                    }
                }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                AssistSwitchRow(tr("Foreground"), a.foreground, k) { on -> vm.changeAnimation { it.copy(foreground = on) } }
                Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                AssistSwitchRow(tr("Background"), a.background, k) { on -> vm.changeAnimation { it.copy(background = on) } }
            }
        }
    }
}

@Composable
private fun androidx.compose.foundation.layout.BoxScope.SheetTitle(title: String, k: CardColors) {
    Text(title, Modifier.align(Alignment.CenterStart).padding(start = AssistSize.SheetTitleX), color = k.ink, fontSize = 23.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
}

@Composable
private fun AssistSwitchRow(name: String, on: Boolean, k: CardColors, onChange: (Boolean) -> Unit) {
    Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow)) {
        Text(name, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
        Box(Modifier.align(Alignment.CenterEnd).padding(end = AssistSize.SwitchEnd)) { PocketSwitch(on, onChange = onChange) }
    }
}

/** A sheet's slider row: its name and value over a track with a blue fill and a white round thumb. */
@Composable
private fun AssistSlider(name: String, text: String, value: Float, k: CardColors, onEnd: () -> Unit = {}, onChange: (Float) -> Unit) {
    val accent = LocalPocketColors.current.accent
    val light = LocalPocketColors.current.light
    val change by rememberUpdatedState(onChange)
    val end by rememberUpdatedState(onEnd)
    Box(
        Modifier.fillMaxWidth().height(AssistSize.SliderRow).pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown()
                val from = AssistSize.SliderTrackInset.toPx()
                val span = (size.width - from * 2).coerceAtLeast(1f)
                change(((down.position.x - from) / span).coerceIn(0f, 1f))
                while (true) {
                    val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    if (!ch.pressed) break
                    change(((ch.position.x - from) / span).coerceIn(0f, 1f))
                    ch.consume()
                }
                end()
            }
        }.drawBehind {
            val y = AssistSize.SliderTrackMid.toPx()
            val from = AssistSize.SliderTrackInset.toPx()
            val to = size.width - from
            val h = GuideSize.TrackHeight.toPx()
            val d = AssistSize.SliderThumb.toPx()
            val x = from + d / 2f + (to - from - d) * value.coerceIn(0f, 1f)
            if (light) {
                drawRoundRect(k.line, Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
                drawRoundRect(accent, Offset(from, y - h / 2f), Size(x - from, h), CornerRadius(h / 2f))
                drawCircle(Color.Black.copy(alpha = 0.18f), d / 2f + 0.5.dp.toPx(), Offset(x, y + 0.5.dp.toPx()))
                drawCircle(Color.White, d / 2f, Offset(x, y))
            } else {
                // dark: a 2.7 blue fill on a near-black track, the thumb a small blue capsule
                val t = SettingsDark
                val fh = t.Fill.toPx()
                drawRoundRect(t.Track, Offset(from, y - fh / 2f), Size(to - from, fh), CornerRadius(fh / 2f))
                drawRoundRect(accent, Offset(from, y - fh / 2f), Size(x - from, fh), CornerRadius(fh / 2f))
                val (tw, th) = t.ThumbWidth.toPx() to t.ThumbHeight.toPx()
                drawRoundRect(accent, Offset(x - tw / 2f, y - th / 2f), Size(tw, th), CornerRadius(th / 2f))
            }
        },
    ) {
        Row(Modifier.fillMaxWidth().padding(start = GuideSize.LabelX, end = GuideSize.LabelX, top = 8.dp)) {
            Text(name, Modifier.weight(1f), color = k.ink, fontSize = 17.sp, maxLines = 1)
            Text(text, color = k.ink, fontSize = 17.sp, maxLines = 1)
        }
    }
}
