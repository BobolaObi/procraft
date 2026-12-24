package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.GuideSettings
import io.github.artcraftandroid.procraft.core.Interpolation
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlin.math.roundToInt

/** Snapping's distance at first, its least and most (points), and its velocity's most (shown as Max). */
const val SNAP_DISTANCE_FIRST = 3f
const val SNAP_DISTANCE_LEAST = 1f
const val SNAP_DISTANCE_MOST = 50f
const val SNAP_VELOCITY_MOST = 10f

/** Where Snapping's distance stands along its slider (0 to 1). */
fun snapDistanceFraction(distance: Float): Float =
    ((distance - SNAP_DISTANCE_LEAST) / (SNAP_DISTANCE_MOST - SNAP_DISTANCE_LEAST)).coerceIn(0f, 1f)

/** The distance at [fraction] along its slider, in whole points. */
fun snapDistanceAt(fraction: Float): Float =
    (SNAP_DISTANCE_LEAST + fraction.coerceIn(0f, 1f) * (SNAP_DISTANCE_MOST - SNAP_DISTANCE_LEAST)).roundToInt().toFloat()

/** The velocity at [fraction] along its slider, in whole steps. */
fun snapVelocityAt(fraction: Float): Float = (fraction.coerceIn(0f, 1f) * SNAP_VELOCITY_MOST).roundToInt().toFloat()

/** A Snapping slider's value as the page shows it: the distance in points ("3"), the velocity's most as Max. */
fun snapDistanceText(distance: Float): String = "${distance.roundToInt()}"

fun snapVelocityText(velocity: Float): String = if (velocity >= SNAP_VELOCITY_MOST) tr("Max") else "${velocity.roundToInt()}"

/** The interpolations in Interpolation's page's order, with their names. */
val INTERPOLATIONS by localized { listOf(Interpolation.NEAREST to tr("Nearest neighbor"), Interpolation.BILINEAR to tr("Bilinear"), Interpolation.BICUBIC to tr("Bicubic")) }

/** Interpolation's row on the tall sheet: "Interpolation: Bilinear". */
fun interpolationRowText(i: Interpolation): String = "Interpolation: ${INTERPOLATIONS.first { it.first == i }.second}"

/**
 * Transform's Snapping and Interpolation pages, as measured (shots 53, 53b; 390-pt phone; x from
 * the sheet's left, y from its top): Snapping's sheet 388 tall, Interpolation's 248; Back a 36 disc
 * 19 in and 19 down, its chevron 9.7 x 16.4; the title in the middle, Snapping's 22 bold (ink 28.7
 * down), Interpolation's 17 semibold (ink 30.7 down); the groups 15.3 in from each side: Snapping's
 * switches (rows 42.5) 101 down and its sliders (rows 63.5) 219 down, Interpolation's three rows (42.5)
 * 74 down, the chosen one darker and ticked 19.7 from the group's right. A slider row: its name 17
 * (ink 17 in, 17.3 down), its value's ink ending 20 from the right, the 3-thick track from 15.4 in
 * to 17.4 from the right, its middle 39.5 down, the thumb a 14.6 x 9.6 capsule. A line between rows
 * (a point, darker by 22 on the light rows) runs from 15.4 in to 15.4 from the right.
 */
object TransformPageSize {
    val SnappingTall = 388.dp
    val InterpolationTall = 248.dp
    val Grabber = 25.dp
    val BackX = 19.dp
    val BackTop = 19.dp
    val Back = 36.dp
    val BackGlyph = 26.2.dp
    val SnappingTitleTop = 26.8.dp
    val SnappingTitleFont = 22f
    val InterpolationTitleTop = 29.3.dp
    val InterpolationTitleFont = 17f
    val GroupInset = 15.3.dp
    val GroupCorner = 12.dp
    val SwitchesTop = 101.dp
    val SlidersTop = 219.dp
    val InterpolationsTop = 74.dp
    val Row = 42.5.dp
    val SliderRow = 63.5.dp
    val Line = 1.dp
    val LineInset = 15.4.dp
    val TextX = 16.dp
    val SwitchEnd = 13.7.dp
    val TickEnd = 17.dp
    val Tick = 21.dp
    val SliderNameTop = 15.4.dp
    val SliderValueEnd = 18.dp
    val TrackStart = 15.4.dp
    val TrackEnd = 17.4.dp
    val TrackMiddle = 39.5.dp
    val Track = 3.dp
    val ThumbWide = 14.6.dp
    val ThumbTall = 9.6.dp
}

/** A Transform page's top: Back at the left, its title in the middle. */
@Composable
private fun BoxScope.PageTop(title: String, titleTop: Dp, font: Float, weight: FontWeight, onBack: () -> Unit) {
    val c = LocalPocketColors.current
    val k = TransformPageSize
    Box(
        Modifier.offset(k.BackX, k.BackTop - k.Grabber).size(k.Back).clip(CircleShape).background(if (c.light) c.pill else c.roundButton).clickable(onClick = onBack),
        contentAlignment = Alignment.Center,
    ) {
        Icon(PcIcons.ChevronLeft, tr("Back"), Modifier.requiredSize(k.BackGlyph), tint = c.glyph)
    }
    Text(
        title, Modifier.align(Alignment.TopCenter).offset(y = titleTop - k.Grabber), color = c.title, fontSize = font.sp, lineHeight = font.sp,
        fontWeight = weight, maxLines = 1,
    )
}

/**
 * Where a Transform page group's lines go: at each meeting of its rows ([rows], their heights top to
 * bottom), but none beside the [chosen] row (its darker fill meets the rows by it, as measured).
 */
fun pageLineTops(rows: List<Dp>, chosen: Int = -1): List<Dp> =
    rows.dropLast(1).runningReduce { above, row -> above + row }.filterIndexed { i, _ -> i != chosen && i + 1 != chosen }

/** A Transform page's group of rows ([rows] tall, [chosen] darker) at [top], a line over each meeting [TransformPageSize.LineInset] in from each side. */
@Composable
private fun PageGroup(top: Dp, rows: List<Dp>, chosen: Int = -1, content: @Composable ColumnScope.() -> Unit) {
    val c = LocalPocketColors.current
    val k = TransformPageSize
    val line = c.track.copy(alpha = 0.5f)
    Column(
        Modifier.offset(y = top - k.Grabber).padding(horizontal = k.GroupInset).fillMaxWidth().clip(SmoothCornerShape(k.GroupCorner)).background(c.row)
            .drawWithContent {
                drawContent()
                val x = k.LineInset.toPx()
                val tall = k.Line.toPx()
                for (y in pageLineTops(rows, chosen)) drawRect(line, Offset(x, y.toPx() - tall / 2), Size(size.width - x * 2, tall))
            },
        content = content,
    )
}

/** Snapping: Magnetics and Snapping, then the distance and velocity (the distance greyed while Snapping is off). */
@Composable
fun SnappingPage(g: GuideSettings, onChange: (GuideSettings) -> Unit, onBack: () -> Unit) {
    val k = TransformPageSize
    Box(Modifier.fillMaxWidth().height(k.SnappingTall - k.Grabber)) {
        PageTop(tr("Snapping"), k.SnappingTitleTop, k.SnappingTitleFont, FontWeight.Bold, onBack)
        PageGroup(k.SwitchesTop, listOf(k.Row, k.Row)) {
            SwitchPageRow(tr("Magnetics"), g.magnetics) { onChange(g.copy(magnetics = it)) }
            SwitchPageRow(tr("Snapping"), g.snapping) { onChange(g.copy(snapping = it)) }
        }
        PageGroup(k.SlidersTop, listOf(k.SliderRow, k.SliderRow)) {
            PageSlider(tr("Distance"), snapDistanceFraction(g.distance), snapDistanceText(g.distance), g.snapping) { onChange(g.copy(distance = snapDistanceAt(it))) }
            PageSlider(tr("Velocity"), g.velocity / SNAP_VELOCITY_MOST, snapVelocityText(g.velocity), true) { onChange(g.copy(velocity = snapVelocityAt(it))) }
        }
    }
}

@Composable
private fun SwitchPageRow(name: String, on: Boolean, onChange: (Boolean) -> Unit) {
    val c = LocalPocketColors.current
    val k = TransformPageSize
    Row(Modifier.fillMaxWidth().height(k.Row).padding(start = k.TextX, end = k.SwitchEnd), verticalAlignment = Alignment.CenterVertically) {
        Text(name, Modifier.weight(1f), color = c.rowText, fontSize = 17.sp, maxLines = 1)
        PocketSwitch(on, onChange = onChange)
    }
}

/** A slider row of Snapping's page: its name and value over a thin track, the thumb a small blue capsule; greyed while it does nothing. */
@Composable
private fun PageSlider(name: String, value: Float, text: String, enabled: Boolean, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val k = TransformPageSize
    val change by rememberUpdatedState(onChange)
    val ink = if (enabled) c.rowText else c.rowText.copy(alpha = 0.4f)
    val fill = if (enabled) c.accent else c.accent.copy(alpha = 0.4f)
    Box(Modifier.fillMaxWidth().height(k.SliderRow)) {
        Text(name, Modifier.offset(k.TextX, k.SliderNameTop), color = ink, fontSize = 17.sp, lineHeight = 17.sp, maxLines = 1)
        Text(text, Modifier.align(Alignment.TopEnd).offset(-k.SliderValueEnd, k.SliderNameTop), color = ink, fontSize = 17.sp, lineHeight = 17.sp, maxLines = 1)
        BoxWithConstraints(
            Modifier.padding(start = k.TrackStart, end = k.TrackEnd).fillMaxWidth().offset(y = k.TrackMiddle - k.ThumbTall).height(k.ThumbTall * 2)
                .pointerInput(enabled) { if (enabled) detectTapGestures { p -> change((p.x / size.width).coerceIn(0f, 1f)) } }
                .pointerInput(enabled) { if (enabled) detectHorizontalDragGestures { ch, _ -> change((ch.position.x / size.width).coerceIn(0f, 1f)) } },
            contentAlignment = Alignment.CenterStart,
        ) {
            val v = value.coerceIn(0f, 1f)
            val thumbLeft = (maxWidth - k.ThumbWide) * v
            Box(Modifier.fillMaxWidth().height(k.Track).clip(CircleShape).background(c.track))
            Box(Modifier.width(thumbLeft + k.ThumbWide / 2).height(k.Track).clip(CircleShape).background(fill))
            Box(Modifier.offset(x = thumbLeft).size(k.ThumbWide, k.ThumbTall).clip(CircleShape).background(fill))
        }
    }
}

/** Interpolation: Nearest neighbor, Bilinear and Bicubic, the chosen one darker and ticked. */
@Composable
fun InterpolationPage(chosen: Interpolation, onChoose: (Interpolation) -> Unit, onBack: () -> Unit) {
    val c = LocalPocketColors.current
    val k = TransformPageSize
    Box(Modifier.fillMaxWidth().height(k.InterpolationTall - k.Grabber)) {
        PageTop(tr("Interpolation"), k.InterpolationTitleTop, k.InterpolationTitleFont, FontWeight.SemiBold, onBack)
        PageGroup(k.InterpolationsTop, INTERPOLATIONS.map { k.Row }, INTERPOLATIONS.indexOfFirst { it.first == chosen }) {
            INTERPOLATIONS.forEach { (kind, name) ->
                val on = kind == chosen
                Box(
                    Modifier.fillMaxWidth().height(k.Row).background(if (on) c.title.copy(alpha = 0.07f) else androidx.compose.ui.graphics.Color.Transparent)
                        .clickable { onChoose(kind) },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text(name, Modifier.padding(start = k.TextX), color = c.rowText, fontSize = 17.sp, maxLines = 1)
                    if (on) Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = k.TickEnd).size(k.Tick), tint = c.accent)
                }
            }
        }
    }
}

/**
 * Selection's pages, as measured: Back at the left (Save & Load's Add, 35 × 36, as far in at the
 * right), the title centred, bold ~20; Feather one 64-tall row, Save & Load its list ("Empty list"
 * until one is kept).
 */
object SelectionPageSize {
    val Tall = 248.dp
    val TitleTop = 27.dp
    const val TitleFont = 20f
    val GroupTop = 74.dp
    val FeatherRow = 64.dp
    val Add = 36.dp
    val AddEnd = 27.dp
    val SavedRow = 52.dp
    val SavedPicture = 40.dp

    /** Under the kept selections' group, scrolled to its end. */
    val SavedFoot = 8.dp
}

/** A kept selection's picture fits this (pixels), as the tablet's list. */
val SAVED_SELECTION_WIDE = 128u
val SAVED_SELECTION_TALL = 92u

/** What Feather's Amount reads: "None" at 0, else its percentage. */
fun featherText(amount: Float): String = (amount.coerceIn(0f, 1f) * 100f).roundToInt().let { if (it == 0) tr("None") else "$it%" }

/** Selection's Feather page: the Amount row and its slider, the selection's edges softened as it moves. */
@Composable
fun FeatherPage(amount: Float, onChange: (Float) -> Unit, onBack: () -> Unit) {
    val k = SelectionPageSize
    Box(Modifier.fillMaxWidth().height(k.Tall - TransformPageSize.Grabber)) {
        PageTop(tr("Feather"), k.TitleTop, k.TitleFont, FontWeight.Bold, onBack)
        PageGroup(k.GroupTop, listOf(k.FeatherRow)) {
            PageSlider(tr("Amount"), amount, featherText(amount), true, onChange)
        }
    }
}

/** Selection's Save & Load page: Add keeps the selection; a kept one tapped is selected again. */
@Composable
fun SavedSelectionsPage(saved: List<androidx.compose.ui.graphics.ImageBitmap?>, canSave: Boolean, onSave: () -> Unit, onLoad: (Int) -> Unit, onBack: () -> Unit) {
    val c = LocalPocketColors.current
    val k = SelectionPageSize
    val t = TransformPageSize
    Box(Modifier.fillMaxWidth().height(k.Tall - t.Grabber)) {
        PageTop("Save & Load", k.TitleTop, k.TitleFont, FontWeight.Bold, onBack)
        Box(
            Modifier.align(Alignment.TopEnd).offset(-k.AddEnd, t.BackTop - t.Grabber).size(k.Add).clip(CircleShape)
                .background(if (c.light) c.pill else c.roundButton).clickable(enabled = canSave, onClick = onSave),
            contentAlignment = Alignment.Center,
        ) {
            Icon(PcIcons.Add, tr("Add"), Modifier.requiredSize(t.BackGlyph * 0.8f), tint = if (canSave) c.glyph else c.glyph.copy(alpha = 0.4f))
        }
        if (saved.isEmpty()) {
            Text(tr("Empty list"), Modifier.align(Alignment.Center), color = c.secondaryText, fontSize = 17.sp, maxLines = 1)
        } else {
            // the kept ones scroll under the title in the page's room: past three the fourth showed a sliver, the
            // rest none (the group placed at the room's top, where it stood)
            androidx.compose.foundation.layout.Column(
                Modifier.padding(top = k.GroupTop - t.Grabber).fillMaxWidth().verticalScroll(androidx.compose.foundation.rememberScrollState())
                    .padding(bottom = k.SavedFoot),
            ) {
                PageGroup(t.Grabber, saved.map { k.SavedRow }) {
                    saved.forEachIndexed { i, picture ->
                        Row(
                            Modifier.fillMaxWidth().height(k.SavedRow).clickable { onLoad(i) }.padding(horizontal = t.TextX),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(Modifier.size(k.SavedPicture).clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp)).background(androidx.compose.ui.graphics.Color.Black)) {
                                picture?.let { androidx.compose.foundation.Image(it, null, Modifier.matchParentSize()) }
                            }
                            Text(tr("Selection {0}", i + 1), Modifier.padding(start = t.TextX), color = c.rowText, fontSize = 17.sp, maxLines = 1)
                        }
                    }
                }
            }
        }
    }
}
