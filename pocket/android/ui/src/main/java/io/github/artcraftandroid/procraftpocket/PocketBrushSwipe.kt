package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.io.File

/**
 * A brush row swiped left, as measured (d02, rows 189.7 x 61.3): its content slides away over three
 * buttons as tall as the row, Share | Duplicate | Delete, 59.2 wide and 5 apart from the row's left
 * (the last 1.9 short of its right), their corners eased arcs of 21.4; a glyph over each word, the
 * glyph's middle 7.3 over the button's and the word's capitals' 13.5 under it, 13.6 medium; grey
 * #E1E3E4 with #222222 words, Delete red #FE3946 with white.
 */
object BrushSwipe {
    val Gap = 5.dp
    val RightShort = 1.9.dp
    val Corner = 21.4.dp
    val Glyph = 19.dp
    val GlyphAbove = 7.3.dp
    val WordBelow = 13.5.dp

    /**
     * How far the word's capitals' middle stands above its box's middle (13.6 medium on a line its
     * own height): read on the S25, whose capitals sat 11.68 under the button's middle with the box
     * 12.14 under it.
     */
    val CapsAboveBox = 0.47.dp
    val WordSize = 13.6f
    val GreyLight = Color(0xFFE1E3E4)
    val InkLight = Color(0xFF222222)
    val Red = Color(0xFFFE3946)

    /** Dark (bl*): Share and Duplicate #494948-#4B4B4A with their glyphs and words #C3C3C3-#C4C4C4; Delete as in light. */
    val GreyDark = Color(0xFF494948)
    val InkDark = Color(0xFFC4C4C4)

    /** How far a row is dragged across before it opens or closes (not measured: the layer rows'). */
    val Opens = 40.dp
}

/** The swiped row's buttons, left to right. */
val BRUSH_SWIPE_ACTIONS by localized { listOf(tr("Share"), tr("Duplicate"), tr("Delete")) }

/** Each of the three buttons' width on a row [width] across. */
fun brushSwipeButtonWidth(width: Dp): Dp = (width - BrushSwipe.Gap * 2 - BrushSwipe.RightShort) / 3

/** How far each button's word box stands under the button's middle, its capitals' middle [BrushSwipe.WordBelow] under it. */
fun brushSwipeWordBox(): Dp = BrushSwipe.WordBelow + BrushSwipe.CapsAboveBox

/** The buttons' left sides from the row's left. */
fun brushSwipeButtonsX(width: Dp): List<Dp> = List(3) { (brushSwipeButtonWidth(width) + BrushSwipe.Gap) * it }

/** A brush called [name] as the file it is shared in: its letters and digits, spaces, _ and - (anything else _). */
fun brushShareName(name: String): String =
    name.map { if (it.isLetterOrDigit() || it in " _-") it else '_' }.joinToString("").trim().ifEmpty { tr("Brush") } + ".brush"

/** The library in use, called [name], as the file it is shared in. */
fun libraryShareName(name: String): String =
    name.map { if (it.isLetterOrDigit() || it in " _-") it else '_' }.joinToString("").trim().ifEmpty { tr("Brush Library") } + ".brushlibrary"

/** The alert before a brush goes: its own words, Cancel and Delete. */
fun deleteBrushAlert(onDelete: () -> Unit) = deleteAlert(tr("Delete this brush?"), tr("It goes from this set. You can't undo this."), onDelete)

/** A swiped row's three buttons, [width] × [tall], [onAct] with the one tapped (0 Share, 1 Duplicate, 2 Delete). */
@Composable
fun BrushSwipeButtons(width: Dp, tall: Dp, onAct: (Int) -> Unit) {
    val c = LocalPocketColors.current
    val s = BrushSwipe
    val w = brushSwipeButtonWidth(width)
    val glyphs = listOf(PcIcons.SwipeShare, PcIcons.SwipeDuplicate, PcIcons.SwipeTrash)
    for ((i, x) in brushSwipeButtonsX(width).withIndex()) {
        val red = i == 2
        val ink = if (red) Color.White else if (c.light) s.InkLight else s.InkDark
        Box(
            Modifier.offset(x = x).size(w, tall).clip(SmoothCornerShape(s.Corner))
                .background(if (red) s.Red else if (c.light) s.GreyLight else s.GreyDark).clickable { onAct(i) },
        ) {
            Icon(glyphs[i], null, Modifier.align(Alignment.Center).offset(y = -s.GlyphAbove).size(s.Glyph), tint = ink)
            // the word's box as tall as its letters, placed so its capitals' middle is WordBelow under the button's
            Text(
                BRUSH_SWIPE_ACTIONS[i], Modifier.align(Alignment.Center).offset(y = brushSwipeWordBox()),
                color = ink, fontSize = s.WordSize.sp, lineHeight = s.WordSize.sp, fontWeight = FontWeight.Medium, maxLines = 1,
            )
        }
    }
}

/** Brush [brush] (its number; called [name]) written to a brush file and handed to the app the user picks. */
suspend fun shareBrush(context: Context, session: CanvasSession, brush: ULong, name: String): Boolean {
    val file = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
        runCatching {
            File(freshShareFolder(context, "brush"), brushShareName(name)).also { session.writeBrushFileById(brush, it.path) }
        }.getOrNull()?.takeIf { it.length() > 0 }
    } ?: return false
    shareFiles(context, listOf(file))
    return true
}

/**
 * The library page's "…" menu (glass, from its button, 254 x 159), as measured: Rename library and
 * Share library, a gap, then Show all libraries (the half sheet's cards).
 */
fun libraryMenu(showAll: () -> Unit, rename: () -> Unit, share: () -> Unit): List<List<MenuItem>> = listOf(
    listOf(MenuItem(tr("Rename library"), PcIcons.MenuRename, act = rename), MenuItem(tr("Share library"), PcIcons.MenuShare, act = share)),
    listOf(MenuItem(tr("Show all libraries"), PcIcons.MenuLibraries, act = showAll)),
)

/**
 * The half sheet's "+" menu (glass, from its round button), as the tablet's libraries "+" has it:
 * Create new library, then Import from Files (a brush, set or library file from the system's picker).
 */
fun librariesAddMenu(create: () -> Unit, import: () -> Unit): List<List<MenuItem>> = listOf(
    listOf(MenuItem(tr("Create new library"), PcIcons.MenuNewLibrary, act = create), MenuItem(tr("Import from Files"), PcIcons.MenuFolder, act = import)),
)

/** A row dragged [dx] across let go: open (left past [opens]), closed (right past it), or as it was (null). */
fun brushSwipeEnd(dx: Float, opens: Float): Boolean? = when {
    dx < -opens -> true
    dx > opens -> false
    else -> null
}

/** Which row stands open after the one at [place] was swiped [open] (one at a time), [now] open before. */
fun <T> brushSwiped(now: T?, place: T, open: Boolean): T? = if (open) place else if (now == place) null else now
