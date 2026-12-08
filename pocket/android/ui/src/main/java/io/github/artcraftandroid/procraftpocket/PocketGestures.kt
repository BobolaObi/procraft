package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The Copy & Paste panel's buttons, row by row, as the phone lays them out. */
enum class CopyPasteButton(val label: String) { Cut("Cut"), Copy("Copy"), Paste("Paste"), CopyAll("Copy All"), Duplicate("Duplicate"), CutAndPaste("Cut & Paste") }

/** Where a Copy & Paste button's centre sits from the panel's top left: three columns, two rows. */
fun copyPasteSpot(b: CopyPasteButton): Pair<Dp, Dp> {
    val s = PocketSize
    val column = b.ordinal % 3
    val row = b.ordinal / 3
    return (s.CopyPasteWidth / 2 + s.CopyPastePitchX * (column - 1)) to (s.CopyPasteFirstRow + s.CopyPastePitchY * row)
}

/**
 * The Copy & Paste panel three fingers swiped down open: a card centred on the screen, its title
 * over Cut, Copy, Paste and Copy All, Duplicate, Cut & Paste (Paste greyed with nothing to paste).
 * A tap outside closes it.
 */
@Composable
fun CopyPastePanel(vm: PocketViewModel) {
    val c = LocalPocketColors.current
    val s = PocketSize
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { vm.copyPasteOpen = false } }) {
        val shape = RoundedCornerShape(s.CopyPasteCorner)
        Box(
            Modifier.offset((maxWidth - s.CopyPasteWidth) / 2, (maxHeight - s.CopyPasteHeight) / 2).size(s.CopyPasteWidth, s.CopyPasteHeight)
                .shadow(16.dp, shape).clip(shape).background(c.popup).pointerInput(Unit) { detectTapGestures { } },
        ) {
            Text("Copy & Paste", Modifier.offset(s.CopyPasteTitleX, s.CopyPasteTitleY), color = c.title, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            for (b in CopyPasteButton.entries) {
                val enabled = b != CopyPasteButton.Paste || vm.clipboard != null
                val (x, y) = copyPasteSpot(b)
                Box(
                    Modifier.offset(x - s.CopyPasteCell / 2, y - s.CopyPasteCell / 2).size(s.CopyPasteCell)
                        .then(if (enabled) Modifier.clickable { press(vm, b) } else Modifier),
                    contentAlignment = Alignment.TopCenter,
                ) {
                    val ink = if (enabled) c.title else c.secondaryText.copy(alpha = 0.35f)
                    Icon(iconOf(b), b.label, Modifier.offset(y = 4.dp).size(s.CopyPasteIcon), tint = ink)
                    Text(b.label, Modifier.offset(y = 34.dp), color = ink, fontSize = 12.sp, maxLines = 1)
                }
            }
        }
    }
}

private fun press(vm: PocketViewModel, b: CopyPasteButton) = when (b) {
    CopyPasteButton.Cut -> vm.cut()
    CopyPasteButton.Copy -> vm.copy()
    CopyPasteButton.Paste -> vm.paste()
    CopyPasteButton.CopyAll -> vm.copyAll()
    CopyPasteButton.Duplicate -> vm.duplicate()
    CopyPasteButton.CutAndPaste -> vm.cutAndPaste()
}

private fun iconOf(b: CopyPasteButton): ImageVector = when (b) {
    CopyPasteButton.Cut -> PcIcons.CopyCut
    CopyPasteButton.Copy -> PcIcons.CopyOne
    CopyPasteButton.Paste -> PcIcons.PasteDown
    CopyPasteButton.CopyAll -> PcIcons.CopyAll
    CopyPasteButton.Duplicate -> PcIcons.CopyDuplicate
    CopyPasteButton.CutAndPaste -> PcIcons.CutPaste
}

/**
 * The eyedropper a held finger opens: a ring centred on the finger (not lifted off it), its upper
 * half the colour under the finger and its lower half the colour in use, thin grey edges, a small
 * cross at the middle, the canvas seen through a faint veil inside.
 */
@Composable
fun EyedropperRing(ring: PickRing, vm: PocketViewModel) {
    val s = PocketSize
    val current = remember(vm.revision) { vm.session?.color()?.let { Color(it[0], it[1], it[2]) } ?: Color(0xFF0077FF) }
    val under = ring.rgb?.let(::rgbColour) ?: current
    val density = LocalDensity.current
    val (x, y) = with(density) { ring.x.toDp() to ring.y.toDp() }
    Canvas(Modifier.offset(x - s.PickRingOuter / 2, y - s.PickRingOuter / 2).size(s.PickRingOuter).shadow(6.dp, androidx.compose.foundation.shape.CircleShape, clip = false)) {
        val band = s.PickRingBand.toPx()
        val r = size.minDimension / 2f
        val mid = r - band / 2f
        val box = Size(mid * 2f, mid * 2f)
        val at = Offset(center.x - mid, center.y - mid)
        drawCircle(Color.Black.copy(alpha = 0.03f), r - band)
        // the upper half from the left round over the top, the lower half back under
        drawArc(under, 180f, 180f, false, at, box, style = Stroke(band))
        drawArc(current, 0f, 180f, false, at, box, style = Stroke(band))
        val edge = Color(0xFF7E7F7E)
        val hair = 0.6.dp.toPx()
        drawCircle(edge, r - hair / 2f, style = Stroke(hair))
        drawCircle(edge, r - band + hair / 2f, style = Stroke(hair))
        val mark = s.PickCrossMark.toPx()
        val gap = s.PickCrossGap.toPx()
        val cross = Color(0xFFDADADA)
        for ((dx, dy) in listOf(1f to 0f, -1f to 0f, 0f to 1f, 0f to -1f)) {
            val from = Offset(center.x + dx * gap / 2f, center.y + dy * gap / 2f)
            drawLine(cross, from, Offset(from.x + dx * mark, from.y + dy * mark), strokeWidth = mark)
        }
    }
}
