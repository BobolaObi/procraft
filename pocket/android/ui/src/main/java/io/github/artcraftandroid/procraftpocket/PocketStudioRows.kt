package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The brush studio's slider rows, as measured on a 390 × 844-pt phone. Each is 55⅓ tall (15 to the
 * next row: their thumbs 70⅓ apart), laid from the pane's column (96 on the screen): its name (16) 2 in and its value ending
 * 258 in, both on a baseline 22.7 down; the track 262 × 2.7 from 2 in (98-360), its middle 38 down;
 * the thumb a 16 × 10 capsule whose middle runs from 5 in at either end of the track (so it stands
 * 3 past an end there). A both-ways slider (−1..1) is filled from a 2 × 20 tick at the track's middle.
 */
object StudioSliderSize {
    val Height = 55.33.dp
    val LabelX = 2.dp
    val Baseline = 22.7.dp
    val ValueEnd = 258.dp
    val TrackX = 2.dp
    val TrackWidth = 262.dp
    val TrackMid = 38.dp
    val TrackHeight = 2.7.dp
    val ThumbWidth = 16.dp
    val ThumbHeight = 10.dp
    val ThumbInset = 5.dp
    val TickWidth = 2.dp
    val TickHeight = 20.dp

    // the thumb's soft shadow all round
    val ShadowBlur = 2.5.dp
}

/**
 * A studio page as measured: its sections from 8 under the pane's top; a titled one's name (bold 20)
 * on a baseline 37.7 under the section's top and its rows from 64 under it, an untitled one's rows
 * from its top; rows 15 apart; the next section 28 under the last row's foot (5 to the section's
 * foot, 23 between sections). A switch row is 36 tall, its name and switch centred 9 under its top
 * (standing over it); a choice row 45, its name 8 in.
 */
object StudioPageSize {
    val Top = 8.dp
    val Head = 64.dp
    val TitleBaseline = 37.7.dp
    val Spacing = 15.dp
    val Foot = 28.dp
    val ToggleRow = 36.dp
    val ToggleMiddle = 9.dp
    val ChoiceRow = 45.dp
    val ChoiceX = 8.dp
}

/**
 * The Grain page's Moving | Texturized buttons: a 266 × 34 capsule from the pane's column, 0.7 under
 * the row's top, the row 35 tall; its two parts 125 × 30, 2 in from its
 * top and at 2 and 139 across (98-223 and 235-360 on the screen), the chosen one blue; each a glyph
 * (16.7 of ink in a 30 box) and its name (13) 2.5 after it, centred together.
 */
object StudioKindsSize {
    val TrackWidth = 266.dp
    val TrackHeight = 34.dp
    val TrackTop = 0.7.dp
    val Height = 35.dp
    val PartWidth = 125.dp
    val PartHeight = 30.dp
    val PartPad = 2.dp
    val PartGap = 12.dp
    val Glyph = 30.dp
    val GlyphGap = 2.5.dp
}

/**
 * Where a studio slider's thumb is centred, from the track's left, for [v] (−1..1 both ways, else
 * 0..1), on a [track]-wide track (measured 262; wider on a wider phone).
 */
fun studioThumbCentre(v: Float, both: Boolean, track: Dp = StudioSliderSize.TrackWidth): Dp {
    val place = if (both) (v.coerceIn(-1f, 1f) + 1f) / 2f else v.coerceIn(0f, 1f)
    return StudioSliderSize.ThumbInset + (track - StudioSliderSize.ThumbInset * 2) * place
}

/** The value a touch [x] from the [track]-wide track's left sets: where the thumb's middle would be. */
fun studioValueAt(x: Dp, both: Boolean, track: Dp = StudioSliderSize.TrackWidth): Float {
    val travel = track - StudioSliderSize.ThumbInset * 2
    val place = ((x - StudioSliderSize.ThumbInset) / travel).coerceIn(0f, 1f)
    return if (both) place * 2f - 1f else place
}

/** A kinds capsule's parts on a [track]-wide capsule of [count]: 125 each on the measured 266. */
fun studioKindsPart(track: Dp, count: Int): Dp {
    val k = StudioKindsSize
    val n = count.coerceAtLeast(1)
    return (track - k.PartPad * 2 - k.PartGap * (n - 1)) / n
}

/** The studio rows' own colours: the light ones as measured, the dark ones our own. */
data class StudioColors(val track: Color, val tick: Color, val kindsTrack: Color, val kindsText: Color, val shadow: Color)

val StudioLight = StudioColors(Color(0xFFD8D8D8), Color(0xFFDFDFDF), Color(0xFFE4E4E4), Color(0xFF393939), Color(0x66000000))
val StudioDark = StudioColors(Color(0xFF414141), Color(0xFF4A4A4A), Color(0xFF2A2A2A), Color(0xFFD2D2D2), Color(0x99000000))

@Composable
fun studioColors(): StudioColors = if (LocalPocketColors.current.light) StudioLight else StudioDark

/** A studio slider: [name] and [text] over the track; a tap or a sideways drag puts the thumb under the finger. */
@Composable
fun StudioSlider(name: String, value: Float, text: String, both: Boolean, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val s = studioColors()
    val change by rememberUpdatedState(onChange)
    val twoWays by rememberUpdatedState(both)
    // the track and the value's end reach across a wider phone, their margins kept
    val extra = LocalWidthExtra.current
    val trackWidth = stretched(StudioSliderSize.TrackWidth, extra)
    val track by rememberUpdatedState(trackWidth)
    Box(Modifier.width(StudioSliderSize.TrackX + trackWidth + StudioSliderSize.ThumbWidth / 2).height(StudioSliderSize.Height)) {
        Text(name, Modifier.padding(start = StudioSliderSize.LabelX).paddingFromBaseline(top = StudioSliderSize.Baseline), color = c.rowText, fontSize = 16.sp, maxLines = 1)
        Box(Modifier.width(stretched(StudioSliderSize.ValueEnd, extra)), contentAlignment = Alignment.TopEnd) {
            Text(text, Modifier.paddingFromBaseline(top = StudioSliderSize.Baseline), color = c.rowText, fontSize = 16.sp, maxLines = 1)
        }
        Canvas(
            Modifier.matchParentSize().pointerInput(Unit) {
                fun at(x: Float) = studioValueAt((x - StudioSliderSize.TrackX.toPx()).toDp(), twoWays, track)
                detectTapGestures { p -> change(at(p.x)) }
            }.pointerInput(Unit) {
                fun at(x: Float) = studioValueAt((x - StudioSliderSize.TrackX.toPx()).toDp(), twoWays, track)
                detectHorizontalDragGestures(onDragStart = { p -> change(at(p.x)) }) { ch, _ -> change(at(ch.position.x)) }
            },
        ) {
            val y = StudioSliderSize.TrackMid.toPx()
            val from = StudioSliderSize.TrackX.toPx()
            val w = trackWidth.toPx()
            val h = StudioSliderSize.TrackHeight.toPx()
            val round = CornerRadius(h / 2f)
            drawRoundRect(s.track, Offset(from, y - h / 2f), Size(w, h), round)
            val centre = from + w / 2f
            // the tick under the fill, as measured (the fill crosses its right half)
            if (both) {
                val tick = Size(StudioSliderSize.TickWidth.toPx(), StudioSliderSize.TickHeight.toPx())
                drawRect(s.tick, Offset(centre - tick.width / 2f, y - tick.height / 2f), tick)
            }
            val mid = from + studioThumbCentre(value, both, trackWidth).toPx()
            val (l, r) = if (both) minOf(centre, mid) to maxOf(centre, mid) else from to mid
            if (r > l) drawRoundRect(c.accent, Offset(l, y - h / 2f), Size(r - l, h), round)
            val thumb = Size(StudioSliderSize.ThumbWidth.toPx(), StudioSliderSize.ThumbHeight.toPx())
            val corner = thumb.height / 2f
            val left = mid - thumb.width / 2f
            drawIntoCanvas { canvas ->
                val paint = Paint().apply { color = c.accent }
                paint.asFrameworkPaint().setShadowLayer(StudioSliderSize.ShadowBlur.toPx(), 0f, 0f, s.shadow.toArgb())
                canvas.drawRoundRect(left, y - thumb.height / 2f, left + thumb.width, y + thumb.height / 2f, corner, corner, paint)
            }
        }
    }
}

/** Two (or more) kinds side by side, each a glyph and its name; the chosen one blue. */
@Composable
fun StudioKinds(options: List<Pair<ImageVector, String>>, chosen: Int, onChoose: (Int) -> Unit) {
    val c = LocalPocketColors.current
    val s = studioColors()
    // the capsule reaches across a wider phone, its parts sharing it
    val trackWidth = stretched(StudioKindsSize.TrackWidth, LocalWidthExtra.current)
    val partWidth = studioKindsPart(trackWidth, options.size)
    Box(Modifier.height(StudioKindsSize.Height)) {
        Row(
            Modifier.offset(y = StudioKindsSize.TrackTop).size(trackWidth, StudioKindsSize.TrackHeight).clip(CircleShape).background(s.kindsTrack)
                .padding(StudioKindsSize.PartPad),
            horizontalArrangement = Arrangement.spacedBy(StudioKindsSize.PartGap),
        ) {
            options.forEachIndexed { i, (glyph, label) ->
                val on = i == chosen
                val ink = if (on) c.onAccent else s.kindsText
                Row(
                    Modifier.size(partWidth, StudioKindsSize.PartHeight).clip(CircleShape).background(if (on) c.accent else Color.Transparent).clickable { onChoose(i) },
                    horizontalArrangement = Arrangement.Center,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(glyph, null, Modifier.size(StudioKindsSize.Glyph), tint = ink)
                    Spacer(Modifier.width(StudioKindsSize.GlyphGap))
                    Text(label, color = ink, fontSize = 13.sp, maxLines = 1)
                }
            }
        }
    }
}
