package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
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
val PLAYBACKS = listOf(AnimationPlayback.LOOP to "Loop", AnimationPlayback.PING_PONG to "Ping-Pong", AnimationPlayback.ONE_SHOT to "One Shot")

/** The most onion skin frames, and the longest hold. */
const val MAX_ONION = 12
const val MAX_HOLD = 60

/** Frames per second along its slider: 1 to 60. */
fun fpsAt(t: Float): Int = 1 + (t.coerceIn(0f, 1f) * 59f).roundToInt()

fun fpsPlace(fps: Int): Float = ((fps - 1) / 59f).coerceIn(0f, 1f)

/** Onion skin frames as read: None, a count, or Max. */
fun onionText(frames: Int): String = when {
    frames <= 0 -> "None"
    frames >= MAX_ONION -> "Max"
    else -> "$frames"
}

/** Onion skin opacity as read: "60 %". */
fun onionOpacityText(v: Float): String = "${(v.coerceIn(0f, 1f) * 100f).roundToInt()} %"

/** A hold as read: None, or the frames it is held for. */
fun holdText(frames: Int): String = if (frames <= 0) "None" else "$frames"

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
    val shape = RoundedCornerShape(AssistSize.BarCorner)
    Box(Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, shape).clip(shape).background(k.bar).pointerInput(Unit) { detectTapGestures { } }) {
        if (a.pages) {
            Text("Page Assist", Modifier.offset(AssistSize.TitleX, AssistSize.PlayTop).height(AssistSize.Play).padding(top = 9.dp), color = k.barTitle, fontSize = 20.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        } else {
            Box(
                Modifier.offset(AssistSize.PlayX, AssistSize.PlayTop).size(AssistSize.Play).clip(CircleShape).background(k.barButton).clickable { vm.togglePlaying() },
                contentAlignment = Alignment.Center,
            ) {
                PlayGlyph(vm.playingPlace != null, k.barGlyph)
            }
            AssistButton(PcIcons.More, "Settings", stretched(AssistSize.SettingsX, LocalWidthExtra.current), k) {
                vm.frameOptionsOpen = false
                vm.animationSettingsOpen = !vm.animationSettingsOpen
            }
        }
        AssistButton(PcIcons.Add, if (a.pages) "New Page" else "Add Frame", stretched(AssistSize.AddX, LocalWidthExtra.current), k) { vm.addFrame() }
        FrameStrip(vm, a.pages, f.width - AssistSize.StripInset * 2, k)
    }
    if (vm.animationSettingsOpen && !a.pages) AnimationSettingsSheet(vm, a, k, cardFrame(maxWidth, maxHeight - footButtons(), AssistSize.SheetHeight))
    if (vm.frameOptionsOpen && !a.pages) FrameOptionsSheet(vm, a, k, cardFrame(maxWidth, maxHeight - footButtons(), AssistSize.SheetHeight))
}

@Composable
private fun AssistButton(icon: androidx.compose.ui.graphics.vector.ImageVector, name: String, x: Dp, k: CardColors, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, AssistSize.ButtonTop).size(AssistSize.Button).clip(CircleShape).background(k.barButton).clickable(onClick = onClick),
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
        Box(Modifier.width(width).height(AssistSize.StripHeight).clip(RoundedCornerShape(AssistSize.StripCorner)).background(k.strip))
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
                        Modifier.size(side).clip(RoundedCornerShape(4.dp)).background(Color.White).clickable { vm.tapPlace(place) },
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
private fun AnimationSettingsSheet(vm: PocketViewModel, a: AnimationSettings, k: CardColors, f: CardFrame) {
    val c = LocalPocketColors.current
    ToolCard(k, f, { if (!it) vm.animationSettingsOpen = false }, { SheetTitle("Settings", k) }) {
        Column(Modifier.offset(AssistSize.GroupInset, AssistSize.GroupTop).width(f.width - AssistSize.GroupInset * 2)) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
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
                Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup).padding(top = AssistSize.SliderPad),
                verticalArrangement = Arrangement.spacedBy(AssistSize.SliderGap),
            ) {
                val fps = a.fps.toInt()
                AssistSlider("Frames Per Second", "$fps", fpsPlace(fps), k) { t -> vm.changeAnimation { it.copy(fps = fpsAt(t).toUInt()) } }
                val onion = a.onionFrames.toInt()
                AssistSlider("Onion skin frames", onionText(onion), onion / MAX_ONION.toFloat(), k) { t -> vm.changeAnimation { it.copy(onionFrames = (t * MAX_ONION).roundToInt().toUInt()) } }
                AssistSlider("Onion skin opacity", onionOpacityText(a.onionOpacity), a.onionOpacity, k) { t -> vm.changeAnimation { it.copy(onionOpacity = t) } }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                AssistSwitchRow("Blend primary frame", a.blendPrimary, k) { on -> vm.changeAnimation { it.copy(blendPrimary = on) } }
            }
        }
    }
}

/** Frame options: how long the frame is held, Duplicate, Delete; the first frame as the background, the last as the foreground. */
@Composable
private fun FrameOptionsSheet(vm: PocketViewModel, a: AnimationSettings, k: CardColors, f: CardFrame) {
    val c = LocalPocketColors.current
    ToolCard(k, f, { if (!it) vm.frameOptionsOpen = false }, { SheetTitle("Frame options", k) }) {
        Column(Modifier.offset(AssistSize.GroupInset, AssistSize.OptionsTop).width(f.width - AssistSize.GroupInset * 2)) {
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                val hold = vm.frameHold()
                AssistSlider("Hold duration", holdText(hold), hold / MAX_HOLD.toFloat(), k, onEnd = { vm.endFrameHold() }) { t -> vm.changeFrameHold((t * MAX_HOLD).roundToInt()) }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow).clickable { vm.duplicateFrame() }) {
                    Text("Duplicate", Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp)
                }
                Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow).clickable { vm.deleteFrame() }) {
                    Text("Delete", Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = c.danger, fontSize = 17.sp)
                }
            }
            Box(Modifier.height(AssistSize.GroupGap))
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
                AssistSwitchRow("Foreground", a.foreground, k) { on -> vm.changeAnimation { it.copy(foreground = on) } }
                Box(Modifier.fillMaxWidth().height(GuideSize.Line).background(k.line))
                AssistSwitchRow("Background", a.background, k) { on -> vm.changeAnimation { it.copy(background = on) } }
            }
        }
    }
}

@Composable
private fun androidx.compose.foundation.layout.BoxScope.SheetTitle(title: String, k: CardColors) {
    Text(title, Modifier.align(Alignment.CenterStart).padding(start = AssistSize.SheetTitleX), color = k.ink, fontSize = 23.sp, fontWeight = FontWeight.Bold, maxLines = 1)
}

@Composable
private fun AssistSwitchRow(name: String, on: Boolean, k: CardColors, onChange: (Boolean) -> Unit) {
    Box(Modifier.fillMaxWidth().height(AssistSize.SwitchRow)) {
        Text(name, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
        Box(Modifier.align(Alignment.CenterEnd).padding(end = AssistSize.SwitchEnd)) { PocketSwitch(on, onChange) }
    }
}

/** A sheet's slider row: its name and value over a track with a blue fill and a white round thumb. */
@Composable
private fun AssistSlider(name: String, text: String, value: Float, k: CardColors, onEnd: () -> Unit = {}, onChange: (Float) -> Unit) {
    val accent = LocalPocketColors.current.accent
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
            drawRoundRect(k.line, Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
            drawRoundRect(accent, Offset(from, y - h / 2f), Size(x - from, h), CornerRadius(h / 2f))
            drawCircle(Color.Black.copy(alpha = 0.18f), d / 2f + 0.5.dp.toPx(), Offset(x, y + 0.5.dp.toPx()))
            drawCircle(Color.White, d / 2f, Offset(x, y))
        },
    ) {
        Row(Modifier.fillMaxWidth().padding(start = GuideSize.LabelX, end = GuideSize.LabelX, top = 8.dp)) {
            Text(name, Modifier.weight(1f), color = k.ink, fontSize = 17.sp, maxLines = 1)
            Text(text, color = k.ink, fontSize = 17.sp, maxLines = 1)
        }
    }
}
