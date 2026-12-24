package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CropShown
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.util.Locale
import kotlin.math.abs

/** Crop & Resize's page, as measured on a 390 × 844-pt phone: places from its card's top (385.4 there). */
object CropSize {
    val FieldsTop = 77.6.dp
    val FieldInset = 11.dp
    val FieldHeight = 40.dp
    val LinkWidth = 34.dp
    val LinkGap = 6.dp
    val GroupTop = 127.6.dp
    val GroupInset = 9.dp
    val GroupRows = listOf(43.dp, 44.dp, 43.dp)
    val GroupCorner = 14.dp
    val DpiWidth = 78.dp
    val DpiHeight = 36.dp
    val RowEnd = 4.dp
    val SwitchEnd = 6.dp
    val RotationTop = 265.6.dp
    val RotationHeight = 63.dp
    val TrackInset = 10.dp
    val ThumbWidth = 15.dp
    val ThumbHeight = 9.dp

    // the frame's marks: 36 long at the corners and the sides' middles, 2.7 thick
    val MarkLength = 36.dp
    val MarkWidth = 2.7.dp
}

/** The width and height fields' width in a [card]-wide card, the link between them. */
fun cropFieldWidth(card: Dp): Dp = (card - CropSize.FieldInset * 2 - CropSize.LinkWidth - CropSize.LinkGap * 2) / 2

/** The turn's slider: -180° to 180° along it, 0 in the middle; near 0 it settles on 0. */
fun cropTurnAt(t: Float): Float = (t.coerceIn(0f, 1f) * 360f - 180f).let { if (abs(it) < 2f) 0f else it }

fun cropTurnPlace(degrees: Float): Float = ((degrees + 180f) / 360f).coerceIn(0f, 1f)

/** The turn as the card reads it: 0.0°. */
fun cropTurnText(degrees: Float): String = String.format(Locale.ROOT, "%.1f°", degrees)

/**
 * Crop & Resize over the canvas: outside the frame darkened, the frame past the canvas in the
 * background's colour, the frame in quarters with marks at its corners and sides' middles (the
 * canvas's touches drag them), and at the bottom its bar, pulled up for the size, DPI, resampling,
 * snapping and the turn.
 */
@Composable
fun BoxWithConstraintsScope.CropOverlay(vm: PocketViewModel) {
    val crop = vm.crop ?: return
    val k = cardColors()
    Canvas(Modifier.fillMaxSize()) {
        fun fill(parts: List<List<Float>>, colour: Int) {
            for (part in parts) {
                if (part.size < 6) continue
                val path = Path().apply {
                    moveTo(part[0], part[1])
                    for (i in 1 until part.size / 2) lineTo(part[2 * i], part[2 * i + 1])
                    close()
                }
                drawPath(path, Color(colour))
            }
        }
        fill(crop.surround, crop.surroundColour.toInt())
        fill(crop.veil, crop.veilColour.toInt())
        val p = crop.corners
        if (p.size < 8) return@Canvas
        val cs = List(4) { Offset(p[2 * it], p[2 * it + 1]) }
        for (i in 1..3) {
            val f = i / 4f
            drawLine(k.grid, cs[0] + (cs[1] - cs[0]) * f, cs[3] + (cs[2] - cs[3]) * f, 1.dp.toPx())
            drawLine(k.grid, cs[0] + (cs[3] - cs[0]) * f, cs[1] + (cs[2] - cs[1]) * f, 1.dp.toPx())
        }
        val frame = Path().apply {
            moveTo(cs[0].x, cs[0].y)
            cs.drop(1).forEach { lineTo(it.x, it.y) }
            close()
        }
        drawPath(frame, k.mark.copy(alpha = 0.8f), style = Stroke(1.dp.toPx()))
        val arm = CropSize.MarkLength.toPx()
        val w = CropSize.MarkWidth.toPx()
        for (i in 0..3) {
            val a = cs[i]
            val next = cs[(i + 1) % 4]
            val toNext = (next - a).let { it / it.getDistance().coerceAtLeast(1f) }
            val toPrev = (cs[(i + 3) % 4] - a).let { it / it.getDistance().coerceAtLeast(1f) }
            drawLine(k.mark, a, a + toNext * arm, w, StrokeCap.Butt)
            drawLine(k.mark, a, a + toPrev * arm, w, StrokeCap.Butt)
            val m = (a + next) / 2f
            drawLine(k.mark, m - toNext * (arm / 2f), m + toNext * (arm / 2f), w, StrokeCap.Butt)
        }
    }
    if (vm.cropTall) {
        CropCard(vm, crop, k, cardFrame(maxWidth, maxHeight - footButtons(), CardSize.CropHeight))
    } else {
        CardBar("Crop & Resize", k, cardBarFrame(maxWidth, maxHeight - footButtons()), { vm.cropTall = it }) { vm.endCrop(it) }
    }
}

/** The card pulled up: the size (its aspect locked or not), DPI, Resample canvas, Snapping and the turn. */
@Composable
private fun CropCard(vm: PocketViewModel, crop: CropShown, k: CardColors, f: CardFrame) {
    ToolCard(k, f, { vm.cropTall = it }, { CardHeader("Crop & Resize", k, f) { vm.endCrop(it) } }, vm::editorLetGo) {
        val field = cropFieldWidth(f.width)
        Row(Modifier.offset(CropSize.FieldInset, CropSize.FieldsTop).height(CropSize.FieldHeight), verticalAlignment = Alignment.CenterVertically) {
            NumberField(k, "${crop.sizeWidth}", "px", Modifier.width(field).height(CropSize.FieldHeight)) { t -> t.toIntOrNull()?.let { v -> vm.changeCrop { it.cropSetSize(v.coerceAtLeast(1).toUInt(), null) } } }
            Box(
                Modifier.padding(horizontal = CropSize.LinkGap).size(CropSize.LinkWidth, CropSize.FieldHeight).clickable { vm.changeCrop { it.cropSetAspectLocked(!crop.aspectLocked) } },
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Link, tr("Aspect Lock"), Modifier.size(20.dp), tint = if (crop.aspectLocked) LocalPocketColors.current.accent else k.label)
            }
            NumberField(k, "${crop.sizeHeight}", "px", Modifier.width(field).height(CropSize.FieldHeight)) { t -> t.toIntOrNull()?.let { v -> vm.changeCrop { it.cropSetSize(null, v.coerceAtLeast(1).toUInt()) } } }
        }
        Column(Modifier.offset(CropSize.GroupInset, CropSize.GroupTop).width(f.width - CropSize.GroupInset * 2).clip(SmoothCornerShape(CropSize.GroupCorner)).background(k.group)) {
            Row(Modifier.fillMaxWidth().height(CropSize.GroupRows[0]).padding(start = 12.dp, end = CropSize.RowEnd), verticalAlignment = Alignment.CenterVertically) {
                Text(tr("DPI"), Modifier.weight(1f), color = k.ink, fontSize = 17.sp)
                NumberField(k, String.format(Locale.ROOT, "%.1f", crop.dpi), null, Modifier.width(CropSize.DpiWidth).height(CropSize.DpiHeight)) { t ->
                    t.toFloatOrNull()?.takeIf { it > 0f }?.let { v -> vm.changeCrop { it.cropSetDpi(v) } }
                }
            }
            CropSwitchRow(k, tr("Resample canvas"), crop.resample, CropSize.GroupRows[1]) { on -> vm.changeCrop { it.cropSetResample(on) } }
            CropSwitchRow(k, tr("Snapping"), crop.snapping, CropSize.GroupRows[2]) { on -> vm.changeCrop { it.cropSetSnapping(on) } }
        }
        Box(Modifier.offset(0.dp, CropSize.RotationTop).width(f.width).height(CropSize.RotationHeight).padding(horizontal = CropSize.GroupInset)) {
            TurnSlider(k, Math.toDegrees(crop.angle.toDouble()).toFloat()) { deg -> vm.changeCrop { it.cropSetAngle(Math.toRadians(deg.toDouble()).toFloat()) } }
        }
    }
}

@Composable
private fun CropSwitchRow(k: CardColors, label: String, on: Boolean, height: Dp, onChange: (Boolean) -> Unit) {
    Box(Modifier.fillMaxWidth().height(1.dp).background(k.card))
    Row(Modifier.fillMaxWidth().height(height - 1.dp).padding(start = 12.dp, end = CropSize.SwitchEnd), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f), color = k.ink, fontSize = 17.sp)
        PocketSwitch(on, onChange = onChange)
    }
}

/**
 * What a number field keeps of [typed]: digits and the decimal point, a comma (the decimal key of
 * many languages' keyboards) taken as the point; seven characters at most.
 */
internal fun numberTyped(typed: String): String =
    typed.map { if (it == ',') '.' else it }.filter { it.isDigit() || it == '.' }.joinToString("").take(7)

/** A number typed into a capsule, its unit after it; taken as it is typed. */
@Composable
private fun NumberField(k: CardColors, value: String, unit: String?, modifier: Modifier, onChange: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    Row(modifier.clip(CircleShape).background(k.field).padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        BasicTextField(
            text,
            { t ->
                text = numberTyped(t)
                onChange(text)
            },
            Modifier.weight(1f),
            singleLine = true,
            textStyle = TextStyle(color = k.ink, fontSize = 17.sp, textAlign = if (unit != null) TextAlign.End else TextAlign.Center),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
        )
        if (unit != null) Text(" $unit", Modifier.weight(1f), color = k.ink, fontSize = 17.sp)
    }
}

/** The turn: its name and reading over a thin bar with a small blue thumb, -180° to 180°, dragged anywhere along it. */
@Composable
private fun TurnSlider(k: CardColors, degrees: Float, onChange: (Float) -> Unit) {
    val change by rememberUpdatedState(onChange)
    val accent = LocalPocketColors.current.accent
    // its name's capitals from 672, the thumb's middle at 697 (the slider from 651)
    Column(Modifier.fillMaxSize().padding(start = CropSize.TrackInset, end = CropSize.TrackInset, top = 14.dp)) {
        Row {
            Text(tr("Rotation"), Modifier.weight(1f), color = k.label, fontSize = 17.sp)
            Text(cropTurnText(degrees), color = k.ink, fontSize = 17.sp)
        }
        Box(
            Modifier.fillMaxWidth().height(18.dp).pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    change(cropTurnAt(down.position.x / size.width))
                    while (true) {
                        val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!ch.pressed) break
                        change(cropTurnAt(ch.position.x / size.width))
                        ch.consume()
                    }
                }
            }.drawBehind {
                val y = size.height / 2f
                val h = 3.dp.toPx()
                drawRoundRect(k.field, Offset(0f, y - h / 2f), Size(size.width, h), CornerRadius(h / 2f))
                val thumb = Size(CropSize.ThumbWidth.toPx(), CropSize.ThumbHeight.toPx())
                val x = (cropTurnPlace(degrees) * size.width).coerceIn(thumb.width / 2f, size.width - thumb.width / 2f)
                drawRoundRect(accent, Offset(x - thumb.width / 2f, y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
            },
        )
    }
}
