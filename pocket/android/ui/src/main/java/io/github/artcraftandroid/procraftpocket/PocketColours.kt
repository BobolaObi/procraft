package io.github.artcraftandroid.procraftpocket

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ColourModel
import io.github.artcraftandroid.procraft.core.colourModelDiscPick
import io.github.artcraftandroid.procraft.core.colourModelDiscPicture
import io.github.artcraftandroid.procraft.core.colourModelDiscPoint
import io.github.artcraftandroid.procraft.core.colourModelRgb
import io.github.artcraftandroid.procraft.core.colourModelRing
import io.github.artcraftandroid.procraft.core.colourModelRingHue
import io.github.artcraftandroid.procraft.core.colourModelRingTurn
import io.github.artcraftandroid.procraft.core.colourModelSquarePicture
import io.github.artcraftandroid.procraft.ui.PcIcons
import io.github.artcraftandroid.procraft.ui.rgbToHsv
import java.nio.ByteBuffer
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/** Harmony's modes: each the turns (degrees) its other colours sit from the chosen one. */
enum class HarmonyMode(val label: String, val degrees: List<Float>) {
    Complementary("Complementary", listOf(180f)),
    SplitComplementary("Split Complementary", listOf(150f, 210f)),
    Analogous("Analogous", listOf(30f, -30f)),
    Triadic("Triadic", listOf(120f, 240f)),
    Tetradic("Tetradic", listOf(90f, 180f, 270f)),
}

/** The hues (0..1) Harmony shows for hue [h] in [mode]: the chosen one first, then the others. */
fun harmonyHues(h: Float, mode: HarmonyMode): List<Float> = listOf(h) + mode.degrees.map { ((h + it / 360f) % 1f + 1f) % 1f }

/** The colour panel's tabs, in order. */
enum class ColourTab(val label: String, val sheetHeight: Dp) {
    // each tab's sheet stands as tall as measured (its grabber at 311, 292, 307, 324 and 392 of 844)
    Disc("Disc", 533.dp),
    Classic("Classic", 552.dp),
    Harmony("Harmony", 537.dp),
    Value("Value", 520.dp),
    Palettes("Palettes", 452.dp),
}

/** 0xRRGGBB as a colour. */
fun rgbColour(rgb: Int): Color = Color(0xFF000000 or (rgb.toLong() and 0xFFFFFF))

/** A colour as 0xRRGGBB, from the core's three channels (0..1). */
fun rgbOf(c: List<Float>): Int = c.take(3).fold(0) { acc, v -> (acc shl 8) or (v.coerceIn(0f, 1f) * 255f + 0.5f).toInt() }

/** Premultiplied RGBA bytes, [side] pixels square, as a picture. */
fun rgbaPicture(bytes: ByteArray, side: Int): ImageBitmap? {
    if (side <= 0 || bytes.size < side * side * 4) return null
    val b = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
    b.copyPixelsFromBuffer(ByteBuffer.wrap(bytes, 0, side * side * 4))
    return b.asImageBitmap()
}

/**
 * The colour panel, a sheet as tall as its tab needs: the title with the two swatches at the
 * right (the colour in use, then the secondary: a tap swaps them), the tab's picker, and the five
 * tabs along the bottom.
 */
@Composable
fun ColoursSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var tab by remember { mutableStateOf(ColourTab.Disc) }
    val rev = vm.revision
    val rgb = remember(rev) { rgbOf(session.color()) }
    val hsv = remember(rgb) { rgbToHsv(rgb) }
    // a grey keeps the hue it was given
    var keptHue by remember { mutableFloatStateOf(hsv[0]) }
    val hue = if (hsv[1] > 0f && hsv[2] > 0f) hsv[0] else keptHue
    fun pick(h: Float, s: Float, v: Float) {
        keptHue = h
        val out = colourModelRgb(ColourModel.HSB, h, s, v).toInt()
        session.setColor(((out shr 16) and 0xFF) / 255f, ((out shr 8) and 0xFF) / 255f, (out and 0xFF) / 255f)
        vm.changed()
    }
    PocketSheet(Detent.Half, {}, { vm.open(null) }, fill = c.coloursSheet, height = tab.sheetHeight, cardWidth = PocketSize.ColourCardWidth) {
        SheetHeader(if (tab == ColourTab.Palettes) "Palettes" else "Colors") {
            Swatch(rgbColour(rgb)) {}
            Swatch(rgbColour(vm.secondary)) {
                val was = rgb
                val s = vm.secondary
                session.setColor(((s shr 16) and 0xFF) / 255f, ((s shr 8) and 0xFF) / 255f, (s and 0xFF) / 255f)
                vm.secondary = was
                session.setSecondaryColor(((was shr 16) and 0xFF) / 255f, ((was shr 8) and 0xFF) / 255f, (was and 0xFF) / 255f)
                vm.changed()
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth().padding(horizontal = 16.dp), contentAlignment = Alignment.TopCenter) {
            when (tab) {
                ColourTab.Disc -> DiscPicker(hue, hsv[1], hsv[2], ::pick)
                ColourTab.Classic -> ClassicPicker(hue, hsv[1], hsv[2], ::pick)
                ColourTab.Harmony -> HarmonyPicker(hue, hsv[1], hsv[2], ::pick)
                ColourTab.Value -> ValuePicker(rgb, hue, hsv[1], hsv[2], ::pick)
                ColourTab.Palettes -> PalettesTab()
            }
        }
        ColourTabs(tab) { tab = it }
    }
}

@Composable
private fun Swatch(colour: Color, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    val shape = RoundedCornerShape(PocketSize.SwatchCorner)
    Box(Modifier.size(PocketSize.SwatchWidth, PocketSize.SwatchHeight).clip(shape).background(colour).border(1.dp, c.glyphDim, shape).clickable(onClick = onTap))
}

@Composable
private fun ColourTabs(tab: ColourTab, onTab: (ColourTab) -> Unit) {
    val c = LocalPocketColors.current
    val icons = listOf(PcIcons.ModeDisc, PcIcons.ModeClassic, PcIcons.ModeHarmony, PcIcons.ModeValue, PcIcons.ModePalettes)
    if (turned()) {
        // on a turned phone's card: the icons alone, 45 pt pitch
        Row(Modifier.padding(start = 10.dp, bottom = 12.dp)) {
            ColourTab.entries.forEachIndexed { i, t ->
                Box(
                    Modifier.size(PocketSize.ColourTabLandscapeWidth, PocketSize.ColourTabLandscapeHeight).clip(RoundedCornerShape(12.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent).clickable { onTab(t) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icons[i], t.label, Modifier.size(30.dp), tint = if (t == tab) c.accent else c.glyph)
                }
            }
        }
        return
    }
    Row(Modifier.padding(start = PocketSize.ColourTabsX - PocketSize.SheetInset, bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(PocketSize.ColourTabPitch - PocketSize.ColourTab)) {
        ColourTab.entries.forEachIndexed { i, t ->
            Column(
                Modifier.size(PocketSize.ColourTab).clip(RoundedCornerShape(14.dp)).background(if (t == tab) c.tabSelected else Color.Transparent).clickable { onTab(t) },
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
            ) {
                Icon(icons[i], t.label, Modifier.size(32.dp), tint = if (t == tab) c.accent else c.glyph)
                Text(t.label, color = c.rowText, fontSize = 11.sp)
            }
        }
    }
}

/** The disc: the hue ring round the saturation and brightness disc, as the core draws and reads them. */
@Composable
private fun DiscPicker(h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val now by rememberUpdatedState(Triple(h, s, v))
    val onPick by rememberUpdatedState(pick)
    val ringColours = remember { colourModelRing(ColourModel.HSB, 361u).map { rgbColour(it.toInt()) } }
    BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(1f)) {
        val density = LocalDensity.current
        val outer = with(density) { maxWidth.toPx() } / 2f
        val ring = with(density) { PocketSize.DiscRing.toPx() }
        val inner = outer - ring - with(density) { PocketSize.DiscGap.toPx() }
        val side = (inner * 2f).toInt().coerceAtLeast(1)
        val disc = remember(h, side) { rgbaPicture(colourModelDiscPicture(ColourModel.HSB, h, s, v, side.toUInt()), side) }
        val at = colourModelDiscPoint(ColourModel.HSB, h, s, v)
        Canvas(
            Modifier.matchParentSize().pointerInput(outer, inner) {
                fun touch(p: Offset) {
                    val (h0, s0, v0) = now
                    val dx = p.x - outer
                    val dy = p.y - outer
                    if (hypot(dx, dy) > inner + ring / 4f) {
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), s0, v0)
                    } else {
                        val out = colourModelDiscPick(ColourModel.HSB, h0, s0, v0, dx / inner, dy / inner)
                        onPick(out[0], out[1], out[2])
                    }
                }
                detectTapGestures { touch(it) }
            }.pointerInput(outer, inner) {
                fun touch(p: Offset) {
                    val (h0, s0, v0) = now
                    val dx = p.x - outer
                    val dy = p.y - outer
                    if (hypot(dx, dy) > inner + ring / 4f) {
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), s0, v0)
                    } else {
                        val out = colourModelDiscPick(ColourModel.HSB, h0, s0, v0, dx / inner, dy / inner)
                        onPick(out[0], out[1], out[2])
                    }
                }
                detectDragGestures { ch, _ -> touch(ch.position) }
            },
        ) {
            val centre = Offset(outer, outer)
            drawCircle(Brush.sweepGradient(ringColours.reversed(), centre), outer - ring / 2f, centre, style = Stroke(ring))
            disc?.let { drawImage(it, Offset(outer - side / 2f, outer - side / 2f)) }
            val turn = colourModelRingTurn(ColourModel.HSB, h) * 2f * PI.toFloat()
            val hueAt = centre + Offset(cos(turn), -sin(turn)) * (outer - ring / 2f)
            drawCircle(Color.White, ring / 2f - 2f, hueAt, style = Stroke(4f))
            val point = centre + Offset(at[0], at[1]) * inner
            drawCircle(Color.White, 18f, point, style = Stroke(4f))
        }
    }
}

/** Classic: the saturation and brightness square over a hue slider. */
@Composable
private fun ClassicPicker(h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val hue by rememberUpdatedState(h)
    val onPick by rememberUpdatedState(pick)
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.width(340.dp).aspectRatio(1f).clip(RoundedCornerShape(8.dp))) {
            val side = with(LocalDensity.current) { maxWidth.roundToPx() }
            val square = remember(h, side) { rgbaPicture(colourModelSquarePicture(ColourModel.HSB, h, side.toUInt()), side) }
            Canvas(
                Modifier.matchParentSize().pointerInput(Unit) {
                    detectDragGestures { ch, _ -> onPick(hue, (ch.position.x / size.width).coerceIn(0f, 1f), 1f - (ch.position.y / size.height).coerceIn(0f, 1f)) }
                }.pointerInput(Unit) {
                    detectTapGestures { p -> onPick(hue, (p.x / size.width).coerceIn(0f, 1f), 1f - (p.y / size.height).coerceIn(0f, 1f)) }
                },
            ) {
                square?.let { drawImage(it) }
                drawCircle(Color.White, 14f, Offset(s * size.width, (1f - v) * size.height), style = Stroke(4f))
            }
        }
        Spacer(Modifier.height(16.dp))
        HueTrack(h) { pick(it, s, v) }
    }
}

@Composable
private fun HueTrack(h: Float, onHue: (Float) -> Unit) {
    val hue by rememberUpdatedState(onHue)
    val colours = remember { colourModelRing(ColourModel.HSB, 61u).map { rgbColour(it.toInt()) } }
    Canvas(
        Modifier.width(340.dp).height(12.dp).clip(CircleShape).pointerInput(Unit) {
            detectDragGestures { ch, _ -> hue((ch.position.x / size.width).coerceIn(0f, 1f)) }
        }.pointerInput(Unit) { detectTapGestures { p -> hue((p.x / size.width).coerceIn(0f, 1f)) } },
    ) {
        drawRect(Brush.horizontalGradient(colours))
        drawCircle(Color.White, size.height / 2f, Offset(h * size.width, size.height / 2f), style = Stroke(3f))
    }
}

/** Harmony: the hue round and saturation out on a wheel, the colour and its complement on it, brightness under it. */
@Composable
private fun HarmonyPicker(h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val c = LocalPocketColors.current
    var mode by remember { mutableStateOf(HarmonyMode.Complementary) }
    var choosing by remember { mutableStateOf(false) }
    val ringColours = remember { colourModelRing(ColourModel.HSB, 361u).map { rgbColour(it.toInt()) } }
    val brightness by rememberUpdatedState(v)
    val onPick by rememberUpdatedState(pick)
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(mode.label, Modifier.clickable { choosing = !choosing }, color = c.accent, fontSize = 15.sp)
        if (choosing) {
            // the modes, the chosen one ticked; a tap picks and closes
            Column(Modifier.padding(top = 6.dp).width(240.dp).clip(RoundedCornerShape(12.dp)).background(c.row)) {
                for (m in HarmonyMode.entries) {
                    Row(
                        Modifier.fillMaxWidth().height(40.dp).clickable { mode = m; choosing = false }.padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(m.label, Modifier.weight(1f), color = if (m == mode) c.accent else c.rowText, fontSize = 15.sp)
                        if (m == mode) Icon(PcIcons.Tick, null, Modifier.size(18.dp), tint = c.accent)
                    }
                }
            }
        } else {
            Spacer(Modifier.height(8.dp))
            Canvas(
                Modifier.size(260.dp).pointerInput(Unit) {
                    detectDragGestures { ch, _ ->
                        val r = size.width / 2f
                        val dx = ch.position.x - r
                        val dy = ch.position.y - r
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), (hypot(dx, dy) / r).coerceIn(0f, 1f), brightness)
                    }
                },
            ) {
                val r = size.width / 2f
                drawCircle(Brush.sweepGradient(ringColours.reversed(), center), r)
                drawCircle(Brush.radialGradient(listOf(Color.White, Color.White.copy(alpha = 0f)), center, r), r)
                drawCircle(Color.Black.copy(alpha = 1f - v), r)
                for (t in harmonyHues(h, mode)) {
                    val turn = colourModelRingTurn(ColourModel.HSB, t) * 2f * PI.toFloat()
                    drawCircle(Color.White, 16f, center + Offset(cos(turn), -sin(turn)) * (s * r), style = Stroke(4f))
                }
            }
            Spacer(Modifier.height(16.dp))
            SliderRow("Brightness", v, "${(v * 100).toInt()}%", 340.dp) { pick(h, s, it) }
        }
    }
}

/** Value: hue, saturation and brightness, then red, green and blue, each on a slider; the hexadecimal under them. */
@Composable
private fun ValuePicker(rgb: Int, h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val c = LocalPocketColors.current
    var typing by remember { mutableStateOf<String?>(null) }
    fun fromRgb(r: Int, g: Int, b: Int) {
        val hsv = rgbToHsv((r shl 16) or (g shl 8) or b)
        pick(if (hsv[1] > 0f) hsv[0] else h, hsv[1], hsv[2])
    }
    val r = (rgb shr 16) and 0xFF
    val g = (rgb shr 8) and 0xFF
    val b = rgb and 0xFF
    Column(Modifier.verticalScroll(rememberScrollState())) {
        RowGroup {
            Column(Modifier.padding(12.dp)) {
                SliderRow("H", h, "${(h * 360).toInt()}°", 310.dp) { pick(it, s, v) }
                SliderRow("S", s, "${(s * 100).toInt()}%", 310.dp) { pick(h, it, v) }
                SliderRow("B", v, "${(v * 100).toInt()}%", 310.dp) { pick(h, s, it) }
            }
        }
        RowGroup {
            Column(Modifier.padding(12.dp)) {
                SliderRow("R", r / 255f, "$r", 310.dp) { fromRgb((it * 255).toInt(), g, b) }
                SliderRow("G", g / 255f, "$g", 310.dp) { fromRgb(r, (it * 255).toInt(), b) }
                SliderRow("B", b / 255f, "$b", 310.dp) { fromRgb(r, g, (it * 255).toInt()) }
            }
        }
        RowGroup {
            GroupRow("Hexadecimal", onClick = { typing = if (typing == null) "" else null }) { ValuePill("#" + (typing?.padEnd(6, '·') ?: "%06X".format(rgb))) }
        }
        typing?.let { typed ->
            HexKeypad { key ->
                val next = if (key == null) typed.dropLast(1) else (typed + key).take(6)
                typing = next
                if (next.length == 6) {
                    val v6 = next.toInt(16)
                    fromRgb((v6 shr 16) and 0xFF, (v6 shr 8) and 0xFF, v6 and 0xFF)
                    typing = null
                }
            }
        }
    }
}

/** The hexadecimal keypad: D E F, A B C, then the digits, 0 twice as wide beside Backspace (null). */
@Composable
private fun HexKeypad(onKey: (Char?) -> Unit) {
    val c = LocalPocketColors.current
    val rows = listOf("DEF", "ABC", "789", "456", "123")
    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (row in rows) {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (k in row) Key(k.toString(), 77.dp) { onKey(k) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Key("0", 158.dp) { onKey('0') }
            Box(Modifier.size(77.dp, 50.dp).clip(RoundedCornerShape(10.dp)).background(c.row).clickable { onKey(null) }, contentAlignment = Alignment.Center) {
                Icon(PcIcons.HexBackspace, "Backspace", Modifier.size(28.dp), tint = c.glyph)
            }
        }
    }
}

@Composable
private fun Key(label: String, width: Dp, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.size(width, 50.dp).clip(RoundedCornerShape(10.dp)).background(c.row).clickable(onClick = onTap), contentAlignment = Alignment.Center) {
        Text(label, color = c.title, fontSize = 22.sp, fontWeight = FontWeight.Medium)
    }
}

/** Palettes: the camera and Add buttons, Compact or Cards, then the palettes (none kept yet). */
@Composable
private fun PalettesTab() {
    var cards by remember { mutableIntStateOf(0) }
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            RoundButton(PcIcons.MenuCamera, "Create palette from camera", size = 39.dp) {}
            Spacer(Modifier.width(7.dp))
            RoundButton(PcIcons.Add, "Add palette", size = 39.dp) {}
        }
        Spacer(Modifier.height(8.dp))
        Segmented(listOf("Compact", "Cards"), cards, 220.dp, 32.dp) { cards = it }
    }
}
