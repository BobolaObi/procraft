package io.github.artcraftandroid.procraft.ui

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.PanelRow
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

// Where a plugin's ring panel and its colours and brushes sit (PluginRing.kt; Pocket shows rings too)

/** How far from the middle a ring's first row runs, and each next one further. */
private val RingFirst = 62.dp
private val RingStep = 58.dp

/** A colour's disc on a ring, and a brush's. */
internal val RingColour = 34.dp
internal val RingBrush = 52.dp

/** How far the ring's backdrop reaches past its outer row, and stays in from the window's edges. */
private val RingMargin = 12.dp

/** Row [k]'s distance from the middle of a ring. */
internal fun ringRadius(k: Int): Dp = RingFirst + RingStep * k

/** The size of each of [n] items on a ring [radius] out, [base] across at most: they never touch, 6 dp apart at least. */
internal fun ringItem(base: Dp, radius: Dp, n: Int): Dp =
    if (n <= 1) base else min(base.value, (2 * radius.value * sin(PI / n)).toFloat() - 6f).dp

/** Where item [i] of [n] sits on a ring [radius] out, from its middle: the first at the top, the rest clockwise. */
internal fun ringPlace(i: Int, n: Int, radius: Dp): DpOffset {
    val angle = -PI / 2 + 2 * PI * i / n.coerceAtLeast(1)
    return DpOffset((radius.value * cos(angle)).toFloat().dp, (radius.value * sin(angle)).toFloat().dp)
}

/** How far a ring of [rows] reaches from its middle, its backdrop with it. */
internal fun ringReach(rows: List<PanelRow>): Dp {
    val outer = rows.lastIndex.coerceAtLeast(0)
    val item = if (rows.lastOrNull() is PanelRow.Brushes) RingBrush else RingColour
    return ringRadius(outer) + item / 2 + RingMargin
}

/** The middle of a ring reaching [reach] at [want], moved in so it stays in a window [width] × [height] (all dp) where it fits. */
internal fun ringMiddle(want: DpOffset, reach: Dp, width: Dp, height: Dp): DpOffset {
    fun inside(v: Dp, most: Dp): Dp = if (most < reach * 2) most / 2 else v.coerceIn(reach, most - reach)
    return DpOffset(inside(want.x, width), inside(want.y, height))
}
