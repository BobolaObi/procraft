package io.github.artcraftandroid.procraft.ui

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** Share's formats at their least: the title (55) and a row (40). */
internal val FormatsLeast = 95.dp

/**
 * How tall Share's formats may stand from [top] on a screen [screenHeight] tall: to 4 above its foot. On a phone on its
 * side the eleven ran past it, the animated ones out of reach; now their rows scroll under the title.
 */
internal fun formatsMost(screenHeight: Dp, top: Dp): Dp = (screenHeight - top - 4.dp).coerceAtLeast(FormatsLeast)
